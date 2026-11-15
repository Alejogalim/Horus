/**
 * Pure helpers for the Connected apps screen, kept out of the component so the
 * rules are testable without a DOM.
 *
 * The scope model is deliberately plain strings, so later parts (collections,
 * semantic search) add a scope without this file changing shape.
 */
import type { ScopeInput } from "../../lib/ipc";

/** The scopes the door knows. Later parts add their own line. */
export const KNOWN_SCOPES: { id: string; label: string; hint: string }[] = [
  { id: "life:read", label: "Read Life", hint: "Search pages and read their text, links and tags." },
  { id: "life:inbox", label: "Write to the Inbox", hint: "Add notes and proposed edits to an Inbox you review. Never changes pages." },
  {
    id: "collections:read",
    label: "Read collections",
    hint: "Read structured lists such as Books, Tasks or Reading, and their entries.",
  },
  {
    id: "semantic:read",
    label: "Search by meaning",
    hint: "Find notes by what they mean. Arrives with semantic search.",
  },
  {
    id: "projects:read",
    label: "Read projects",
    hint: "List projects, read their map and notes, and keep doing it while the vault is locked.",
  },
  {
    id: "projects:write",
    label: "Write to projects",
    hint: "Add notes, tags, links, tour steps and draft tours. Never changes files on disk.",
  },
  {
    id: "documents:read",
    label: "Read documents",
    hint: "Read document names and extracted text. Never the original files or where they are stored.",
  },
  {
    id: "calendar:read",
    label: "Read calendar",
    hint: "Read calendar events for the days it asks about. Never links or the connector's own ids.",
  },
  {
    id: "mail:read",
    label: "Read mail",
    hint: "Read message sender, subject and text from your connected sources. Never attachments or links.",
  },
];

/** The scopes a new app gets: the three things an assistant usually needs. */
export const DEFAULT_SCOPES = ["life:read", "calendar:read", "mail:read"];

/** One line per page id, so a pairing can name a page the app may read. */
export function parseTagList(text: string): string[] {
  return unique(
    text
      .split(/[,\n]/)
      .map((tag) => tag.trim().replace(/^#/, "").toLowerCase())
      .filter((tag) => tag.length > 0),
  );
}

export function unique(values: string[]): string[] {
  return [...new Set(values)];
}

/** Toggle one scope id, keeping the original order of `KNOWN_SCOPES`. */
export function toggleSection(current: string[], id: string): string[] {
  const next = current.includes(id) ? current.filter((value) => value !== id) : [...current, id];
  const order = KNOWN_SCOPES.map((scope) => scope.id);
  return [...next].sort((a, b) => order.indexOf(a) - order.indexOf(b));
}

/** Whether a pairing can be submitted. */
export function canPair(name: string, sections: string[]): boolean {
  return name.trim().length > 0 && sections.length > 0;
}

/** Build the command line shown after pairing, escaped for a shell. */
export function mcpCommand(helperPath: string, token: string): string {
  return `claude mcp add horus -- ${helperPath} --token ${token}`;
}

/** A token is safe to copy into a shell word only when it needs no quoting. */
export function shellQuote(word: string): string {
  return /^[A-Za-z0-9_./:=+-]+$/.test(word) ? word : `'${word.replace(/'/g, `'\\''`)}'`;
}

/** How the log shows a result code. */
export function resultLabel(code: string): string {
  switch (code) {
    case "ok":
      return "Read";
    case "forbidden":
      return "Refused by scope";
    case "locked":
      return "Refused, vault locked";
    case "unauthorized":
      return "Refused, bad token";
    case "not_found":
      return "Nothing found";
    case "invalid_input":
      return "Bad request";
    case "rate_limited":
      return "Rate limited";
    default:
      return "Failed";
  }
}

/** Whether a log line was a refusal, so the screen can mark it. */
export function isRefusal(code: string): boolean {
  return code !== "ok" && code !== "not_found";
}

/** A short, readable label for a scope section. */
export function scopeLabel(id: string): string {
  return KNOWN_SCOPES.find((scope) => scope.id === id)?.label ?? id;
}

/** The scope sections to offer when editing an existing app. */
export function scopesFrom(
  sections: string[],
  tags: string[],
  subtrees: string[],
  collections: string[] = [],
  documentFolders: string[] = [],
): ScopeInput {
  return { sections, tags, subtrees, collections, document_folders: documentFolders };
}
