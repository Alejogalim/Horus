import { expect, test } from "vitest";
import type { ProjectFile } from "../../lib/projectInfo";
import { buildTree, cellAt, hueOf, nodeAt, squarify } from "./Treemap";

const file = (path: string, size: number): ProjectFile => ({ path, size, modifiedAt: 0 });

test("the layout fills the box it is given, corner to corner", () => {
  const files = [file("a.ts", 40), file("b.rs", 30), file("dir/c.md", 20), file("dir/d.png", 10)];
  const layout = squarify(buildTree(files).children, { x: 0, y: 0, w: 200, h: 100 });
  expect(layout.length).toBeGreaterThan(0);

  // The canvas is exactly this big, so the bottom-right corner is still the
  // last cell of the layout: drawing and hit-testing use the same size.
  const corner = cellAt(layout, 199.5, 99.5);
  expect(corner).not.toBeNull();
  const boxes = layout.map((cell) => cell.box);
  expect(Math.max(...boxes.map((box) => box.x + box.w))).toBeCloseTo(200, 5);
  expect(Math.max(...boxes.map((box) => box.y + box.h))).toBeCloseTo(100, 5);
});

test("a point outside the layout hits nothing", () => {
  const layout = squarify(buildTree([file("a.ts", 1)]).children, { x: 0, y: 0, w: 50, h: 50 });
  expect(cellAt(layout, 51, 10)).toBeNull();
  expect(cellAt(layout, 10, 51)).toBeNull();
});

test("the tree sums folder sizes and finds a folder by path", () => {
  const tree = buildTree([file("src/a.ts", 10), file("src/nested/b.ts", 5), file("top.md", 1)]);
  expect(tree.size).toBe(16);
  const src = nodeAt(tree, "src");
  expect(src?.isDir).toBe(true);
  expect(src?.size).toBe(15);
  expect(nodeAt(tree, "src/nested")?.size).toBe(5);
  expect(nodeAt(tree, "nope")).toBeNull();
  expect(nodeAt(tree, "")).toBe(tree);
});

test("a file's hue follows its language, and unknown types share the last slot", () => {
  expect(hueOf("src/a.ts")).toBe(hueOf("src/b.tsx"));
  expect(hueOf("main.rs")).not.toBe(hueOf("main.ts"));
  expect(hueOf("notes.unknownext")).toBe(9);
  expect(hueOf(".env")).toBe(9);
});
