import { expect, test } from "vitest";
import { AUTO_LOCK_CHOICES, AUTO_LOCK_DEFAULT, autoLockLabel } from "./autoLock";

test("the choices are the ones the backend accepts, including never", () => {
  expect(AUTO_LOCK_CHOICES).toEqual([5, 15, 30, 60, 0]);
  expect(AUTO_LOCK_CHOICES).toContain(AUTO_LOCK_DEFAULT);
  // 0 means never and must always be offered.
  expect(AUTO_LOCK_CHOICES).toContain(0);
});

test("every choice has a calm label", () => {
  expect(autoLockLabel(0)).toBe("Never");
  expect(autoLockLabel(5)).toBe("After 5 minutes");
  expect(autoLockLabel(15)).toBe("After 15 minutes");
  expect(autoLockLabel(30)).toBe("After 30 minutes");
  expect(autoLockLabel(60)).toBe("After 1 hour");
});
