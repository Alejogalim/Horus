/**
 * What the save indicator says, worked out from what has happened rather than
 * from the latest state alone. A pause in typing flips the editor from "saved"
 * to "pending" to "saving" within half a second; showing each of those is what
 * made the screen blink like an error. Here only the facts matter: the last
 * save that succeeded, and since when one is in flight.
 */

export type SaveState = "idle" | "pending" | "saving" | "saved" | "error";

/** A save says "Saving…" only once it has taken this long. */
export const SLOW_SAVE_MS = 600;
/** "Saved" stays for two seconds after the last change, then fades away. */
export const SAVED_SHOW_MS = 2000;

export interface SaveMarks {
  /** When a save last succeeded, if ever: "Saved" is never claimed without one. */
  savedAt: number | null;
  /** The last edit or save, so typing keeps "Saved" up instead of blinking it. */
  changedAt: number | null;
  /** When the save now in flight started, if one is. */
  savingSince: number | null;
  /** An error that no later save has cleared yet. */
  failed: boolean;
}

export const NO_MARKS: SaveMarks = { savedAt: null, changedAt: null, savingSince: null, failed: false };

export interface SaveNotice {
  label: "" | "Saving…" | "Saved" | "Not saved";
  /** Milliseconds until it changes by itself; absent when it waits on a save. */
  expires?: number;
}

export function saveNotice(marks: SaveMarks, now: number): SaveNotice {
  if (marks.failed) return { label: "Not saved" };
  const { savedAt, changedAt, savingSince } = marks;
  if (savingSince !== null && now - savingSince >= SLOW_SAVE_MS) return { label: "Saving…" };
  if (savedAt !== null && changedAt !== null && now - changedAt < SAVED_SHOW_MS) {
    return { label: "Saved", expires: SAVED_SHOW_MS - (now - changedAt) };
  }
  return { label: "" };
}

/**
 * Folds a new save state into the marks. An edit waiting inside the debounce
 * window neither clears "Saved" nor starts a "Saving…": it only holds the
 * notice up, which is the whole point.
 */
export function advance(marks: SaveMarks, state: SaveState, now: number): SaveMarks {
  switch (state) {
    case "pending":
      return marks.changedAt === now ? marks : { ...marks, changedAt: now };
    case "saving":
      // A second keystroke during one save must not restart its clock. The
      // error stays until this save reports back: a retry may fail too.
      return marks.savingSince !== null
        ? marks
        : { ...marks, changedAt: now, savingSince: now };
    case "saved":
      return { savedAt: now, changedAt: now, savingSince: null, failed: false };
    case "error":
      return { ...marks, savingSince: null, failed: true };
    default:
      return marks;
  }
}

/** The next moment the notice would change by itself, or null for "not soon". */
export function nextWake(marks: SaveMarks, now: number): number | null {
  if (marks.failed) return null;
  const due: number[] = [];
  if (marks.savingSince !== null && now - marks.savingSince < SLOW_SAVE_MS) {
    due.push(marks.savingSince + SLOW_SAVE_MS);
  }
  if (marks.savedAt !== null && marks.changedAt !== null && now - marks.changedAt < SAVED_SHOW_MS) {
    due.push(marks.changedAt + SAVED_SHOW_MS);
  }
  return due.length > 0 ? Math.min(...due) : null;
}
