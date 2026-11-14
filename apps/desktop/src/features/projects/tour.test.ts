import { expect, test } from "vitest";
import * as Y from "yjs";
import type { Page } from "../../lib/ipc";
import { findTourNote, isTourTitle, normalizeRelPath, parseTour, parseTourState } from "./tour";

/** A page shaped like Tiptap writes it: a bullet list of paragraphs. */
function tourState(items: string[]): Uint8Array {
  const doc = new Y.Doc();
  const fragment = doc.getXmlFragment("default");
  const list = new Y.XmlElement("bulletList");
  fragment.insert(0, [list]);
  items.forEach((text, index) => {
    const item = new Y.XmlElement("listItem");
    const paragraph = new Y.XmlElement("paragraph");
    const body = new Y.XmlText();
    body.insert(0, text);
    paragraph.insert(0, [body]);
    item.insert(0, [paragraph]);
    list.insert(index, [item]);
  });
  const state = Y.encodeStateAsUpdate(doc);
  doc.destroy();
  return state;
}

test("a tour is a note whose title starts with Tour", () => {
  expect(isTourTitle("Tour of the map")).toBe(true);
  expect(isTourTitle("  tour")).toBe(true);
  expect(isTourTitle("Touring")).toBe(true);
  expect(isTourTitle("A tour")).toBe(false);
  expect(isTourTitle("")).toBe(false);

  const pages: Page[] = [
    { id: "old", title: "Tour", projectId: "p", updatedAt: 10 },
    { id: "new", title: "Tour the app", projectId: "p", updatedAt: 20 },
    { id: "other", title: "Notes", projectId: "p", updatedAt: 30 },
    { id: "elsewhere", title: "Tour", projectId: "q", updatedAt: 40 },
  ].map((page) => ({
    createdAt: 0,
    pinned: false,
    deletedAt: null,
    parentId: null,
    private: false,
    icon: null,
    position: page.id,
    collectionId: null,
    ...page,
  }));
  expect(findTourNote(pages, "p")?.id).toBe("new");
  expect(findTourNote(pages, "q")?.id).toBe("elsewhere");
  expect(findTourNote(pages, "none")).toBe(null);
});

test("each line is path: sentence, and malformed lines are skipped", () => {
  const text = [
    "src/app.tsx: The entry point, where the shell mounts.",
    "- src/lib/ipc.ts: Every backend call goes through here.",
    "2. Cargo.toml: workspace: the members",
    "",
    "no colon here",
    ": no path",
    "src/empty.ts:   ",
    "src/win.rs: C:\\temp is not a project path",
  ].join("\n");
  expect(parseTour(text)).toEqual([
    { path: "src/app.tsx", text: "The entry point, where the shell mounts." },
    { path: "src/lib/ipc.ts", text: "Every backend call goes through here." },
    { path: "Cargo.toml", text: "workspace: the members" },
    { path: "src/win.rs", text: "C:\\temp is not a project path" },
  ]);
});

test("paths lose a leading slash or ./ and gain forward slashes", () => {
  expect(normalizeRelPath("/src/a.ts")).toBe("src/a.ts");
  expect(normalizeRelPath("./src/a.ts")).toBe("src/a.ts");
  expect(normalizeRelPath("src\\a.ts")).toBe("src/a.ts");
  expect(normalizeRelPath("  src/a.ts  ")).toBe("src/a.ts");
});

test("the note's Yjs state gives one stop per list item", () => {
  const state = tourState([
    "src/main.tsx: Where React starts.",
    "src/features/projects/Graph.tsx: The canvas.",
  ]);
  expect(parseTourState(state)).toEqual([
    { path: "src/main.tsx", text: "Where React starts." },
    { path: "src/features/projects/Graph.tsx", text: "The canvas." },
  ]);
  expect(parseTourState(tourState([]))).toEqual([]);
});

test("a path in code or bold is read without its formatting tags", () => {
  const doc = new Y.Doc();
  const fragment = doc.getXmlFragment("default");
  const list = new Y.XmlElement("bulletList");
  fragment.insert(0, [list]);

  const item = new Y.XmlElement("listItem");
  const paragraph = new Y.XmlElement("paragraph");
  const body = new Y.XmlText();
  body.insert(0, "src/main.rs: Rust starts here");
  // The path in code, the sentence in bold: the formatting must not leak into
  // the parsed stop.
  body.format(0, "src/main.rs".length, { code: true });
  body.format("src/main.rs: ".length, "Rust starts here".length, { bold: true });
  paragraph.insert(0, [body]);
  item.insert(0, [paragraph]);
  list.insert(0, [item]);

  const state = Y.encodeStateAsUpdate(doc);
  doc.destroy();
  expect(parseTourState(state)).toEqual([{ path: "src/main.rs", text: "Rust starts here" }]);
});
