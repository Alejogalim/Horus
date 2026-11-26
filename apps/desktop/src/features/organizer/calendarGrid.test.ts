import { expect, it } from "vitest";
import type { OrganizerEvent } from "../../lib/ipc";
import {
  coversDay,
  dayStart,
  eventsOf,
  monthGrid,
  nextMonth,
  prevMonth,
  sameWeek,
  weekDays,
  weekStart,
} from "./calendarGrid";

function event(overrides: Partial<OrganizerEvent> = {}): OrganizerEvent {
  return {
    id: overrides.id ?? "e1",
    title: overrides.title ?? "A lesson",
    allDay: overrides.allDay ?? false,
    start: overrides.start ?? "2026-11-16T09:00:00+01:00",
    end: overrides.end ?? null,
    startDate: overrides.startDate ?? "2026-11-16",
    kind: overrides.kind ?? "class",
    cancelled: overrides.cancelled ?? false,
    location: overrides.location ?? null,
    description: overrides.description ?? null,
    url: overrides.url ?? null,
  };
}

it("the week starts on Monday", () => {
  expect(weekStart("2026-11-16")).toBe("2026-11-16"); // Monday
  expect(weekStart("2026-11-22")).toBe("2026-11-16"); // Sunday
  expect(weekStart("2026-11-15")).toBe("2026-11-09"); // Sunday before
});

it("the week days run Monday to Sunday", () => {
  expect(weekDays("2026-11-18")).toEqual([
    "2026-11-16",
    "2026-11-17",
    "2026-11-18",
    "2026-11-19",
    "2026-11-20",
    "2026-11-21",
    "2026-11-22",
  ]);
});

it("Monday and Sunday agree they share a week", () => {
  expect(sameWeek("2026-11-16", "2026-11-22")).toBe(true);
  expect(sameWeek("2026-11-22", "2026-11-23")).toBe(false);
});

it("November 2026 needs six weeks", () => {
  // The 1st is a Sunday: six leading cells, 30 days, 36 cells → 6 rows.
  const rows = monthGrid("2026-11-26");
  expect(rows).toHaveLength(6);
  expect(rows[0]).toEqual([null, null, null, null, null, null, "2026-11-01"]);
  expect(rows[5]).toEqual([
    "2026-11-30",
    null,
    null,
    null,
    null,
    null,
    null,
  ]);
});

it("June 2026 fits five weeks", () => {
  // The 1st is a Monday: no leading cells, 30 days → 30 cells → 5 rows.
  const rows = monthGrid("2026-06-14");
  expect(rows).toHaveLength(5);
  expect(rows[0]?.[0]).toBe("2026-06-01");
  expect(rows[4]).toEqual([
    "2026-06-29",
    "2026-06-30",
    null,
    null,
    null,
    null,
    null,
  ]);
});

it("a month touching six weeks gets six rows", () => {
  // August 2026: the 1st is a Saturday, 31 days → 37 cells → 6 rows.
  const rows = monthGrid("2026-08-12");
  expect(rows).toHaveLength(6);
  expect(rows[0]?.[5]).toBe("2026-08-01");
  expect(rows[5]?.[0]).toBe("2026-08-31");
  expect(rows[5]?.[1]).toBeNull();
});

it("month stepping crosses the year correctly", () => {
  expect(nextMonth("2026-12-10")).toBe("2027-01-01");
  expect(prevMonth("2027-01-10")).toBe("2026-12-01");
});

it("a day shifts by whole days across the month edge", () => {
  expect(dayStart("2026-10-31", 1)).toBe("2026-11-01");
  expect(dayStart("2026-11-01", -1)).toBe("2026-10-31");
});

it("a day lists its own events, all-day first", () => {
  const allDay = event({ id: "a", allDay: true, start: "2026-11-16" });
  const early = event({ id: "b", start: "2026-11-16T08:00:00+01:00" });
  const late = event({ id: "c", start: "2026-11-16T13:00:00+01:00" });
  const elsewhere = event({ id: "d", startDate: "2026-11-17" });
  expect(eventsOf([late, elsewhere, early, allDay], "2026-11-16")).toEqual([
    allDay,
    early,
    late,
  ]);
});

it("an all-day span covers its later days too", () => {
  const trip = event({
    id: "t",
    allDay: true,
    start: "2026-11-16",
    end: "2026-11-18",
  });
  expect(coversDay(trip, "2026-11-16")).toBe(true);
  expect(coversDay(trip, "2026-11-18")).toBe(true);
  expect(coversDay(trip, "2026-11-19")).toBe(false);
  expect(coversDay(trip, "2026-11-15")).toBe(false);
});

it("a timed event covers only its own day", () => {
  const lesson = event({ id: "l", start: "2026-11-16T09:00:00+01:00" });
  expect(coversDay(lesson, "2026-11-16")).toBe(true);
  expect(coversDay(lesson, "2026-11-17")).toBe(false);
});
