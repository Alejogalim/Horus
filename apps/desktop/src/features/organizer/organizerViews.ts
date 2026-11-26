/**
 * Pure helpers for the Organizer's week and month views, beside the slicing
 * in calendarGrid.ts: how a source gets its palette slot, how the remembered
 * view choice reads and writes, and how a day's chips pack into a cell.
 */
import type { OrganizerSource } from "../../lib/ipc";
import { folderSlot } from "../projects/graphModel";

/** Storage key for the remembered calendar view. */
const VIEW_KEY = "horus.organizer.view";

export type CalendarView = "list" | "week" | "month";

/** The views the switcher offers, in order. */
export const CALENDAR_VIEWS: { id: CalendarView; label: string }[] = [
  { id: "list", label: "Days" },
  { id: "week", label: "Week" },
  { id: "month", label: "Month" },
];

export function readView(): CalendarView {
  try {
    const raw = window.localStorage.getItem(VIEW_KEY);
    return raw === "week" || raw === "month" ? raw : "list";
  } catch {
    return "list";
  }
}

export function writeView(view: CalendarView): void {
  try {
    window.localStorage.setItem(VIEW_KEY, view);
  } catch {
    // The choice just isn't kept; the screen still works.
  }
}

/** A stable palette slot per source, so a name keeps its colour. */
export function sourceSlot(source: OrganizerSource): number {
  return folderSlot(source.id);
}
