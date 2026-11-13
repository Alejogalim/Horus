// @vitest-environment happy-dom
import { beforeEach, expect, test } from "vitest";
import { AUTO_LOCK_DEFAULT, autoLockMinutes, setAutoLockMinutes, shouldLock } from "./autoLock";

beforeEach(() => localStorage.clear());

test("locks only after the full idle time, and never when turned off", () => {
  const start = 1_000_000;
  expect(shouldLock(start, start + 14 * 60_000, 15)).toBe(false);
  expect(shouldLock(start, start + 15 * 60_000, 15)).toBe(true);
  expect(shouldLock(start, start + 24 * 60 * 60_000, 0)).toBe(false);
});

test("the preference falls back to the default for missing or odd values", () => {
  expect(autoLockMinutes()).toBe(AUTO_LOCK_DEFAULT);
  setAutoLockMinutes(0);
  expect(autoLockMinutes()).toBe(0);
  setAutoLockMinutes(30);
  expect(autoLockMinutes()).toBe(30);
  localStorage.setItem("horus.autoLockMinutes", "7");
  expect(autoLockMinutes()).toBe(AUTO_LOCK_DEFAULT);
  localStorage.setItem("horus.autoLockMinutes", "abc");
  expect(autoLockMinutes()).toBe(AUTO_LOCK_DEFAULT);
});
