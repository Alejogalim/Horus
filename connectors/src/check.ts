/**
 * Plays the role of Horus against one connector: starts it, makes the same
 * calls Horus will make, and checks every answer against the contract.
 */
import { Client } from "@modelcontextprotocol/client";
import { StdioClientTransport } from "@modelcontextprotocol/client/stdio";
import * as z from "zod";
import {
  REQUIRED_TOOLS,
  tools,
  type Course,
  type Event,
  type Message,
  type Notification,
  type ToolName,
} from "./contract.ts";

export interface CheckOptions {
  /** Program that starts the connector, and its arguments. */
  command: string;
  args: string[];
  settings?: Record<string, string>;
  secrets?: Record<string, string>;
  /** Dates as YYYY-MM-DD. */
  from: string;
  to: string;
}

export interface Step {
  name: string;
  ok: boolean;
  detail?: string;
}

export interface Report {
  ok: boolean;
  steps: Step[];
  events: Event[];
  notifications: Notification[];
  messages: Message[];
  courses: Course[];
}

type Output<T extends ToolName> = z.infer<(typeof tools)[T]["output"]>;

function issuesOf(error: z.ZodError): string {
  return error.issues.map((issue) => `${issue.path.join(".") || "(root)"}: ${issue.message}`).join("; ");
}

/** Problems in a list_events answer that the schema alone cannot express. */
export function eventProblems(output: Output<"list_events">, requested: { from: string; to: string }): string[] {
  const problems: string[] = [];
  const seen = new Set<string>();
  for (const event of output.events) {
    if (seen.has(event.external_id)) problems.push(`external_id "${event.external_id}" appears more than once`);
    seen.add(event.external_id);
  }
  const { covered } = output;
  if (covered.from > covered.to) problems.push("covered.from is after covered.to");
  if (covered.from < requested.from || covered.to > requested.to) {
    problems.push(`covered ${covered.from}..${covered.to} goes outside the requested ${requested.from}..${requested.to}`);
  }
  return problems;
}

export async function checkConnector(options: CheckOptions): Promise<Report> {
  const steps: Step[] = [];
  const report: Report = { ok: false, steps, events: [], notifications: [], messages: [], courses: [] };
  const pass = (name: string, detail?: string) => steps.push({ name, ok: true, ...(detail ? { detail } : {}) });
  const fail = (name: string, detail: string) => steps.push({ name, ok: false, detail });

  const client = new Client({ name: "horus-connector-check", version: "1.0.0" });

  /** Calls a tool and validates the answer; returns undefined after recording a failure. */
  async function call<T extends ToolName>(name: T, args: Record<string, unknown>): Promise<Output<T> | undefined> {
    try {
      const result = await client.callTool({ name, arguments: args });
      if (result.isError) {
        const text = (result.content as { type: string; text?: string }[])
          .map((block) => block.text ?? "")
          .join(" ");
        fail(name, `the connector answered with an error: ${text}`);
        return undefined;
      }
      const parsed = tools[name].output.safeParse(result.structuredContent);
      if (!parsed.success) {
        fail(name, `the answer does not match the contract: ${issuesOf(parsed.error)}`);
        return undefined;
      }
      return parsed.data as Output<T>;
    } catch (error) {
      fail(name, error instanceof Error ? error.message : String(error));
      return undefined;
    }
  }

  try {
    await client.connect(new StdioClientTransport({ command: options.command, args: options.args }));
    pass("start", "the connector started and speaks MCP");
  } catch (error) {
    fail("start", error instanceof Error ? error.message : String(error));
    return report;
  }

  try {
    const { tools: offered } = await client.listTools();
    const names = new Set(offered.map((tool) => tool.name));
    const missing = REQUIRED_TOOLS.filter((name) => !names.has(name));
    if (missing.length > 0) {
      fail("tools", `missing required tools: ${missing.join(", ")}`);
      return report;
    }
    pass("tools", [...names].join(", "));

    const about = await call("describe", {});
    if (!about) return report;
    pass("describe", `${about.name} (${about.id}), ${about.fields.length} field(s)`);

    const given = { ...options.settings, ...options.secrets };
    const unfilled = about.fields.filter((field) => field.required && !given[field.key]).map((field) => field.key);
    if (unfilled.length > 0) {
      fail("configure", `no value for required field(s): ${unfilled.join(", ")}. Put them in the .secrets file.`);
      return report;
    }
    const configured = await call("configure", {
      settings: options.settings ?? {},
      secrets: options.secrets ?? {},
    });
    if (!configured) return report;
    pass("configure");

    const auth = await call("check_auth", {});
    if (!auth) return report;
    if (!auth.ok) {
      fail("check_auth", auth.message ?? "not ok, and the connector gave no message saying what to do");
      return report;
    }
    pass("check_auth");

    const requested = { from: options.from, to: options.to };
    const first = await call("list_events", requested);
    if (!first) return report;
    const problems = eventProblems(first, requested);
    if (problems.length > 0) {
      fail("list_events", problems.join("; "));
      return report;
    }
    report.events = first.events;
    pass("list_events", `${first.events.length} event(s), covered ${first.covered.from}..${first.covered.to}`);

    // Horus matches events between syncs by external_id, so asking twice must
    // give the same IDs.
    const second = await call("list_events", requested);
    if (!second) return report;
    const before = new Set(first.events.map((event) => event.external_id));
    const changed = second.events.filter((event) => !before.has(event.external_id)).length;
    if (changed > 0 || second.events.length !== first.events.length) {
      fail("stable ids", "a second identical call returned different external_ids");
      return report;
    }
    pass("stable ids");

    const since = new Date(Date.now() - 30 * 24 * 60 * 60 * 1000).toISOString();
    if (about.notifications) {
      const answer = await call("list_notifications", { since });
      if (!answer) return report;
      report.notifications = answer.notifications;
      pass("list_notifications", `${answer.notifications.length} notification(s)`);
    }

    if (about.messages) {
      const answer = await call("list_messages", { since });
      if (!answer) return report;
      const seen = new Set<string>();
      for (const message of answer.messages) {
        if (seen.has(message.external_id)) {
          fail("list_messages", `external_id "${message.external_id}" appears more than once`);
          return report;
        }
        seen.add(message.external_id);
      }
      report.messages = answer.messages;
      pass("list_messages", `${answer.messages.length} message(s)`);
    }

    if (about.courses) {
      const answer = await call("list_courses", {});
      if (!answer) return report;
      const seen = new Set<string>();
      for (const course of answer.courses) {
        if (seen.has(course.external_id)) {
          fail("list_courses", `external_id "${course.external_id}" appears more than once`);
          return report;
        }
        seen.add(course.external_id);
      }
      report.courses = answer.courses;
      pass("list_courses", `${answer.courses.length} course(s)`);
    }

    report.ok = true;
    return report;
  } finally {
    await client.close().catch(() => undefined);
  }
}
