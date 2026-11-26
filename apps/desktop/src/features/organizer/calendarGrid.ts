/**
 * Pure slicing for the week and month grids: which days a view shows, and
 * which day an event lands in. Europe/Stockholm is the user's home zone, so
 * day boundaries are read through the `en-CA` ISO formatter like the screen
 * does; every date here is a `YYYY-MM-DD` string.
 */
import type { OrganizerEvent } from "../../lib/ipc";

/** The week starts Monday for the Europe/Stockholm user. */
export const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const ISO_DATE = new Intl.DateTimeFormat("en-CA", {
  timeZone: "Europe/Stockholm",
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});

export type ViewMode = "list" | "week" | "month";

/** `YYYY-MM-DD` of an instant in the home zone, or "" for an unusable input. */
export function isoDayOf(timestamp: string): string {
  const date = new Date(timestamp);
  return Number.isNaN(date.valueOf()) ? "" : ISO_DATE.format(date);
}

/** The Monday of the week holding `iso`, as `YYYY-MM-DD`. */
export function weekStart(iso: string): string {
  const date = dateAtNoon(iso);
  const offset = (date.getDay() + 6) % 7;
  date.setDate(date.getDate() - offset);
  return isoDayOf(date.toISOString());
}

/** `true` when the two `YYYY-MM-DD` strings fall in the same Monday week. */
export function sameWeek(a: string, b: string): boolean {
  return weekStart(a) === weekStart(b);
}

/** The first day of the month holding `iso`. */
export function monthStart(iso: string): string {
  const date = dateAtNoon(iso);
  date.setDate(1);
  return isoDayOf(date.toISOString());
}

/** The month after `iso`'s month, as the `YYYY-MM-DD` of its 1st. */
export function nextMonth(iso: string): string {
  const date = dateAtNoon(iso);
  date.setDate(1);
  date.setMonth(date.getMonth() + 1);
  return isoDayOf(date.toISOString());
}

/** The month before `iso`'s month, as the `YYYY-MM-DD` of its 1st. */
export function prevMonth(iso: string): string {
  const date = dateAtNoon(iso);
  date.setDate(1);
  date.setMonth(date.getMonth() - 1);
  return isoDayOf(date.toISOString());
}

/** `iso` shifted by `offset` days, as `YYYY-MM-DD`. */
export function dayStart(iso: string, offset: number): string {
  const date = dateAtNoon(iso);
  date.setDate(date.getDate() + offset);
  return isoDayOf(date.toISOString());
}

/**
 * The 6×7 slices calendars conventionally draw. Months that fit in five
 * weeks still return six rows, all leading/trailing cells `null` — callers
 * know the last row is filler when its first day is `null`.
 */
export function monthGrid(iso: string): (string | null)[][] {
  const first = dateAtNoon(monthStart(iso));
  const leading = (first.getDay() + 6) % 7;
  const cells: (string | null)[] = Array.from({ length: leading }, () => null);
  const cursor = new Date(first);
  while (cursor.getMonth() === first.getMonth()) {
    cells.push(isoDayOf(cursor.toISOString()));
    cursor.setDate(cursor.getDate() + 1);
  }
  while (cells.length % 7 !== 0) cells.push(null);
  const rows: (string | null)[][] = [];
  for (let index = 0; index < cells.length; index += 7) {
    rows.push(cells.slice(index, index + 7));
  }
  return rows;
}

/** The seven `YYYY-MM-DD` days of the week holding `iso`, Monday first. */
export function weekDays(iso: string): string[] {
  const start = dateAtNoon(weekStart(iso));
  const days: string[] = [];
  for (let index = 0; index < 7; index++) {
    const day = new Date(start);
    day.setDate(start.getDate() + index);
    days.push(isoDayOf(day.toISOString()));
  }
  return days;
}

/** The events whose `startDate` is `iso`, sorted all-day first. */
export function eventsOf(
  events: OrganizerEvent[],
  iso: string,
): OrganizerEvent[] {
  const day = events.filter((event) => event.startDate === iso);
  return day.sort((a, b) => {
    if (a.allDay !== b.allDay) return a.allDay ? -1 : 1;
    return a.start.localeCompare(b.start);
  });
}

/** `true` when `event` belongs to `iso` (all-day events span to `end`). */
export function coversDay(event: OrganizerEvent, iso: string): boolean {
  if (event.startDate === iso) return true;
  if (!event.allDay || !event.end) return false;
  return event.startDate < iso && iso <= event.end.slice(0, 10);
}

/** Events for a week or month cell: all-day spans first, then timed. */
export function cellEvents(
  events: OrganizerEvent[],
  iso: string,
): { allDay: OrganizerEvent[]; timed: OrganizerEvent[] } {
  const rows = eventsOf(events, iso);
  return {
    allDay: rows.filter((event) => event.allDay),
    timed: rows.filter((event) => !event.allDay),
  };
}

function dateAtNoon(iso: string): Date {
  return new Date(`${iso}T12:00:00`);
}
