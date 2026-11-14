/**
 * Pure helpers for the collections screen: field types and their operators,
 * how a value reads in a cell, and how a board groups entries. Kept out of the
 * components so the rules are testable without a DOM.
 */
import type {
  Choice,
  CollectionEntry,
  CollectionField,
  CsvColumnMapping,
  CsvPreview,
  FieldType,
  Filter,
  SortKey,
  ViewOptions,
} from "../../lib/ipc";

export const FIELD_TYPES: { id: FieldType; label: string; hint: string }[] = [
  { id: "text", label: "Text", hint: "A word, a sentence, a note." },
  { id: "number", label: "Number", hint: "A rating, an amount, a count." },
  { id: "date", label: "Date", hint: "A day, or a day and a time." },
  { id: "checkbox", label: "Checkbox", hint: "Done or not done." },
  { id: "select", label: "Select", hint: "One choice from a list." },
  { id: "multi_select", label: "Multi-select", hint: "Several choices from a list." },
  { id: "link", label: "Link to entry", hint: "A relation to another entry." },
  { id: "url", label: "URL", hint: "A web address." },
];

export const FIELD_TYPE_LABEL: Record<FieldType, string> = Object.fromEntries(
  FIELD_TYPES.map((type) => [type.id, type.label]),
) as Record<FieldType, string>;

/** Muted colours only: the red in the app stays the one accent. */
export const CHOICE_COLORS = ["stone", "amber", "blue", "green", "red", "violet"];

const OPERATORS: Record<FieldType, string[]> = {
  text: ["contains", "is", "is_not", "is_empty"],
  url: ["contains", "is", "is_not", "is_empty"],
  number: ["is", "gt", "gte", "lt", "lte", "is_empty"],
  date: ["is", "before", "after", "is_empty"],
  checkbox: ["checked", "unchecked"],
  select: ["is", "is_not", "is_empty"],
  multi_select: ["has", "has_not", "is_empty"],
  link: ["is", "is_not", "is_empty"],
};

export const OP_LABEL: Record<string, string> = {
  contains: "contains",
  is: "is",
  is_not: "is not",
  is_empty: "is empty",
  before: "is before",
  after: "is after",
  gt: "is more than",
  gte: "is at least",
  lt: "is less than",
  lte: "is at most",
  checked: "is checked",
  unchecked: "is unchecked",
  has: "has",
  has_not: "does not have",
};

export function opsFor(type: FieldType): string[] {
  return OPERATORS[type] ?? OPERATORS.text;
}

/** Operators that carry no value of their own. */
export function opNeedsValue(op: string): boolean {
  return !["is_empty", "checked", "unchecked"].includes(op);
}

export function choiceOf(field: CollectionField, id: unknown): Choice | undefined {
  return typeof id === "string"
    ? field.options.choices.find((choice) => choice.id === id)
    : undefined;
}

/** How a stored value reads in a cell or a summary line. */
export function displayValue(field: CollectionField, value: unknown): string {
  if (value === null || value === undefined) return "";
  switch (field.type) {
    case "checkbox":
      return value === true ? "Yes" : "No";
    case "select":
      return choiceOf(field, value)?.name ?? String(value);
    case "multi_select":
      return Array.isArray(value)
        ? value
            .map((id) => choiceOf(field, id)?.name ?? String(id))
            .filter(Boolean)
            .join(", ")
        : "";
    case "number":
      return typeof value === "number" ? String(value) : String(value);
    case "link": {
      const linked = value as { title?: unknown } | string | null;
      if (linked && typeof linked === "object" && typeof linked.title === "string") {
        return linked.title;
      }
      return "";
    }
    default:
      return String(value);
  }
}

/** The value a link cell holds, whether it came from the screen or the door. */
export function linkId(value: unknown): string {
  if (typeof value === "string") return value;
  if (value && typeof value === "object" && typeof (value as { id?: unknown }).id === "string") {
    return (value as { id: string }).id;
  }
  return "";
}

export interface BoardColumn {
  /** The choice id, or null for "No value". */
  id: string | null;
  name: string;
  color: string;
  entries: CollectionEntry[];
}

/** A board's columns: one per choice, in the field's order, then no value. */
export function groupEntriesByChoice(
  field: CollectionField,
  entries: CollectionEntry[],
): BoardColumn[] {
  const columns: BoardColumn[] = field.options.choices.map((choice) => ({
    id: choice.id,
    name: choice.name,
    color: choice.color,
    entries: [],
  }));
  const none: BoardColumn = { id: null, name: "No value", color: "stone", entries: [] };
  for (const entry of entries) {
    const value = entry.values[field.id];
    const id = typeof value === "string" ? value : null;
    const column = id ? columns.find((candidate) => candidate.id === id) : undefined;
    (column ?? none).entries.push(entry);
  }
  return [...columns, none];
}

export function defaultViewOptions(): ViewOptions {
  return { filter: null, sort: [], kind: "table", group_field_id: null };
}

export function emptyFilter(): Filter {
  return { match: "and", conditions: [] };
}

/** A slug for a new choice, kept unique inside the field. */
export function choiceSlug(name: string, taken: string[]): string {
  let id = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  if (!id) id = "choice";
  let candidate = id;
  let n = 2;
  while (taken.includes(candidate)) {
    candidate = `${id}-${n}`;
    n += 1;
  }
  return candidate;
}

/**
 * The default column mapping for an import: match a column to a field of the
 * same name, make one column the title, and create fields for the rest. The
 * person can change every row before importing.
 */
export function defaultCsvMapping(
  preview: CsvPreview,
  fields: CollectionField[],
): CsvColumnMapping[] {
  const titleColumn = preview.headers.findIndex((header) =>
    ["title", "name"].includes(header.trim().toLowerCase()),
  );
  return preview.headers.map((header, column) => {
    const match = fields.find((field) => field.name.toLowerCase() === header.trim().toLowerCase());
    if (match) {
      return { column, target: "existing", field_id: match.id };
    }
    if (column === titleColumn) {
      return { column, target: "title" };
    }
    return { column, target: "new", name: header.trim() };
  });
}

export function mappingIsValid(mapping: CsvColumnMapping[]): boolean {
  if (!mapping.some((entry) => entry.target !== "skip")) return false;
  return mapping.every(
    (entry) =>
      entry.target !== "existing" ||
      (typeof entry.field_id === "string" && entry.field_id.length > 0),
  );
}

/** `value` for a freshly added condition, sensible for the operator. */
export function emptyConditionValue(op: string): unknown {
  if (["gt", "gte", "lt", "lte"].includes(op)) return 0;
  if (["is_empty", "checked", "unchecked"].includes(op)) return null;
  return "";
}

/** The default sort direction for a new key. */
export function defaultSortDirection(): SortKey["direction"] {
  return "asc";
}

/** Whether a page is an entry, so the Life tree can leave it out. */
export function isEntryPage(page: { collectionId: string | null } | undefined): boolean {
  return Boolean(page?.collectionId);
}
