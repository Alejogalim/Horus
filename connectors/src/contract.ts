/**
 * The connector contract: what Horus asks a connector and what it must answer.
 * CONTRACT.md explains it in words; this file is the exact definition, and
 * contract.schema.json is the same thing as JSON Schema for other languages.
 */
import * as z from "zod";

export const CONTRACT_VERSION = 1;

const dateOnly = z.iso.date();
const dateTime = z.iso.datetime({ offset: true });

export const EventKind = z.enum(["class", "exam", "deadline", "other"]);

export const Event = z
  .object({
    external_id: z
      .string()
      .min(1)
      .describe("Stable ID from the source. The same event must get the same ID on every call."),
    title: z.string().min(1),
    all_day: z.boolean(),
    start: z
      .string()
      .describe("all_day: a date, 2026-11-13. Otherwise a date-time with offset, 2026-11-13T08:15:00+01:00."),
    end: z.string().optional().describe("Same format as start. For all_day events it is the day after the last day."),
    kind: EventKind,
    location: z.string().optional(),
    description: z.string().optional(),
    url: z.url().optional(),
    cancelled: z.boolean().optional().describe("true when the source reports the event as cancelled."),
    updated_at: dateTime.optional().describe("Lets Horus skip events that did not change."),
  })
  .superRefine((event, ctx) => {
    const format = event.all_day ? dateOnly : dateTime;
    const expected = event.all_day ? "a date (YYYY-MM-DD)" : "a date-time with offset";
    for (const field of ["start", "end"] as const) {
      const value = event[field];
      if (value !== undefined && !format.safeParse(value).success) {
        ctx.addIssue({ code: "custom", path: [field], message: `must be ${expected} when all_day is ${event.all_day}` });
      }
    }
    if (event.end !== undefined && event.end < event.start && format.safeParse(event.end).success) {
      // Comparing strings is only safe for dates; date-times are compared as instants.
      const before = event.all_day ? true : Date.parse(event.end) < Date.parse(event.start);
      if (before) ctx.addIssue({ code: "custom", path: ["end"], message: "is before start" });
    }
  });
export type Event = z.infer<typeof Event>;

export const Notification = z.object({
  external_id: z.string().min(1),
  title: z.string().min(1),
  body: z.string().optional(),
  url: z.url().optional(),
  posted_at: dateTime,
});
export type Notification = z.infer<typeof Notification>;

export const Course = z.object({
  external_id: z.string().min(1).describe("Stable ID from the source."),
  name: z.string().min(1),
  url: z.url().optional(),
});
export type Course = z.infer<typeof Course>;

export const Message = z.object({
  external_id: z.string().min(1),
  thread_id: z.string().min(1).optional(),
  sender: z.string().min(1).optional(),
  subject: z.string().min(1).optional(),
  body: z.string().optional(),
  sent_at: dateTime,
  url: z.url().optional(),
  unread: z.boolean().optional(),
  has_attachments: z.boolean().optional(),
});
export type Message = z.infer<typeof Message>;

/** One input the user fills in when adding this source in Horus. */
export const Field = z.object({
  key: z.string().regex(/^[a-z][a-z0-9_]*$/),
  label: z.string().min(1),
  help: z.string().optional(),
  secret: z.boolean().describe("true: stored in the vault and never shown again (links, tokens, cookies)."),
  required: z.boolean(),
});

export const Window = z.object({ from: dateOnly, to: dateOnly });

/** Every tool a connector exposes, with its input and output. */
export const tools = {
  describe: {
    description: "Who this connector is and what the user must fill in to use it.",
    input: z.object({}),
    output: z.object({
      contract_version: z.literal(CONTRACT_VERSION),
      id: z.string().regex(/^[a-z][a-z0-9-]*$/),
      name: z.string().min(1),
      fields: z.array(Field),
      notifications: z.boolean().describe("true if list_notifications is implemented."),
      messages: z.boolean().optional().describe("true if list_messages is implemented."),
      courses: z.boolean().optional().describe("true if list_courses is implemented."),
      persistent: z
        .boolean()
        .optional()
        .describe("true if Horus may keep this connector running for the whole unlocked session."),
    }),
  },
  configure: {
    description: "Receives the values for the fields from describe. Called once, right after start.",
    input: z.object({
      settings: z.record(z.string(), z.string()),
      secrets: z.record(z.string(), z.string()),
    }),
    output: z.object({ ok: z.literal(true) }),
  },
  check_auth: {
    description: "Whether the configured credentials work right now.",
    input: z.object({}),
    output: z.object({
      ok: z.boolean(),
      message: z.string().optional().describe("When not ok: what the user should do, in plain English."),
    }),
  },
  list_events: {
    description: "Events between two dates, both included.",
    input: Window,
    output: z.object({
      events: z.array(Event),
      covered: Window.describe(
        "The part of the requested window the source really answered for. Horus only replaces events inside it.",
      ),
      status: z
        .enum(["ok", "partial"])
        .optional()
        .describe(
          "ok (the default): the answer is complete for covered. partial: the source truncated or degraded the answer; Horus keeps its stored events and skips change detection.",
        ),
      sequence: z
        .number()
        .optional()
        .describe(
          "Counts this source's list_events answers in order. A gap tells Horus it missed an answer, so it treats the next sync as a re-import.",
        ),
    }),
  },
  list_notifications: {
    description: "Optional. Announcements or messages posted after a moment in time.",
    input: z.object({ since: dateTime }),
    output: z.object({ notifications: z.array(Notification) }),
  },
  list_messages: {
    description: "Optional. Message threads with activity after a moment in time.",
    input: z.object({ since: dateTime, cursor: z.string().min(1).optional() }),
    output: z.object({
      messages: z.array(Message),
      next_cursor: z.string().min(1).optional().describe("Pass this back as cursor to fetch the next page."),
    }),
  },
  list_courses: {
    description: "Optional. Courses the signed-in user belongs to.",
    input: z.object({}),
    output: z.object({ courses: z.array(Course) }),
  },
} as const;

export type ToolName = keyof typeof tools;
export const REQUIRED_TOOLS = ["describe", "configure", "check_auth", "list_events"] as const satisfies ToolName[];

/** The contract as JSON Schema, for connectors not written in TypeScript. */
export function contractJsonSchema(): unknown {
  return {
    $comment: "Generated from src/contract.ts by `pnpm schema`. Do not edit.",
    contract_version: CONTRACT_VERSION,
    tools: Object.fromEntries(
      Object.entries(tools).map(([name, tool]) => [
        name,
        {
          description: tool.description,
          input: z.toJSONSchema(tool.input),
          output: z.toJSONSchema(tool.output),
        },
      ]),
    ),
  };
}
