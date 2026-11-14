/**
 * Turns the workspace state (projects, folders on disk, pages, links and tags)
 * into the nodes and edges the graph draws. Pure data, no DOM, so the shape of
 * the graph can be tested on its own.
 */
import type {
  FileEntry,
  Page,
  PageGraph,
  PendingTour,
  Project,
  ProjectContent,
  ProjectNote,
  ProjectTour,
} from "../../lib/ipc";

export type NodeKind = "project" | "dir" | "file" | "note" | "tag" | "tour" | "more";

export interface GraphNode {
  id: string;
  label: string;
  kind: NodeKind;
  /** A folder or project whose contents are showing. */
  open?: boolean;
  /** Drawn faded: a project whose folder is missing. */
  faded?: boolean;
  /** Touched by an agent in the last 24 hours. */
  agent?: boolean;
}

/** A tree edge follows folders; links and tags join pages that are not nested. */
export type EdgeKind = "tree" | "link" | "tag" | "tour";

export type GraphEdge = [source: string, target: string, kind?: EdgeKind];

/** What a graph node stands for, worked out from its id. */
export type Target =
  | { kind: "project"; project: Project }
  | { kind: "entry"; project: Project; entry: FileEntry }
  | { kind: "note"; page: Page }
  | { kind: "projectNote"; project: Project; note: ProjectNote }
  | { kind: "tour"; project: Project; tour: ProjectTour }
  | { kind: "draftTour"; project: Project; draft: PendingTour }
  | { kind: "tag"; tag: string };

export interface Built {
  nodes: GraphNode[];
  edges: GraphEdge[];
  targets: Map<string, Target>;
}

export interface Show {
  files: boolean;
  notes: boolean;
  tags: boolean;
}

/** A folder shows at most this many children; the rest collapse into one node. */
export const MAX_CHILDREN = 60;

export const projectNode = (projectId: string) => `p:${projectId}`;
export const entryNode = (projectId: string, relPath: string) => `f:${projectId}:${relPath}`;
export const noteNode = (pageId: string) => `n:${pageId}`;
export const tagNode = (tag: string) => `t:${tag}`;
export const tourNode = (tourId: string) => `tr:${tourId}`;
export const draftTourNode = (draftId: string) => `pt:${draftId}`;

/** The graph node a project target string stands for. */
export function targetNode(projectId: string, target: string): string {
  if (target === "project") return projectNode(projectId);
  if (target.startsWith("folder:") || target.startsWith("file:")) {
    const rel = target.slice(target.indexOf(":") + 1);
    return entryNode(projectId, rel);
  }
  if (target.startsWith("note:")) return noteNode(target.slice(5));
  if (target.startsWith("tour:")) return tourNode(target.slice(5));
  return target;
}

/** The label and kind of a target the folder walk did not reach. */
function targetFallback(nodeId: string): { label: string; kind: NodeKind } {
  if (nodeId.startsWith("f:")) {
    const rel = nodeId.slice(nodeId.indexOf(":") + 1);
    const slash = rel.indexOf(":");
    const path = slash >= 0 ? rel.slice(slash + 1) : rel;
    const name = path.slice(path.lastIndexOf("/") + 1) || path;
    return { label: name || "File", kind: "file" };
  }
  if (nodeId.startsWith("n:")) return { label: "Note", kind: "note" };
  if (nodeId.startsWith("tr:")) return { label: "Tour", kind: "tour" };
  return { label: nodeId, kind: "file" };
}

export function buildGraph(
  projects: Project[],
  pages: Page[],
  open: Map<string, FileEntry[]>,
  graph: PageGraph,
  show: Show,
  content: Map<string, ProjectContent> = new Map(),
  agentTargets: ReadonlySet<string> = new Set(),
): Built {
  const nodes: GraphNode[] = [];
  const edges: GraphEdge[] = [];
  const targets = new Map<string, Target>();

  const byProject = new Map(projects.map((project) => [project.id, project]));

  const addChildren = (project: Project, parentId: string) => {
    const entries = open.get(parentId);
    if (!entries) return;
    for (const entry of entries.slice(0, MAX_CHILDREN)) {
      const id = entryNode(project.id, entry.relPath);
      nodes.push({ id, label: entry.name, kind: entry.isDir ? "dir" : "file", open: open.has(id) });
      edges.push([parentId, id]);
      targets.set(id, { kind: "entry", project, entry });
      if (entry.isDir) addChildren(project, id);
    }
    if (entries.length > MAX_CHILDREN) {
      const id = `m:${parentId}`;
      nodes.push({ id, label: `+${entries.length - MAX_CHILDREN} more`, kind: "more" });
      edges.push([parentId, id]);
    }
  };

  for (const project of projects) {
    const id = projectNode(project.id);
    const expanded = show.files && open.has(id);
    nodes.push({ id, label: project.name, kind: "project", open: expanded, faded: !project.available });
    targets.set(id, { kind: "project", project });
    if (show.files) addChildren(project, id);
  }

  const linked = new Set<string>();
  for (const { source, target } of graph.links) {
    linked.add(source);
    linked.add(target);
  }
  /** Pages that carry tags: they belong in the graph even with tags hidden. */
  const tagged = new Set<string>();
  for (const { pageId } of graph.tags) tagged.add(pageId);

  if (show.notes) {
    const shown = new Set<string>();
    for (const page of pages) {
      const hasProject = page.projectId !== null && byProject.has(page.projectId);
      if (!hasProject && !linked.has(page.id) && !tagged.has(page.id)) continue;
      const id = noteNode(page.id);
      shown.add(page.id);
      nodes.push({ id, label: page.title || "Untitled", kind: "note" });
      targets.set(id, { kind: "note", page });
      if (hasProject && page.projectId) edges.push([projectNode(page.projectId), id]);
    }

    for (const { source, target } of graph.links) {
      if (source === target || !shown.has(source) || !shown.has(target)) continue;
      edges.push([noteNode(source), noteNode(target), "link"]);
    }

    if (show.tags) {
      const tags = new Set<string>();
      for (const { pageId, tag } of graph.tags) {
        if (!shown.has(pageId)) continue;
        const id = tagNode(tag);
        if (!tags.has(tag)) {
          tags.add(tag);
          nodes.push({ id, label: `#${tag}`, kind: "tag" });
          targets.set(id, { kind: "tag", tag });
        }
        edges.push([noteNode(pageId), id, "tag"]);
      }
    }
  }

  // The plain project data: notes an agent wrote, tags, links and tours.
  const seen = new Set(nodes.map((node) => node.id));
  const addNode = (id: string, label: string, kind: NodeKind, target: Target | null) => {
    if (seen.has(id)) return;
    seen.add(id);
    nodes.push({ id, label, kind, agent: agentTargets.has(id) });
    if (target) targets.set(id, target);
  };
  const ensure = (id: string) => {
    if (seen.has(id)) return;
    const fallback = targetFallback(id);
    addNode(id, fallback.label, fallback.kind, null);
  };

  for (const project of projects) {
    const data = content.get(project.id);
    if (!data) continue;

    if (show.notes) {
      for (const note of data.notes) {
        const id = noteNode(note.id);
        addNode(id, note.title || "Untitled", "note", { kind: "projectNote", project, note });
        if (seen.has(projectNode(project.id))) edges.push([projectNode(project.id), id, "tree"]);
      }
    }

    if (show.notes) {
      for (const link of data.links) {
        const source = targetNode(project.id, link.source);
        const target = targetNode(project.id, link.target);
        ensure(source);
        ensure(target);
        if (source !== target && seen.has(source) && seen.has(target)) {
          edges.push([source, target, "link"]);
        }
      }
    }

    if (show.tags) {
      for (const tag of data.tags) {
        const target = targetNode(project.id, tag.target);
        ensure(target);
        const id = tagNode(tag.tag);
        addNode(id, `#${tag.tag}`, "tag", { kind: "tag", tag: tag.tag });
        if (seen.has(target)) edges.push([target, id, "tag"]);
      }
    }

    if (show.files) {
      for (const tour of data.tours) {
        const id = tourNode(tour.id);
        addNode(id, tour.title, "tour", { kind: "tour", project, tour });
        edges.push([projectNode(project.id), id, "tour"]);
        for (const step of tour.steps) {
          const file = entryNode(project.id, step.path);
          ensure(file);
          if (seen.has(file)) edges.push([id, file, "tour"]);
        }
      }
    }

    for (const draft of data.pendingTours) {
      const id = draftTourNode(draft.id);
      addNode(id, `Draft · ${draft.title}`, "tour", { kind: "draftTour", project, draft });
      edges.push([projectNode(project.id), id, "tour"]);
    }
  }

  for (const node of nodes) {
    if (agentTargets.has(node.id)) node.agent = true;
  }

  return { nodes, edges, targets };
}

/** The text a label is matched against: trimmed and lower-cased. */
export function queryText(query: string): string {
  return query.trim().toLowerCase();
}

/** Whether a node label contains the search text. An empty query matches all. */
export function matchesLabel(label: string, query: string): boolean {
  const needle = queryText(query);
  return needle === "" || label.toLowerCase().includes(needle);
}

/** The first node whose label matches, in the order they are drawn. */
export function firstMatch(nodes: GraphNode[], query: string): string | null {
  const needle = queryText(query);
  if (!needle) return null;
  return nodes.find((node) => node.label.toLowerCase().includes(needle))?.id ?? null;
}

export interface OpenFolder {
  /** The graph node the entries belong to. */
  nodeId: string;
  projectId: string;
  /** Relative to the project folder; "" is the folder itself. */
  relDir: string;
}

/** The folders whose contents are on screen, read back from their node ids. */
export function foldersIn(open: Map<string, FileEntry[]>): OpenFolder[] {
  const folders: OpenFolder[] = [];
  for (const nodeId of open.keys()) {
    if (nodeId.startsWith("p:")) {
      const projectId = nodeId.slice(2);
      if (projectId) folders.push({ nodeId, projectId, relDir: "" });
    } else if (nodeId.startsWith("f:")) {
      const rest = nodeId.slice(2);
      const split = rest.indexOf(":");
      if (split <= 0) continue;
      folders.push({ nodeId, projectId: rest.slice(0, split), relDir: rest.slice(split + 1) });
    }
  }
  return folders;
}

/** Same entries in the same order: a folder whose listing did not change. */
export function sameEntries(a: FileEntry[], b: FileEntry[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const left = a[i];
    const right = b[i];
    if (!left || !right) return false;
    if (left.name !== right.name || left.relPath !== right.relPath || left.isDir !== right.isDir) return false;
  }
  return true;
}

/** Same projects in the same order, so an unchanged list keeps its identity. */
export function sameProjects(a: Project[], b: Project[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const left = a[i];
    const right = b[i];
    if (!left || !right) return false;
    if (
      left.id !== right.id ||
      left.name !== right.name ||
      left.path !== right.path ||
      left.available !== right.available
    ) {
      return false;
    }
  }
  return true;
}

/** Same links and tags, so the graph is not rebuilt after every poll. */
export function samePageGraph(a: PageGraph, b: PageGraph): boolean {
  if (a.links.length !== b.links.length || a.tags.length !== b.tags.length) return false;
  // The backend gives no order for links, so compare them as sets.
  const links = new Set(a.links.map((link) => `${link.source}>${link.target}`));
  for (const link of b.links) if (!links.delete(`${link.source}>${link.target}`)) return false;
  const tags = new Set(a.tags.map((entry) => `${entry.pageId}#${entry.tag}`));
  for (const entry of b.tags) if (!tags.delete(`${entry.pageId}#${entry.tag}`)) return false;
  return true;
}

/** The live pages carrying one tag, in the order the page list gives them. */
export function pagesOfTag(pages: Page[], graph: PageGraph, tag: string): Page[] {
  const tagged = new Set(graph.tags.filter((entry) => entry.tag === tag).map((entry) => entry.pageId));
  return pages.filter((page) => tagged.has(page.id));
}

/** A cheap signature of everything a page change would alter on the graph. */
export function pageSignature(pages: Page[]): string {
  return pages.map((page) => `${page.id}:${page.title}:${page.projectId ?? ""}`).join("|");
}

/** How the graph colours file nodes. */
export type ColourMode = "language" | "folder";

/** Colours in the palette, one per theme custom property (`--g0` to `--g9`). */
export const PALETTE_SIZE = 10;

/** The families a file extension is grouped into for colouring. */
export type LanguageKey =
  | "typescript"
  | "javascript"
  | "rust"
  | "python"
  | "config"
  | "css"
  | "markup"
  | "markdown"
  | "shell"
  | "other";

const LANGUAGE_EXTENSIONS: Record<string, LanguageKey> = {
  ts: "typescript",
  tsx: "typescript",
  mts: "typescript",
  cts: "typescript",
  js: "javascript",
  jsx: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  rs: "rust",
  py: "python",
  pyi: "python",
  json: "config",
  jsonc: "config",
  toml: "config",
  yaml: "config",
  yml: "config",
  ini: "config",
  conf: "config",
  css: "css",
  scss: "css",
  sass: "css",
  less: "css",
  html: "markup",
  htm: "markup",
  xml: "markup",
  svg: "markup",
  vue: "markup",
  svelte: "markup",
  md: "markdown",
  mdx: "markdown",
  markdown: "markdown",
  rst: "markdown",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  fish: "shell",
};

/** One palette slot per family, shared by the legend. */
const LANGUAGE_SLOT: Record<LanguageKey, number> = {
  typescript: 0,
  javascript: 1,
  rust: 2,
  python: 3,
  config: 4,
  css: 5,
  markup: 6,
  markdown: 7,
  shell: 8,
  other: 9,
};

const LANGUAGE_LABEL: Record<LanguageKey, string> = {
  typescript: "TypeScript",
  javascript: "JavaScript",
  rust: "Rust",
  python: "Python",
  config: "Config",
  css: "CSS",
  markup: "Markup",
  markdown: "Markdown",
  shell: "Shell",
  other: "Other",
};

/** The family a file belongs to, from the last extension of its label. */
export function languageOf(label: string): LanguageKey {
  const dot = label.lastIndexOf(".");
  if (dot <= 0 || dot === label.length - 1) return "other";
  return LANGUAGE_EXTENSIONS[label.slice(dot + 1).toLowerCase()] ?? "other";
}

export function languageLabel(key: LanguageKey): string {
  return LANGUAGE_LABEL[key];
}

export function languageSlot(key: LanguageKey): number {
  return LANGUAGE_SLOT[key];
}

/** The project id and relative path an entry node stands for, from its id. */
export function entryParts(nodeId: string): { projectId: string; relPath: string } | null {
  if (!nodeId.startsWith("f:")) return null;
  const rest = nodeId.slice(2);
  const split = rest.indexOf(":");
  if (split <= 0) return null;
  return { projectId: rest.slice(0, split), relPath: rest.slice(split + 1) };
}

/** The top-level folder a project file sits in; "" when it sits at the root. */
export function topFolder(relPath: string): string {
  const slash = relPath.indexOf("/");
  return slash <= 0 ? "" : relPath.slice(0, slash);
}

/** A stable palette slot for a folder, so a name keeps its colour. */
export function folderSlot(key: string): number {
  let hash = 0;
  for (let index = 0; index < key.length; index++) {
    hash = (hash * 31 + key.charCodeAt(index)) >>> 0;
  }
  return hash % PALETTE_SIZE;
}

/**
 * The nodes reachable from `start` within `depth` edges, with the number of
 * edges each took. Null when nothing is selected, so the caller can tell
 * "show everything" from "this node has no neighbours".
 */
export function withinHops(
  start: string | null,
  neighbours: Map<string, Set<string>>,
  depth: number,
): Map<string, number> | null {
  if (!start) return null;
  const seen = new Map([[start, 0]]);
  let frontier = [start];
  for (let hop = 1; hop <= depth; hop++) {
    const next: string[] = [];
    for (const id of frontier) {
      for (const near of neighbours.get(id) ?? []) {
        if (seen.has(near)) continue;
        seen.set(near, hop);
        next.push(near);
      }
    }
    if (next.length === 0) break;
    frontier = next;
  }
  return seen;
}
