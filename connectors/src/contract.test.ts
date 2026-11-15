import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";
import { checkConnector, eventProblems } from "./check.ts";
import { contractJsonSchema, Event } from "./contract.ts";

const timed = {
  external_id: "a",
  title: "Maths",
  all_day: false,
  start: "2026-11-13T08:15:00+01:00",
  end: "2026-11-13T09:35:00+01:00",
  kind: "class",
};

test("an event must use the date format that matches all_day", () => {
  expect(Event.safeParse(timed).success).toBe(true);
  expect(Event.safeParse({ ...timed, all_day: true }).success).toBe(false);
  expect(Event.safeParse({ ...timed, start: "2026-11-13T08:15:00" }).success).toBe(false);
  expect(Event.safeParse({ ...timed, all_day: true, start: "2026-11-13", end: "2026-11-14" }).success).toBe(true);
});

test("an event cannot end before it starts", () => {
  expect(Event.safeParse({ ...timed, end: "2026-11-13T07:00:00+01:00" }).success).toBe(false);
  // Same instant written in two offsets is not "before".
  expect(Event.safeParse({ ...timed, end: "2026-11-13T07:15:00Z" }).success).toBe(true);
});

test("duplicate ids and a covered window outside the request are reported", () => {
  const event = Event.parse(timed);
  const requested = { from: "2026-11-01", to: "2026-11-30" };
  expect(eventProblems({ events: [event], covered: requested }, requested)).toEqual([]);
  expect(eventProblems({ events: [event, event], covered: requested }, requested)).toHaveLength(1);
  expect(eventProblems({ events: [], covered: { from: "2026-10-01", to: "2026-11-30" } }, requested)).toHaveLength(1);
});

test("contract.schema.json matches contract.ts (run `pnpm schema` if this fails)", () => {
  const file = fileURLToPath(new URL("../contract.schema.json", import.meta.url));
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(contractJsonSchema());
});

test("the mock connector passes the full check", async () => {
  const report = await checkConnector({
    command: process.execPath,
    args: [fileURLToPath(new URL("./mock/index.ts", import.meta.url))],
    settings: { student_name: "Test Student" },
    from: "2026-11-09",
    to: "2026-11-15",
  });
  expect(report.steps.filter((step) => !step.ok)).toEqual([]);
  expect(report.ok).toBe(true);
  // Five weekdays of two lessons, one test, one deadline.
  expect(report.events).toHaveLength(12);
  expect(report.notifications).toHaveLength(1);
  expect(report.messages).toHaveLength(1);
  expect(report.courses).toHaveLength(2);
});
