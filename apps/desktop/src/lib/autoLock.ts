/**
 * Auto-lock: the choices the vault panel offers and their labels.
 *
 * The timer itself lives in Rust now (the webview is the untrusted side and a
 * reload must not reset the clock), so this module only describes the
 * preference. The values match the backend's `AUTO_LOCK_CHOICES`.
 */
export const AUTO_LOCK_CHOICES = [5, 15, 30, 60, 0] as const;
export const AUTO_LOCK_DEFAULT = 15;

export function autoLockLabel(minutes: number): string {
  if (minutes === 0) return "Never";
  return minutes === 60 ? "After 1 hour" : `After ${minutes} minutes`;
}
