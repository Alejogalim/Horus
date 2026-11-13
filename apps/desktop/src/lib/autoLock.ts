/**
 * Auto-lock: the vault locks itself after a stretch with no keyboard or
 * pointer activity. The choice is a per-device preference, not a secret.
 */
const KEY = "horus.autoLockMinutes";
export const AUTO_LOCK_CHOICES = [5, 15, 30, 60, 0] as const;
export const AUTO_LOCK_DEFAULT = 15;

/** Minutes of inactivity before locking; 0 means never. */
export function autoLockMinutes(): number {
  const stored = Number(localStorage.getItem(KEY) ?? "");
  return (AUTO_LOCK_CHOICES as readonly number[]).includes(stored) && localStorage.getItem(KEY) !== null
    ? stored
    : AUTO_LOCK_DEFAULT;
}

export function setAutoLockMinutes(minutes: number): void {
  localStorage.setItem(KEY, String(minutes));
}

export function shouldLock(lastActivity: number, now: number, minutes: number): boolean {
  return minutes > 0 && now - lastActivity >= minutes * 60_000;
}

export function autoLockLabel(minutes: number): string {
  if (minutes === 0) return "Never";
  return minutes === 60 ? "After 1 hour" : `After ${minutes} minutes`;
}
