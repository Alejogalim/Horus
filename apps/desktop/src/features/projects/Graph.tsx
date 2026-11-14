import { useEffect, useRef } from "react";
import { matchesLabel, type GraphEdge, type GraphNode, type NodeKind } from "./graphModel";
import { step, type SimLink, type SimNode } from "./graphSim";

/** Where a node to centre on came from; the nonce makes repeats re-centre. */
export interface FocusTarget {
  id: string;
  nonce: number;
}

interface Props {
  nodes: GraphNode[];
  edges: GraphEdge[];
  selected: string | null;
  /** Search text: nodes whose label does not contain it are dimmed. */
  query: string;
  focus: FocusTarget | null;
  /** A node was clicked (null: the background). */
  onPick: (id: string | null) => void;
}

const RADIUS: Record<NodeKind, number> = { project: 9, dir: 5, note: 4.5, tag: 3.5, file: 3, more: 2 };
const MASS: Record<NodeKind, number> = { project: 6, dir: 2, note: 1, tag: 1, file: 1, more: 1 };
const LINK_LENGTH: Record<NodeKind, number> = { project: 150, dir: 120, note: 100, tag: 70, file: 84, more: 60 };
/** Resting lengths of the edges that are not part of the folder tree. */
const EDGE_LENGTH = { link: 190, tag: 74 };
const LABEL_ZOOM = 0.85;
const DRAG_THRESHOLD = 4;

interface Body extends SimNode {
  node: GraphNode;
}

const isTree = (edge: GraphEdge) => edge[2] === undefined || edge[2] === "tree";

/**
 * The graph canvas: drag a node to move it, drag the background to pan,
 * scroll to zoom. The layout only animates while something is moving, so an
 * idle graph costs nothing.
 */
export function Graph({ nodes, edges, selected, query, focus, onPick }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  /** Everything the animation loop needs, kept out of React state. */
  const world = useRef({
    bodies: new Map<string, Body>(),
    links: [] as SimLink[],
    neighbours: new Map<string, Set<string>>(),
    camera: { x: 0, y: 0, k: 1 },
    alpha: 1,
    hover: null as string | null,
    selected: null as string | null,
    query: "",
    wake: () => {},
  });
  const pick = useRef(onPick);

  useEffect(() => {
    pick.current = onPick;
  });

  // Bring the simulation in line with the nodes and edges React hands down,
  // keeping the position of every node that was already there.
  useEffect(() => {
    const state = world.current;
    const next = new Map<string, Body>();
    // Only the folder tree places nodes; links and tags pull on nodes that
    // are already there and must not decide where a new one appears.
    const parentOf = new Map(edges.filter(isTree).map(([source, target]) => [target, source]));
    for (const node of nodes) {
      const existing = state.bodies.get(node.id);
      if (existing) {
        existing.node = node;
        next.set(node.id, existing);
        continue;
      }
      // New nodes appear around the node they hang from, on the side facing
      // away from that node's own parent, so a folder opens outwards.
      const find = (id: string | undefined) => (id ? (next.get(id) ?? state.bodies.get(id)) : undefined);
      const parent = find(parentOf.get(node.id));
      const grandparent = find(parentOf.get(parent?.id ?? ""));
      const outward = parent && grandparent ? Math.atan2(parent.y - grandparent.y, parent.x - grandparent.x) : 0;
      const fan = grandparent ? ((next.size % 7) - 3) * 0.35 : next.size * 2.4;
      const angle = outward + fan;
      const spread = parent ? LINK_LENGTH[node.kind] * 0.8 : 220;
      next.set(node.id, {
        id: node.id,
        node,
        x: (parent?.x ?? 0) + Math.cos(angle) * spread,
        y: (parent?.y ?? 0) + Math.sin(angle) * spread,
        vx: 0,
        vy: 0,
        mass: MASS[node.kind],
        fixed: false,
      });
    }
    state.bodies = next;
    state.links = [];
    state.neighbours = new Map();
    for (const [source, target, kind] of edges) {
      const a = next.get(source);
      const b = next.get(target);
      if (!a || !b) continue;
      const length = kind === "link" || kind === "tag" ? EDGE_LENGTH[kind] : LINK_LENGTH[b.node.kind];
      state.links.push({ a, b, length, kind: kind ?? "tree" });
      (state.neighbours.get(source) ?? state.neighbours.set(source, new Set()).get(source)!).add(target);
      (state.neighbours.get(target) ?? state.neighbours.set(target, new Set()).get(target)!).add(source);
    }
    state.alpha = Math.max(state.alpha, 0.9);
    state.wake();
  }, [nodes, edges]);

  useEffect(() => {
    world.current.selected = selected;
    world.current.wake();
  }, [selected]);

  useEffect(() => {
    world.current.query = query;
    world.current.wake();
  }, [query]);

  // Enter in the search field asks for the first match to be brought to the
  // middle of the view.
  useEffect(() => {
    if (!focus) return;
    const state = world.current;
    const body = state.bodies.get(focus.id);
    if (!body) return;
    state.camera.x = -body.x;
    state.camera.y = -body.y;
    state.camera.k = Math.max(state.camera.k, 1);
    state.wake();
  }, [focus]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const state = world.current;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let width = 0;
    let height = 0;
    let frame = 0;
    let running = false;
    let colors = { text: "", muted: "", faint: "", line: "", red: "", base: "" };

    const readColors = () => {
      const style = getComputedStyle(canvas);
      const read = (name: string) => style.getPropertyValue(name).trim();
      colors = {
        text: read("--text"),
        muted: read("--muted"),
        faint: read("--faint"),
        line: read("--line"),
        red: read("--red"),
        base: read("--base"),
      };
    };

    const resize = () => {
      const ratio = Math.min(window.devicePixelRatio || 1, 2);
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      state.wake();
    };

    const toWorld = (clientX: number, clientY: number) => {
      const box = canvas.getBoundingClientRect();
      const { camera } = state;
      return {
        x: (clientX - box.left - width / 2) / camera.k - camera.x,
        y: (clientY - box.top - height / 2) / camera.k - camera.y,
      };
    };

    const nodeAt = (clientX: number, clientY: number): Body | null => {
      const point = toWorld(clientX, clientY);
      let best: Body | null = null;
      let bestDistance = Infinity;
      for (const body of state.bodies.values()) {
        const distance = Math.hypot(body.x - point.x, body.y - point.y);
        const reach = RADIUS[body.node.kind] + 6 / state.camera.k;
        if (distance < reach && distance < bestDistance) {
          best = body;
          bestDistance = distance;
        }
      }
      return best;
    };

    const draw = () => {
      const { camera, bodies, links, neighbours, query: currentQuery } = state;
      // Hovering dims everything that is not connected; a selection only
      // marks its own node and links, so the rest stays readable.
      const focusId = state.hover;
      const near = focusId ? neighbours.get(focusId) : undefined;
      const lit = (id: string, label: string) =>
        (!focusId || id === focusId || near?.has(id) === true) && matchesLabel(label, currentQuery);
      const marked = (id: string) => id === focusId || id === state.selected;

      ctx.clearRect(0, 0, width, height);
      ctx.save();
      ctx.translate(width / 2, height / 2);
      ctx.scale(camera.k, camera.k);
      ctx.translate(camera.x, camera.y);

      ctx.lineWidth = 1 / camera.k;
      // Link and tag edges get their own dash and tint, so a page's links
      // never read as folder structure.
      const styles = {
        tree: { dash: [] as number[], color: colors.line },
        link: { dash: [4 / camera.k, 4 / camera.k], color: colors.muted },
        tag: { dash: [1.5 / camera.k, 3.5 / camera.k], color: colors.red },
      };
      for (const kind of ["tree", "link", "tag"] as const) {
        for (const pass of [false, true]) {
          ctx.setLineDash(styles[kind].dash);
          ctx.beginPath();
          let any = false;
          for (const link of links) {
            if ((link.kind ?? "tree") !== kind) continue;
            const strong = marked(link.a.id) || marked(link.b.id);
            if (strong !== pass) continue;
            ctx.moveTo(link.a.x, link.a.y);
            ctx.lineTo(link.b.x, link.b.y);
            any = true;
          }
          if (!any) continue;
          ctx.strokeStyle = pass ? colors.red : styles[kind].color;
          ctx.globalAlpha = pass ? 0.7 : kind === "tree" ? (focusId ? 0.5 : 1) : focusId ? 0.35 : 0.6;
          ctx.stroke();
        }
      }
      ctx.setLineDash([]);

      const searching = currentQuery.trim() !== "";
      const showLabels = camera.k >= LABEL_ZOOM;
      ctx.font = `${11 / camera.k}px "Geist Mono Variable", ui-monospace, monospace`;
      ctx.textBaseline = "middle";
      for (const body of bodies.values()) {
        const { node } = body;
        const radius = RADIUS[node.kind];
        const isFocus = marked(node.id);
        const matched = lit(node.id, node.label);
        const alpha = (matched ? 1 : 0.16) * (node.faded ? 0.45 : 1);
        ctx.globalAlpha = alpha;

        ctx.beginPath();
        ctx.arc(body.x, body.y, radius, 0, Math.PI * 2);
        if (node.kind === "note") {
          // Notes are rings: they are yours, not files on disk.
          ctx.fillStyle = colors.base;
          ctx.fill();
          ctx.lineWidth = 1.6;
          ctx.strokeStyle = isFocus ? colors.red : colors.text;
          ctx.stroke();
        } else if (node.kind === "tag") {
          // Tags are small and tinted: a mark that is not a file on disk.
          ctx.globalAlpha = alpha * 0.85;
          ctx.fillStyle = colors.red;
          ctx.fill();
          ctx.globalAlpha = alpha;
        } else {
          ctx.fillStyle =
            node.kind === "project" || isFocus ? colors.red : node.kind === "dir" ? colors.muted : colors.faint;
          ctx.fill();
        }
        if (node.open || node.id === state.selected) {
          ctx.beginPath();
          ctx.arc(body.x, body.y, radius + 3.5, 0, Math.PI * 2);
          ctx.lineWidth = 1 / camera.k;
          ctx.strokeStyle = node.id === state.selected ? colors.red : colors.faint;
          ctx.stroke();
        }

        const labelled =
          node.kind === "project" ||
          isFocus ||
          (focusId ? near?.has(node.id) : searching ? matched : showLabels && node.kind !== "more");
        if (labelled || node.kind === "more") {
          ctx.fillStyle = node.kind === "project" || isFocus ? colors.text : colors.muted;
          ctx.fillText(node.label, body.x + radius + 6 / camera.k, body.y);
        }
      }
      ctx.restore();
      ctx.globalAlpha = 1;
    };

    const tick = () => {
      const bodies = [...state.bodies.values()];
      const movement = step(bodies, state.links, state.alpha);
      state.alpha *= 0.985;
      draw();
      // Stop once the layout has cooled and nothing is being dragged.
      const held = bodies.some((body) => body.fixed);
      if (held || (state.alpha > 0.03 && movement > 0.05 * bodies.length)) {
        frame = requestAnimationFrame(tick);
      } else {
        running = false;
      }
    };

    state.wake = () => {
      if (reduce) {
        // No animation: jump straight to the settled layout.
        const bodies = [...state.bodies.values()];
        for (let i = 0; i < 300 && state.alpha > 0.03; i++) {
          step(bodies, state.links, state.alpha);
          state.alpha *= 0.985;
        }
        draw();
        return;
      }
      if (running) return;
      running = true;
      frame = requestAnimationFrame(tick);
    };

    let drag: { body: Body | null; startX: number; startY: number; lastX: number; lastY: number; moved: boolean } | null =
      null;

    const onDown = (event: PointerEvent) => {
      if (event.button !== 0) return;
      // Capture keeps a drag alive when the pointer leaves the canvas. It
      // throws for pointers the browser does not track; the drag still works.
      try {
        canvas.setPointerCapture(event.pointerId);
      } catch {
        // Not capturable: carry on without capture.
      }
      drag = {
        body: nodeAt(event.clientX, event.clientY),
        startX: event.clientX,
        startY: event.clientY,
        lastX: event.clientX,
        lastY: event.clientY,
        moved: false,
      };
    };

    const onMove = (event: PointerEvent) => {
      if (!drag) {
        const hover = nodeAt(event.clientX, event.clientY)?.id ?? null;
        if (hover !== state.hover) {
          state.hover = hover;
          canvas.dataset.hover = hover ? "node" : "";
          state.wake();
        }
        return;
      }
      if (!drag.moved && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < DRAG_THRESHOLD) return;
      drag.moved = true;
      if (drag.body) {
        const point = toWorld(event.clientX, event.clientY);
        drag.body.fixed = true;
        drag.body.x = point.x;
        drag.body.y = point.y;
        state.alpha = Math.max(state.alpha, 0.4);
      } else {
        state.camera.x += (event.clientX - drag.lastX) / state.camera.k;
        state.camera.y += (event.clientY - drag.lastY) / state.camera.k;
      }
      drag.lastX = event.clientX;
      drag.lastY = event.clientY;
      state.wake();
    };

    const onUp = () => {
      if (!drag) return;
      if (drag.body) drag.body.fixed = false;
      if (!drag.moved) pick.current(drag.body?.id ?? null);
      drag = null;
      state.wake();
    };

    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const { camera } = state;
      const before = toWorld(event.clientX, event.clientY);
      camera.k = Math.min(3, Math.max(0.25, camera.k * Math.exp(-event.deltaY * 0.0015)));
      // Keep the point under the cursor where it is.
      const after = toWorld(event.clientX, event.clientY);
      camera.x += after.x - before.x;
      camera.y += after.y - before.y;
      state.wake();
    };

    const onLeave = () => {
      if (state.hover) {
        state.hover = null;
        state.wake();
      }
    };

    // A theme flip only changes the palette: repaint once, leave the layout
    // alone (waking the simulation here would animate a still graph).
    const themeWatcher = new MutationObserver(() => {
      readColors();
      if (!running) draw();
    });
    const sizeWatcher = new ResizeObserver(resize);

    readColors();
    resize();
    canvas.addEventListener("pointerdown", onDown);
    canvas.addEventListener("pointermove", onMove);
    canvas.addEventListener("pointerup", onUp);
    canvas.addEventListener("pointercancel", onUp);
    canvas.addEventListener("pointerleave", onLeave);
    canvas.addEventListener("wheel", onWheel, { passive: false });
    themeWatcher.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    sizeWatcher.observe(canvas);

    return () => {
      cancelAnimationFrame(frame);
      state.wake = () => {};
      canvas.removeEventListener("pointerdown", onDown);
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerup", onUp);
      canvas.removeEventListener("pointercancel", onUp);
      canvas.removeEventListener("pointerleave", onLeave);
      canvas.removeEventListener("wheel", onWheel);
      themeWatcher.disconnect();
      sizeWatcher.disconnect();
    };
  }, []);

  return <canvas ref={canvasRef} className="graph" aria-label="Project graph" role="img" />;
}
