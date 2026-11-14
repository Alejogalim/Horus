import { expect, test } from "vitest";
import type { Page } from "./ipc";
import { treeRows, withDescendants } from "./pageTree";

function page(id: string, parentId: string | null = null): Page {
  return { id, title: id, createdAt: 0, updatedAt: 0, pinned: false, projectId: null, deletedAt: null, parentId, private: false, collectionId: null };
}

const pages = [page("a"), page("a1", "a"), page("a1x", "a1"), page("b"), page("a2", "a"), page("lost", "gone")];

test("subpages follow their parent, indented", () => {
  const rows = treeRows(pages, new Set());
  expect(rows.map((row) => `${"-".repeat(row.depth)}${row.page.id}`)).toEqual([
    "a",
    "-a1",
    "--a1x",
    "-a2",
    "b",
    "lost",
  ]);
  expect(rows[0]?.hasChildren).toBe(true);
  expect(rows[4]?.hasChildren).toBe(false);
});

test("a collapsed page hides everything inside it", () => {
  expect(treeRows(pages, new Set(["a"])).map((row) => row.page.id)).toEqual(["a", "b", "lost"]);
  expect(treeRows(pages, new Set(["a1"])).map((row) => row.page.id)).toEqual(["a", "a1", "a2", "b", "lost"]);
});

test("a parent loop does not hang", () => {
  const loop = [page("x", "y"), page("y", "x")];
  expect(treeRows(loop, new Set())).toEqual([]);
});

test("descendants are found at any depth", () => {
  expect([...withDescendants(pages, "a")].sort()).toEqual(["a", "a1", "a1x", "a2"]);
  expect([...withDescendants(pages, "b")]).toEqual(["b"]);
});
