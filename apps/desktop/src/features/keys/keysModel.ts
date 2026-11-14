import type { KeyDraft, KeyItem, KeyKind } from "../../lib/ipc";

/** What each kind of key shows in the form and in the detail view. */
export interface KindInfo {
  kind: KeyKind;
  /** The name in the sidebar and on the badge. */
  label: string;
  /** One line explaining what the kind is for. */
  hint: string;
  username: boolean;
  url: boolean;
  notes: boolean;
  /** The label above the secret field. */
  secretLabel: string;
  /** Secure notes get a textarea: their body is the secret. */
  secretMultiline: boolean;
}

export const KEY_KINDS: KindInfo[] = [
  {
    kind: "password",
    label: "Password",
    hint: "A username and a password, for a site or a network.",
    username: true,
    url: true,
    notes: false,
    secretLabel: "Password",
    secretMultiline: false,
  },
  {
    kind: "api_key",
    label: "API key",
    hint: "A token for a service, with where it is used.",
    username: false,
    url: true,
    notes: true,
    secretLabel: "API key",
    secretMultiline: false,
  },
  {
    kind: "note",
    label: "Secure note",
    hint: "Text that must stay encrypted: a code, a recovery phrase.",
    username: false,
    url: false,
    notes: false,
    secretLabel: "Note",
    secretMultiline: true,
  },
];

export function kindInfo(kind: KeyKind): KindInfo {
  return KEY_KINDS.find((info) => info.kind === kind) ?? KEY_KINDS[0]!;
}

export function kindLabel(kind: string): string {
  return KEY_KINDS.find((info) => info.kind === kind)?.label ?? "Key";
}

export function emptyDraft(kind: KeyKind = "password"): KeyDraft {
  return {
    name: "",
    kind,
    username: null,
    url: null,
    notes: null,
    usedBy: null,
  };
}

export function draftFromKey(key: KeyItem): KeyDraft {
  return {
    name: key.name,
    kind: key.kind,
    username: key.username,
    url: key.url,
    notes: key.notes,
    usedBy: key.usedBy,
  };
}

/** Drop the fields a kind does not use, so nothing irrelevant is stored. */
export function draftForKind(draft: KeyDraft, kind: KeyKind): KeyDraft {
  const info = kindInfo(kind);
  return {
    name: draft.name.trim(),
    kind,
    username: info.username ? draft.username : null,
    url: info.url ? draft.url : null,
    notes: info.notes ? draft.notes : null,
    // The source marker stays until slice 3.5 writes it on its own.
    usedBy: draft.usedBy,
  };
}

function classesIn(secret: string): { lower: boolean; upper: boolean; digit: boolean; other: boolean } {
  return {
    lower: /[a-z]/.test(secret),
    upper: /[A-Z]/.test(secret),
    digit: /\d/.test(secret),
    other: /[^A-Za-z0-9]/.test(secret),
  };
}

/**
 * A rough strength hint, not a promise: it rewards length and the number of
 * character classes. The generator's own passwords land in "Strong".
 */
export function strength(secret: string): { score: 0 | 1 | 2 | 3 | 4; label: string } {
  const length = secret.length;
  if (length === 0) return { score: 0, label: "Empty" };
  const classes = classesIn(secret);
  const used = Number(classes.lower) + Number(classes.upper) + Number(classes.digit) + Number(classes.other);
  const bits = length * Math.log2(26 + 26 * Number(classes.upper) + 10 * Number(classes.digit) + 30 * Number(classes.other));
  const score = Math.min(4, Math.max(0, Math.floor((bits - 20) / 20)) + (used >= 3 ? 1 : 0)) as 0 | 1 | 2 | 3 | 4;
  const labels = ["Weak", "Weak", "Fair", "Good", "Strong"] as const;
  return { score, label: labels[score] ?? "Weak" };
}

/** "last day" or "12 days left", for the Keys trash. */
export function trashDaysLeft(deletedAt: number, now = Date.now()): string {
  const day = 24 * 60 * 60 * 1000;
  const left = 30 - Math.floor((now - deletedAt) / day);
  return left <= 1 ? "last day" : `${left} days left`;
}

export function breachText(count: number): string {
  if (count === 0) return "No known leaks for this secret.";
  return `Found in ${count.toLocaleString("en-GB")} known ${count === 1 ? "breach" : "breaches"}.`;
}

/** The line under a key's name in the sidebar. */
export function keySubtitle(key: KeyItem): string {
  if (key.username) return key.username;
  if (key.kind === "note") return "Secure note";
  if (key.url) return key.url;
  return kindLabel(key.kind);
}
