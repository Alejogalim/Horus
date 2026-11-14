import { describe, expect, it } from "vitest";
import type { CollectionEntry, CollectionField, CsvPreview } from "../../lib/ipc";
import {
  choiceSlug,
  defaultCsvMapping,
  displayValue,
  groupEntriesByChoice,
  isEntryPage,
  mappingIsValid,
  opNeedsValue,
  opsFor,
} from "./model";

function field(overrides: Partial<CollectionField> = {}): CollectionField {
  return {
    id: "f1",
    collectionId: "c1",
    name: "Status",
    type: "select",
    position: 0,
    options: {
      choices: [
        { id: "todo", name: "Todo", color: "stone" },
        { id: "done", name: "Done", color: "green" },
      ],
      include_time: false,
    },
    linkCollectionId: null,
    ...overrides,
  };
}

function entry(id: string, title: string, values: Record<string, unknown> = {}): CollectionEntry {
  return {
    id,
    collectionId: "c1",
    title,
    createdAt: 0,
    updatedAt: 0,
    values,
    linkedFrom: [],
  };
}

describe("collection model", () => {
  it("offers the operators each field type understands", () => {
    expect(opsFor("number")).toContain("gte");
    expect(opsFor("checkbox")).toEqual(["checked", "unchecked"]);
    expect(opsFor("multi_select")).toContain("has");
    expect(opNeedsValue("checked")).toBe(false);
    expect(opNeedsValue("contains")).toBe(true);
  });

  it("reads every value type in a cell", () => {
    expect(displayValue(field(), "done")).toBe("Done");
    expect(displayValue(field(), null)).toBe("");
    expect(
      displayValue(field({ type: "multi_select" }), ["todo", "done"]),
    ).toBe("Todo, Done");
    expect(displayValue(field({ type: "checkbox" }), true)).toBe("Yes");
    expect(
      displayValue(field({ type: "link" }), { id: "e1", title: "Dune" }),
    ).toBe("Dune");
  });

  it("groups a board by choice, with a column for no value", () => {
    const columns = groupEntriesByChoice(field(), [
      entry("a", "A", { f1: "todo" }),
      entry("b", "B", { f1: "done" }),
      entry("c", "C"),
      entry("d", "D", { f1: "todo" }),
    ]);
    expect(columns.map((column) => column.id)).toEqual(["todo", "done", null]);
    expect(columns[0]?.entries.map((item) => item.title)).toEqual(["A", "D"]);
    expect(columns[2]?.entries.map((item) => item.title)).toEqual(["C"]);
  });

  it("makes stable, unique choice ids", () => {
    expect(choiceSlug("To read", [])).toBe("to-read");
    expect(choiceSlug("To read", ["to-read"])).toBe("to-read-2");
    expect(choiceSlug("***", [])).toBe("choice");
  });

  it("maps CSV columns to matching fields, a title, and new fields", () => {
    const preview: CsvPreview = {
      token: "t",
      fileName: "books.csv",
      delimiter: ",",
      hasHeader: true,
      headers: ["Title", "Author", "Status"],
      rows: [],
      totalRows: 0,
      errors: [],
      suggestedName: "books",
    };
    const mapping = defaultCsvMapping(preview, [field()]);
    expect(mapping[0]).toMatchObject({ column: 0, target: "title" });
    expect(mapping[1]).toMatchObject({ column: 1, target: "new", name: "Author" });
    expect(mapping[2]).toMatchObject({ column: 2, target: "existing", field_id: "f1" });
    expect(mappingIsValid(mapping)).toBe(true);
    expect(
      mappingIsValid(mapping.map((item) => ({ ...item, target: "skip" as const }))),
    ).toBe(false);
  });

  it("knows which pages belong to a collection", () => {
    expect(isEntryPage({ collectionId: "c1" })).toBe(true);
    expect(isEntryPage({ collectionId: null })).toBe(false);
    expect(isEntryPage(undefined)).toBe(false);
  });
});
