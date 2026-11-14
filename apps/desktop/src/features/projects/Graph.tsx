import { useEffect, useMemo, useRef, useState } from "react";
import { GraphControls, type LegendItem } from "./GraphControls";
import {
  entryParts,
  folderSlot,
  languageLabel,
  languageOf,
  languageSlot,
  matchesLabel,
  PALETTE_SIZE,
  topFolder,
  withinHops,
  type ColourMode,
  type GraphEdge,
  type GraphNode,
  type NodeKind,
} from "./graphModel";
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

const RADIUS: Record<NodeKind, number> = { project: 9, dir: 5, note: 4.5, tour: 5, tag: 3.5, file: 3, more: 2 };
const MASS: Record<NodeKind, number> = { project: 6, dir: 2, note: 1, tour: 1.5, tag: 1, file: 1, more: 1 };
const LINK_LENGTH: Record<NodeKind, number> = { project: 150, dir: 120, note: 100, tour: 130, tag: 70, file: 84, more: 60 };
/** Resting lengths of the edges that are not part of the folder tree. */
const EDGE_LENGTH = { link: 190, tag: 74, tour: 120 };
const LABEL_ZOOM = 0.8;
const LABEL_SIZE = 12;
/** Below the first zoom only project, folder, note and tag nodes are drawn. */
const FILE_ZOOM_START = 0.45;
const FILE_ZOOM_FULL = 0.95;
/** How visible a node outside the focus depth stays. */
const FOCUS_FADE = 0.1;
const DRAG_THRESHOLD = 4;
/** At most this many labels are placed in one frame. */
const MAX_LABELS = 150;

interface Body extends SimNode {
  node: GraphNode;
}

const isTree = (edge: GraphEdge) => edge[2] === undefined || edge[2] === "tree";

/** How strongly files show at this zoom: 0 hidden, 1 fully drawn. */
const fileDetail = (zoom: number) =>
  Math.min(1, Math.max(0, (zoom - FILE_ZOOM_START) / (FILE_ZOOM_FULL - FILE_ZOOM_START)));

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
    /** Hops that stay fully visible around the selection, and the colour mode. */
    depth: 1,
    colourBy: "language" as ColourMode,
    wake: () => {},
    /** Repaint without touching the layout. */
    paint: () => {},
  });
  const pick = useRef(onPick);
  const [depth, setDepth] = useState(1);
  const [colourBy, setColourBy] = useState<ColourMode>("language");

  useEffect(() => {
    pick.current = onPick;
  });

  useEffect(() => {
    world.current.depth = depth;
    world.current.paint();
  }, [depth]);

  useEffect(() => {
    world.current.colourBy = colourBy;
    world.current.paint();
  }, [colourBy]);

  /** The colours the graph is currently using, in the order they appear. */
  const legend = useMemo<LegendItem[]>(() => {
    if (colourBy === "language") {
      const seen = new Set<string>();
      const items: LegendItem[] = [];
      for (const node of nodes) {
        if (node.kind !== "file") continue;
        const key = languageOf(node.label);
        if (seen.has(key)) continue;
        seen.add(key);
        items.push({ label: languageLabel(key), slot: languageSlot(key) });
      }
      return items.sort((a, b) => a.slot - b.slot);
    }
    const projectNames = new Map<string, string>();
    for (const node of nodes) {
      if (node.kind === "project" && node.id.startsWith("p:")) projectNames.set(node.id.slice(2), node.label);
    }
    const seen = new Map<string, LegendItem>();
    for (const node of nodes) {
      if (node.kind !== "file") continue;
      const parts = entryParts(node.id);
      if (!parts) continue;
      const folder = topFolder(parts.relPath);
      const label = folder || `${projectNames.get(parts.projectId) ?? "Project"} (root)`;
      const slot = folderSlot(folder || `\u0000${parts.projectId}`);
      const key = `${slot}:${label}`;
      if (!seen.has(key)) seen.set(key, { label, slot });
    }
    return [...seen.values()].sort((a, b) => a.label.localeCompare(b.label)).slice(0, 8);
  }, [nodes, colourBy]);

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
      const length =
        kind === "link" || kind === "tag" || kind === "tour"
          ? EDGE_LENGTH[kind]
          : LINK_LENGTH[b.node.kind];
      state.links.push({ a, b, length, kind: kind ?? "tree" });
      (state.neighbours.get(source) ?? state.neighbours.set(source, new Set()).get(source)!).add(target);
      (state.neighbours.get(target) ?? state.neighbours.set(target, new Set()).get(target)!).add(source);
    }
    state.alpha = Math.max(state.alpha, 0.9);
    state.wake();
  }, [nodes, edges]);

  useEffect(() => {
    // Selection and search only change what is drawn, so repaint without
    // stepping the layout: positions stay exactly where they are.
    world.current.selected = selected;
    world.current.paint();
  }, [selected]);

  useEffect(() => {
    world.current.query = query;
    world.current.paint();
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
    let colors = {
      text: "",
      muted: "",
      faint: "",
      line: "",
      red: "",
      base: "",
      palette: [] as string[],
    };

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
        // Language and folder colours live in the theme, like the rest.
        palette: Array.from({ length: PALETTE_SIZE }, (_, index) => read(`--g${index}`)),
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

    /**
     * The files left out of the drawing at this zoom. A file that is selected
     * or hovered is always drawn, so it never hides from the person.
     */
    const hiddenAt = (zoom: number): Set<string> => {
      const detail = fileDetail(zoom);
      const hidden = new Set<string>();
      if (detail > 0) return hidden;
      for (const body of state.bodies.values()) {
        if (body.node.kind !== "file") continue;
        if (body.id === state.selected || body.id === state.hover) continue;
        hidden.add(body.id);
      }
      return hidden;
    };

    /**
     * Label widths, measured once at a fixed font size and scaled by the zoom
     * (a text's width grows linearly with its font size), so the cache keeps
     * one entry per label however far the view is zoomed.
     */
    const widths = new Map<string, number>();
    const MEASURE_PX = 100;
    const measureWidth = (ctx: CanvasRenderingContext2D, label: string, px: number): number => {
      let base = widths.get(label);
      if (base === undefined) {
        const font = ctx.font;
        ctx.font = `${MEASURE_PX}px "Geist Mono Variable", ui-monospace, monospace`;
        base = ctx.measureText(label).width;
        ctx.font = font;
        widths.set(label, base);
      }
      return (base / MEASURE_PX) * px;
    };

    const nodeAt = (clientX: number, clientY: number): Body | null => {
      const point = toWorld(clientX, clientY);
      const detail = fileDetail(state.camera.k);
      let best: Body | null = null;
      let bestDistance = Infinity;
      for (const body of state.bodies.values()) {
        // A file that is not drawn cannot be clicked either.
        if (body.node.kind === "file" && detail <= 0) continue;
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
      // Hovering dims everything that is not connected. Selection fades
      // everything further than the focus depth; neither moves a node.
      const focusId = state.hover;
      const near = focusId ? neighbours.get(focusId) : undefined;
      const hops = withinHops(state.selected, neighbours, state.depth);
      const lit = (id: string, label: string) =>
        (!focusId || id === focusId || near?.has(id) === true) && matchesLabel(label, currentQuery);
      const marked = (id: string) => id === focusId || id === state.selected;
      const fromFocus = (id: string) => (!hops || hops.has(id) ? 1 : FOCUS_FADE);

      /** Which palette slot a file draws with, by language or top-level folder. */
      const slotOf = (node: GraphNode) => {
        if (state.colourBy === "language") return languageSlot(languageOf(node.label));
        const parts = entryParts(node.id);
        if (!parts) return PALETTE_SIZE - 1;
        return folderSlot(topFolder(parts.relPath) || `\u0000${parts.projectId}`);
      };
      /** Labels are placed most important first: selected, hovered, then kinds. */
      const priorityOf = (id: string, kind: NodeKind) => {
        if (id === state.selected) return 0;
        if (id === focusId || (focusId && near?.has(id))) return 1;
        if (kind === "project") return 2;
        if (kind === "dir") return 3;
        if (kind === "note" || kind === "tag") return 4;
        return kind === "file" ? 5 : 6;
      };

      ctx.clearRect(0, 0, width, height);
      ctx.save();
      ctx.translate(width / 2, height / 2);
      ctx.scale(camera.k, camera.k);
      ctx.translate(camera.x, camera.y);

      ctx.lineWidth = 1 / camera.k;
      // Files that the zoom has faded out are left out of the edges too, so
      // their lines do not linger behind the nodes that are still drawn.
      const hidden = hiddenAt(camera.k);
      // Link and tag edges get their own dash and tint, so a page's links
      // never read as folder structure.
      const styles = {
        tree: { dash: [] as number[], color: colors.line },
        link: { dash: [4 / camera.k, 4 / camera.k], color: colors.muted },
        tag: { dash: [1.5 / camera.k, 3.5 / camera.k], color: colors.red },
        tour: { dash: [2 / camera.k, 3 / camera.k], color: colors.muted },
      };
      for (const kind of ["tree", "link", "tag", "tour"] as const) {
        for (const pass of [false, true]) {
          // Edges with an end inside the focus depth stay readable; the rest
          // join the fade.
          for (const focused of [true, false]) {
            ctx.setLineDash(styles[kind].dash);
            ctx.beginPath();
            let any = false;
            for (const link of links) {
              if ((link.kind ?? "tree") !== kind) continue;
              if (hidden.has(link.a.id) || hidden.has(link.b.id)) continue;
              if ((marked(link.a.id) || marked(link.b.id)) !== pass) continue;
              if ((fromFocus(link.a.id) === 1 || fromFocus(link.b.id) === 1) !== focused) continue;
              ctx.moveTo(link.a.x, link.a.y);
              ctx.lineTo(link.b.x, link.b.y);
              any = true;
            }
            if (!any) continue;
            ctx.strokeStyle = pass ? colors.red : styles[kind].color;
            const base = pass ? 0.7 : kind === "tree" ? (focusId ? 0.5 : 1) : focusId ? 0.35 : 0.6;
            ctx.globalAlpha = base * (focused ? 1 : FOCUS_FADE);
            ctx.stroke();
          }
        }
      }
      ctx.setLineDash([]);

      const searching = currentQuery.trim() !== "";
      const detail = fileDetail(camera.k);
      const showLabels = camera.k >= LABEL_ZOOM;
      const labels: { body: Body; alpha: number; priority: number; color: string }[] = [];
      ctx.textBaseline = "middle";
      for (const body of bodies.values()) {
        const { node } = body;
        const radius = RADIUS[node.kind];
        const isFocus = marked(node.id);
        const matched = lit(node.id, node.label);
        // Files fade in with the zoom; a marked file is always fully drawn.
        const level = node.kind === "file" && !isFocus ? detail : 1;
        if (level <= 0) continue;
        const alpha = (matched ? 1 : 0.16) * fromFocus(node.id) * level * (node.faded ? 0.45 : 1);
        ctx.globalAlpha = alpha;

        ctx.beginPath();
        ctx.arc(body.x, body.y, radius, 0, Math.PI * 2);
        if (node.kind === "note" || node.kind === "tour") {
          // Notes and tours are rings: they are yours, not files on disk.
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
            node.kind === "project" || isFocus
              ? colors.red
              : node.kind === "dir"
                ? colors.muted
                : node.kind === "file"
                  ? (colors.palette[slotOf(node)] ?? colors.faint)
                  : colors.faint;
          ctx.fill();
        }
        if (node.open || node.id === state.selected) {
          ctx.beginPath();
          ctx.arc(body.x, body.y, radius + 3.5, 0, Math.PI * 2);
          ctx.lineWidth = 1 / camera.k;
          ctx.strokeStyle = node.id === state.selected ? colors.red : colors.faint;
          ctx.stroke();
        }
        if (node.agent) {
          // A subtle mark for what an agent touched in the last day.
          ctx.beginPath();
          ctx.arc(body.x, body.y, radius + 1.8, 0, Math.PI * 2);
          ctx.lineWidth = 1.2 / camera.k;
          ctx.strokeStyle = colors.red;
          ctx.globalAlpha = alpha * 0.55;
          ctx.stroke();
          ctx.globalAlpha = alpha;
        }

        const labelled =
          node.kind === "project" ||
          isFocus ||
          (focusId ? near?.has(node.id) : searching ? matched : showLabels && node.kind !== "more");
        if (labelled || node.kind === "more") {
          labels.push({
            body,
            alpha,
            priority: priorityOf(node.id, node.kind),
            color: node.kind === "project" || isFocus ? colors.text : colors.muted,
          });
        }
      }

      // Place labels from the most important down, skipping any that would
      // cover one already placed. The width is measured once per label and
      // font size, and at most MAX_LABELS are placed in a frame.
      const font = `${LABEL_SIZE / camera.k}px "Geist Mono Variable", ui-monospace, monospace`;
      ctx.font = font;
      const labelHeight = (LABEL_SIZE * 1.2) / camera.k;
      const placed: { x0: number; y0: number; x1: number; y1: number }[] = [];
      labels.sort((a, b) => a.priority - b.priority);
      let drawn = 0;
      for (const item of labels) {
        if (drawn >= MAX_LABELS) break;
        if (item.alpha < 0.25) continue;
        const { node } = item.body;
        const textWidth = measureWidth(ctx, node.label, LABEL_SIZE / camera.k);
        const x0 = item.body.x + RADIUS[node.kind] + 6 / camera.k;
        const y0 = item.body.y - labelHeight / 2;
        const x1 = x0 + textWidth;
        const y1 = y0 + labelHeight;
        if (placed.some((box) => x0 < box.x1 && x1 > box.x0 && y0 < box.y1 && y1 > box.y0)) continue;
        placed.push({ x0, y0, x1, y1 });
        ctx.globalAlpha = item.alpha;
        ctx.fillStyle = item.color;
        ctx.fillText(node.label, x0, item.body.y);
        drawn += 1;
      }
      ctx.restore();
      ctx.globalAlpha = 1;
    };

    const tick = () => {
      // Only what is drawn takes part in the layout: a file the zoom has
      // hidden neither moves nor pushes the nodes that stay on screen.
      const hidden = hiddenAt(state.camera.k);
      const bodies = hidden.size
        ? [...state.bodies.values()].filter((body) => !hidden.has(body.id))
        : [...state.bodies.values()];
      const links = hidden.size
        ? state.links.filter((link) => !hidden.has(link.a.id) && !hidden.has(link.b.id))
        : state.links;
      const movement = step(bodies, links, state.alpha);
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

    /** Visual-only changes (colour mode, focus depth) never disturb the layout. */
    state.paint = () => draw();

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

    // Escape, while the canvas has focus, drops the selection and with it the
    // focus fade. Positions stay where they are.
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || state.selected === null) return;
      event.preventDefault();
      pick.current(null);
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
    canvas.addEventListener("keydown", onKey);
    themeWatcher.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    sizeWatcher.observe(canvas);

    return () => {
      cancelAnimationFrame(frame);
      state.wake = () => {};
      state.paint = () => {};
      canvas.removeEventListener("pointerdown", onDown);
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerup", onUp);
      canvas.removeEventListener("pointercancel", onUp);
      canvas.removeEventListener("pointerleave", onLeave);
      canvas.removeEventListener("wheel", onWheel);
      canvas.removeEventListener("keydown", onKey);
      themeWatcher.disconnect();
      sizeWatcher.disconnect();
    };
  }, []);

  return (
    <>
      <canvas ref={canvasRef} className="graph" tabIndex={0} aria-label="Project graph" role="img" />
      <GraphControls
        depth={depth}
        onDepth={setDepth}
        colourBy={colourBy}
        onColourBy={setColourBy}
        legend={legend}
      />
    </>
  );
}
