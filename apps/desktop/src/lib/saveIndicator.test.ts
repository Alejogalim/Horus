import { expect, it } from "vitest";
import {
  NO_MARKS,
  SAVED_SHOW_MS,
  SLOW_SAVE_MS,
  advance,
  nextWake,
  saveNotice,
} from "./saveIndicator";

const T0 = 1_000_000;

it("a quick save says nothing while it runs, then Saved for two seconds", () => {
  const saving = advance(NO_MARKS, "saving", T0);
  expect(saveNotice(saving, T0 + 100).label).toBe("");
  const saved = advance(saving, "saved", T0 + 300);
  expect(saveNotice(saved, T0 + 300)).toEqual({ label: "Saved", expires: SAVED_SHOW_MS });
  expect(saveNotice(saved, T0 + 300 + SAVED_SHOW_MS).label).toBe("");
});

it("a save slower than 600 ms says Saving…, then Saved", () => {
  const saving = advance(NO_MARKS, "saving", T0);
  expect(saveNotice(saving, T0 + SLOW_SAVE_MS - 1).label).toBe("");
  expect(saveNotice(saving, T0 + SLOW_SAVE_MS).label).toBe("Saving…");
  const saved = advance(saving, "saved", T0 + 5_000);
  expect(saveNotice(saved, T0 + 5_000).label).toBe("Saved");
});

it("a second keystroke does not restart a save's clock or clear the text", () => {
  const saving = advance(NO_MARKS, "saving", T0);
  // A repeated "saving" while one is in flight is not a new fact at all.
  expect(advance(saving, "saving", T0 + 200)).toEqual(saving);
  // A keystroke inside the save is; it holds the notice up, not the save clock.
  const typed = advance(saving, "pending", T0 + 300);
  expect(typed.savingSince).toBe(T0);
  expect(typed.changedAt).toBe(T0 + 300);
  // "idle" and an untouched clock change nothing.
  expect(advance(NO_MARKS, "idle", T0 + 300)).toEqual(NO_MARKS);
  // The slow-save threshold still counts from the start, not the last keystroke.
  expect(saveNotice(typed, T0 + SLOW_SAVE_MS).label).toBe("Saving…");
});

it("keeps Saved up while the person keeps typing, then fades after 2 s quiet", () => {
  const saved = advance(NO_MARKS, "saved", T0);
  // A keystroke a second later holds the notice and moves its fade deadline.
  const typing = advance(saved, "pending", T0 + 1_000);
  expect(typing.savedAt).toBe(T0);
  expect(saveNotice(typing, T0 + 1_500).label).toBe("Saved");
  expect(saveNotice(typing, T0 + 1_000 + SAVED_SHOW_MS).label).toBe("");
});

it("keeps only an unresolved error on screen and in red", () => {
  const failed = advance(advance(NO_MARKS, "saving", T0), "error", T0 + 800);
  expect(saveNotice(failed, T0 + 60_000).label).toBe("Not saved");
  expect(nextWake(failed, T0 + 60_000)).toBeNull();
  // Only a save that succeeds clears it; a retry starting has not yet.
  const retrying = advance(failed, "saving", T0 + 61_000);
  expect(saveNotice(retrying, T0 + 61_000).label).toBe("Not saved");
  const recovered = advance(retrying, "saved", T0 + 61_100);
  expect(recovered.failed).toBe(false);
  expect(saveNotice(recovered, T0 + 61_100).label).toBe("Saved");
});

it("never claims Saved before a save has succeeded", () => {
  const typing = advance(NO_MARKS, "pending", T0);
  expect(saveNotice(typing, T0 + 100).label).toBe("");
  expect(nextWake(typing, T0 + 100)).toBeNull();
});

it("wakes exactly when the notice would change", () => {
  const saving = advance(NO_MARKS, "saving", T0);
  expect(nextWake(saving, T0 + 100)).toBe(T0 + SLOW_SAVE_MS);
  const saved = advance(saving, "saved", T0 + 700);
  expect(nextWake(saved, T0 + 700)).toBe(T0 + 700 + SAVED_SHOW_MS);
  expect(nextWake(saved, T0 + 700 + SAVED_SHOW_MS)).toBeNull();
});
