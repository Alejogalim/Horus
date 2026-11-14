/**
 * A small force layout: nodes push each other apart, links pull their ends
 * to a resting length, and everything drifts gently towards the centre.
 * Pure arithmetic, no DOM, so it can be tested on its own.
 */
export interface SimNode {
  id: string;
  x: number;
  y: number;
  vx: number;
  vy: number;
  /** Heavier nodes are pushed around less (projects anchor their files). */
  mass: number;
  /** Held in place, e.g. while being dragged. */
  fixed: boolean;
}

export interface SimLink {
  a: SimNode;
  b: SimNode;
  length: number;
  /** Folder-tree edges are drawn solid; links and tags differently. */
  kind?: "tree" | "link" | "tag" | "tour";
}

const REPULSION = 5200;
const SPRING = 0.07;
const GRAVITY = 0.01;
const DAMPING = 0.8;
const MAX_SPEED = 40;

/**
 * Advances the layout one tick. `alpha` (1 → 0) scales the forces so the
 * layout cools down. Returns the total movement, which the caller uses to
 * decide when to stop animating.
 */
export function step(nodes: SimNode[], links: SimLink[], alpha: number): number {
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i]!;
    for (let j = i + 1; j < nodes.length; j++) {
      const b = nodes[j]!;
      let dx = b.x - a.x;
      let dy = b.y - a.y;
      let distanceSq = dx * dx + dy * dy;
      if (distanceSq < 1) {
        // Two nodes on the same spot: nudge them apart in a fixed direction
        // that depends on their order, so the result is repeatable.
        dx = ((i * 7 + j * 13) % 11) - 5 || 1;
        dy = ((i * 5 + j * 3) % 7) - 3 || 1;
        distanceSq = dx * dx + dy * dy;
      }
      const force = (REPULSION * alpha) / distanceSq;
      const distance = Math.sqrt(distanceSq);
      const fx = (dx / distance) * force;
      const fy = (dy / distance) * force;
      a.vx -= fx / a.mass;
      a.vy -= fy / a.mass;
      b.vx += fx / b.mass;
      b.vy += fy / b.mass;
    }
  }

  for (const { a, b, length } of links) {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const distance = Math.sqrt(dx * dx + dy * dy) || 1;
    const pull = (distance - length) * SPRING * alpha;
    const fx = (dx / distance) * pull;
    const fy = (dy / distance) * pull;
    a.vx += fx / a.mass;
    a.vy += fy / a.mass;
    b.vx -= fx / b.mass;
    b.vy -= fy / b.mass;
  }

  let movement = 0;
  for (const node of nodes) {
    if (node.fixed) {
      node.vx = 0;
      node.vy = 0;
      continue;
    }
    node.vx = (node.vx - node.x * GRAVITY * alpha) * DAMPING;
    node.vy = (node.vy - node.y * GRAVITY * alpha) * DAMPING;
    const speed = Math.hypot(node.vx, node.vy);
    if (speed > MAX_SPEED) {
      node.vx = (node.vx / speed) * MAX_SPEED;
      node.vy = (node.vy / speed) * MAX_SPEED;
    }
    node.x += node.vx;
    node.y += node.vy;
    movement += Math.abs(node.vx) + Math.abs(node.vy);
  }
  return movement;
}
