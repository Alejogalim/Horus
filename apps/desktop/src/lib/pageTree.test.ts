import { expect, test } from "vitest";
import type { Page } from "./ipc";
import { dropPlan, moveChoices, siblingPages, treeRows, withDescendants } from "./pageTree";

function page(
  id: string,
  parentId: string | null = null,
  position = id,
): Page {
  return {
    id,
    title: id,
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    projectId: null,
    deletedAt: null,
    parentId,
    private: false,
    icon: null,
    position,
    collectionId: null,
  };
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

test("siblings follow position, not the order they arrived in", () => {
  const ordered = [page("b", null, "V02"), page("a", null, "V01"), page("c", null, "V03")];
  expect(siblingPages(ordered, null).map((item) => item.id)).toEqual(["a", "b", "c"]);
  expect(treeRows(ordered, new Set()).map((row) => row.page.id)).toEqual(["a", "b", "c"]);
});

test("a drop above, below or inside a page names the new place", () => {
  const tree = [page("a", null, "V01"), page("b", null, "V02"), page("c", null, "V03"), page("a1", "a", "V01")];
  expect(dropPlan(tree, "c", "a", "before")).toEqual({ parentId: null, beforeId: "a" });
  expect(dropPlan(tree, "a", "b", "after")).toEqual({ parentId: null, beforeId: "c" });
  expect(dropPlan(tree, "c", "a", "inside")).toEqual({ parentId: "a", beforeId: null });
  // The last place after the last sibling.
  expect(dropPlan(tree, "a", "c", "after")).toEqual({ parentId: null, beforeId: null });
  // Never into its own subtree, nor onto itself.
  expect(dropPlan(tree, "a", "a1", "inside")).toBeNull();
  expect(dropPlan(tree, "a", "a", "after")).toBeNull();
});

test("keyboard moves up, down, indent and outdent", () => {
  const tree = [
    page("a", null, "V01"),
    page("b", null, "V02"),
    page("b1", "b", "V01"),
    page("c", null, "V03"),
  ];
  expect(moveChoices(tree, "b")).toEqual({
    up: { parentId: null, beforeId: "a" },
    // Down swaps b with c, so b lands last.
    down: { parentId: null, beforeId: null },
    indent: { parentId: "a", beforeId: null },
    outdent: null,
  });
  expect(moveChoices(tree, "b1")).toEqual({
    up: null,
    down: null,
    indent: null,
    outdent: { parentId: null, beforeId: "c" },
  });
  expect(moveChoices(tree, "a").up).toBeNull();
  expect(moveChoices(tree, "c").down).toBeNull();
});
