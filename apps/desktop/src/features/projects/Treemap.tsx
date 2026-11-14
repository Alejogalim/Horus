/**
 * The size map (roadmap 1.17): a squarified treemap of one project's files,
 * nested by folder, with the area of each rectangle set by the file size.
 * Only the children of the folder being looked at are drawn; clicking a
 * folder zooms into it and the breadcrumb walks back up.
 */
import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import type { ProjectFile } from "../../lib/projectInfo";
import { formatBytes } from "./dashboard";
import { extensionOf } from "./files";

export interface MapNode {
  name: string;
  /** Relative to the project folder; "" for the root. */
  path: string;
  isDir: boolean;
  /** Bytes: a file's size, or the sum of everything below a folder. */
  size: number;
  children: MapNode[];
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Cell {
  node: MapNode;
  box: Box;
}

/** Ten hues, read from CSS so both themes stay readable. */
const PALETTE = 10;

const HUE_BY_EXTENSION: Record<string, number> = {
  ts: 0, tsx: 0, mts: 0, cts: 0,
  js: 1, jsx: 1, mjs: 1, cjs: 1,
  rs: 2,
  py: 3,
  json: 4, toml: 4, yaml: 4, yml: 4, lock: 4,
  css: 5, scss: 5, sass: 5,
  html: 6, htm: 6, xml: 6, vue: 6, svelte: 6,
  md: 7, mdx: 7, txt: 7,
  png: 8, jpg: 8, jpeg: 8, gif: 8, webp: 8, svg: 8, ico: 8,
};

/** The palette slot of a file; 9 is "everything else". */
export function hueOf(path: string): number {
  return HUE_BY_EXTENSION[extensionOf(path)] ?? 9;
}

/** Fold every file path into a folder tree, with sizes summed upwards. */
export function buildTree(files: ProjectFile[]): MapNode {
  const root: MapNode = { name: "", path: "", isDir: true, size: 0, children: [] };
  const dirs = new Map<string, MapNode>([["", root]]);
  for (const file of files) {
    const parts = file.path.split("/").filter(Boolean);
    const name = parts.pop();
    if (!name) continue;
    let parent = root;
    let path = "";
    for (const part of parts) {
      path = path ? `${path}/${part}` : part;
      let dir = dirs.get(path);
      if (!dir) {
        dir = { name: part, path, isDir: true, size: 0, children: [] };
        dirs.set(path, dir);
        parent.children.push(dir);
      }
      parent = dir;
    }
    parent.children.push({ name, path: file.path, isDir: false, size: file.size, children: [] });
  }
  const sum = (node: MapNode): number => {
    node.size = node.isDir ? node.children.reduce((total, child) => total + sum(child), 0) : node.size;
    return node.size;
  };
  sum(root);
  const order = (node: MapNode) => {
    node.children.sort((a, b) => b.size - a.size || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    for (const child of node.children) if (child.isDir) order(child);
  };
  order(root);
  return root;
}

/** The folder at `path`, or null when the tree no longer has it. */
export function nodeAt(root: MapNode, path: string): MapNode | null {
  if (path === "") return root;
  let node: MapNode | null = root;
  for (const part of path.split("/")) {
    node = node?.children.find((child) => child.isDir && child.name === part) ?? null;
    if (!node) return null;
  }
  return node;
}

/** The usual worst-aspect-ratio measure of a row of areas along `side`. */
function worst(areas: number[], total: number, side: number): number {
  if (areas.length === 0 || total <= 0 || side <= 0) return Infinity;
  let max = -Infinity;
  let min = Infinity;
  for (const area of areas) {
    if (area > max) max = area;
    if (area < min) min = area;
  }
  const squared = side * side;
  return Math.max((squared * max) / (total * total), (total * total) / (squared * Math.max(min, 1e-9)));
}

/**
 * Squarified layout of `nodes` into `box`. Areas are proportional to size,
 * with empty files given a byte so they still get a sliver.
 */
export function squarify(nodes: MapNode[], box: Box): Cell[] {
  const cells: Cell[] = [];
  if (nodes.length === 0 || box.w <= 0 || box.h <= 0) return cells;
  const sizes = nodes.map((node) => Math.max(node.size, 1));
  const totalSize = sizes.reduce((sum, size) => sum + size, 0);
  const areaOf = (size: number) => (size / totalSize) * box.w * box.h;

  let { x, y, w, h } = box;
  let row: number[] = [];
  let rowAreas: number[] = [];
  let rowArea = 0;

  const place = () => {
    if (row.length === 0 || rowArea <= 0 || w <= 0 || h <= 0) {
      row = [];
      rowAreas = [];
      rowArea = 0;
      return;
    }
    if (w >= h) {
      const strip = rowArea / h;
      let top = y;
      row.forEach((index, position) => {
        const height = (rowAreas[position]! / rowArea) * h;
        cells.push({ node: nodes[index]!, box: { x, y: top, w: strip, h: height } });
        top += height;
      });
      x += strip;
      w -= strip;
    } else {
      const strip = rowArea / w;
      let left = x;
      row.forEach((index, position) => {
        const width = (rowAreas[position]! / rowArea) * w;
        cells.push({ node: nodes[index]!, box: { x: left, y, w: width, h: strip } });
        left += width;
      });
      y += strip;
      h -= strip;
    }
    row = [];
    rowAreas = [];
    rowArea = 0;
  };

  nodes.forEach((_, index) => {
    const area = areaOf(sizes[index]!);
    const side = Math.min(w, h);
    if (row.length === 0) {
      row = [index];
      rowAreas = [area];
      rowArea = area;
      return;
    }
    const withRow = [...rowAreas, area];
    if (worst(withRow, rowArea + area, side) <= worst(rowAreas, rowArea, side)) {
      row.push(index);
      rowAreas.push(area);
      rowArea += area;
    } else {
      place();
      row = [index];
      rowAreas = [area];
      rowArea = area;
    }
  });
  place();
  return cells;
}

/** The cell under a point in the canvas's own coordinates. */
export const cellAt = (cells: Cell[], x: number, y: number): MapNode | null => {
  for (const cell of cells) {
    const { box } = cell;
    if (x >= box.x && x <= box.x + box.w && y >= box.y && y <= box.y + box.h) return cell.node;
  }
  return null;
};

interface Props {
  /** Every file of the project; null while it is being read. */
  files: ProjectFile[] | null;
  name: string;
  /** The folder is missing on this device. */
  missing?: boolean;
  /** A file was clicked: open it in the project page preview. */
  onOpenFile: (relPath: string) => void;
}

export function Treemap({ files, name, missing, onOpenFile }: Props) {
  /** The box the canvas fills: what the layout and the hit-testing both use. */
  const [wrap, setWrap] = useState<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const cells = useRef<Cell[]>([]);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [rootPath, setRootPath] = useState("");
  const [hover, setHover] = useState<MapNode | null>(null);
  /** Bumped when the theme changes, so the canvas is repainted. */
  const [theme, setTheme] = useState(0);

  const tree = useMemo(() => buildTree(files ?? []), [files]);

  const folder = useMemo(() => nodeAt(tree, rootPath) ?? tree, [tree, rootPath]);
  const layout = useMemo(() => {
    if (size.w <= 0 || size.h <= 0) return [];
    return squarify(folder.children, { x: 0, y: 0, w: size.w, h: size.h });
  }, [folder, size]);

  // The layout is drawn in the canvas's own size, so the drawing, the hover
  // and the click all agree on where a cell is.
  useEffect(() => {
    if (!wrap) return;
    const measure = () => setSize({ w: wrap.clientWidth, h: wrap.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(wrap);
    return () => observer.disconnect();
  }, [wrap]);

  useEffect(() => {
    const observer = new MutationObserver(() => setTheme((current) => current + 1));
    observer.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    cells.current = layout;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.max(1, Math.round(size.w * ratio));
    canvas.height = Math.max(1, Math.round(size.h * ratio));
    const style = getComputedStyle(canvas);
    const read = (property: string, fallback: string) => style.getPropertyValue(property).trim() || fallback;
    const hues = Array.from({ length: PALETTE }, (_, index) => read(`--map-${index}`, "#8f7d82"));
    const folderFill = read("--map-folder", "#5b4a50");
    const edge = read("--map-edge", "#0c0809");

    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, size.w, size.h);
    for (const { node, box } of layout) {
      ctx.fillStyle = node.isDir ? folderFill : (hues[hueOf(node.path)] ?? hues[9]!);
      ctx.fillRect(box.x, box.y, box.w, box.h);
      ctx.strokeStyle = edge;
      ctx.lineWidth = 1;
      if (box.w > 2 && box.h > 2) ctx.strokeRect(box.x + 0.5, box.y + 0.5, box.w - 1, box.h - 1);
    }
    const lit = hover ? layout.find((cell) => cell.node.path === hover.path) : undefined;
    if (lit) {
      ctx.strokeStyle = read("--red", "#ff2f48");
      ctx.lineWidth = 2;
      ctx.strokeRect(lit.box.x + 1, lit.box.y + 1, Math.max(0, lit.box.w - 2), Math.max(0, lit.box.h - 2));
    }
  }, [layout, size, hover, theme]);

  const onMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const node = cellAt(cells.current, event.clientX - rect.left, event.clientY - rect.top);
    if (node?.path !== hover?.path) setHover(node);
  };

  const onDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const node = cellAt(cells.current, event.clientX - rect.left, event.clientY - rect.top);
    if (!node) return;
    if (node.isDir) {
      setRootPath(node.path);
      setHover(null);
    } else {
      onOpenFile(node.path);
    }
  };

  const crumbs = folder.path ? folder.path.split("/") : [];
  const total = folder.size;

  return (
    <div className="treemap">
      <div className="treemap-head">
        <nav className="treemap-crumbs" aria-label="Size map folder">
          <button className="treemap-crumb" onClick={() => setRootPath("")} aria-current={folder.path === "" ? "true" : undefined}>
            {name}
          </button>
          {crumbs.map((part, index) => {
            const path = crumbs.slice(0, index + 1).join("/");
            return (
              <span key={path} className="treemap-crumb-group">
                <span className="treemap-sep" aria-hidden="true">
                  /
                </span>
                <button
                  className="treemap-crumb"
                  onClick={() => setRootPath(path)}
                  aria-current={path === folder.path ? "true" : undefined}
                >
                  {part}
                </button>
              </span>
            );
          })}
        </nav>
        <p className="treemap-size" aria-live="polite">
          {hover ? (
            <>
              <span className="treemap-hover-path">{hover.path || hover.name}</span>
              <span className="treemap-hover-size">{formatBytes(hover.size)}</span>
            </>
          ) : (
            formatBytes(total)
          )}
        </p>
      </div>

      {missing ? (
        <p className="treemap-empty">The folder is missing, so its files can't be read.</p>
      ) : files === null ? (
        <p className="treemap-empty">Reading the folder…</p>
      ) : folder.children.length === 0 ? (
        <p className="treemap-empty">{folder.path ? "This folder is empty." : "No files yet."}</p>
      ) : (
        <div className="treemap-canvas-wrap" ref={setWrap}>
          <canvas
            ref={canvasRef}
            className="treemap-canvas map-canvas"
            role="img"
            aria-label={`Size map of ${name}: rectangles sized by file size, coloured by language`}
            onPointerMove={onMove}
            onPointerDown={onDown}
            onPointerLeave={() => setHover(null)}
          />
        </div>
      )}
    </div>
  );
}
