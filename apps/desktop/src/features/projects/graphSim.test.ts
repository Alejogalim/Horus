import { expect, test } from "vitest";
import { step, type SimLink, type SimNode } from "./graphSim";

function node(id: string, x: number, y: number): SimNode {
  return { id, x, y, vx: 0, vy: 0, mass: 1, fixed: false };
}

function settle(nodes: SimNode[], links: SimLink[]) {
  let alpha = 1;
  for (let tick = 0; tick < 600; tick++) {
    step(nodes, links, alpha);
    alpha = Math.max(alpha * 0.99, 0.05);
  }
}

test("linked nodes settle a sensible distance apart", () => {
  const a = node("a", -300, 0);
  const b = node("b", 300, 0);
  settle([a, b], [{ a, b, length: 80 }]);
  const distance = Math.hypot(a.x - b.x, a.y - b.y);
  // Repulsion keeps them a little further apart than the resting length.
  expect(distance).toBeGreaterThan(70);
  expect(distance).toBeLessThan(200);
});

test("nodes that start on the same spot separate without breaking the numbers", () => {
  const nodes = Array.from({ length: 12 }, (_, index) => node(String(index), 0, 0));
  settle(nodes, []);
  for (const item of nodes) {
    expect(Number.isFinite(item.x) && Number.isFinite(item.y)).toBe(true);
  }
  const closest = Math.min(
    ...nodes.flatMap((a, i) => nodes.slice(i + 1).map((b) => Math.hypot(a.x - b.x, a.y - b.y))),
  );
  expect(closest).toBeGreaterThan(10);
});

test("a fixed node does not move and the layout comes to rest", () => {
  const held = { ...node("held", 50, 50), fixed: true };
  const free = node("free", 60, 50);
  const nodes = [held, free];
  const links = [{ a: held, b: free, length: 60 }];
  settle(nodes, links);
  expect([held.x, held.y]).toEqual([50, 50]);
  expect(step(nodes, links, 0.05)).toBeLessThan(0.5);
});
