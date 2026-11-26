// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import type { OrganizerSource } from "../../lib/ipc";
import { readView, sourceSlot, writeView, type CalendarView } from "./organizerViews";

function source(id: string, name = id): OrganizerSource {
  return {
    id,
    name,
    status: "ready",
    statusMessage: null,
    lastSyncAt: null,
    lastOkAt: null,
    hiddenFromApps: false,
  };
}

it("a source keeps its palette slot across screen loads", () => {
  expect(sourceSlot(source("vklass"))).toBe(sourceSlot(source("vklass")));
  expect(sourceSlot(source("vklass", "School"))).toBe(sourceSlot(source("vklass", "Renamed")));
});

it("slots stay inside the palette", () => {
  for (const id of ["vklass", "gmail", "a", "b", "school-2026", "zzzzz"]) {
    expect(sourceSlot(source(id))).toBeLessThanOrEqual(9);
  }
});

afterEach(() => {
  vi.unstubAllGlobals();
  window.localStorage.clear();
});

it("the remembered view reads back, and junk falls back to the list", () => {
  expect(readView()).toBe("list");
  writeView("week" satisfies CalendarView);
  expect(readView()).toBe("week");
  writeView("month" satisfies CalendarView);
  expect(readView()).toBe("month");
  window.localStorage.setItem("horus.organizer.view", "space");
  expect(readView()).toBe("list");
});

it("an unusable store still reads as the list view", () => {
  vi.stubGlobal(
    "window",
    Object.assign(Object.create(null), {
      localStorage: {
        getItem: () => {
          throw new Error("locked");
        },
        setItem: () => {
          throw new Error("locked");
        },
      },
    }),
  );
  expect(readView()).toBe("list");
  expect(() => writeView("week")).not.toThrow();
});
