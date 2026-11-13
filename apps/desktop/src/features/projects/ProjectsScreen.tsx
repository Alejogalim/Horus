import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { IpcCallError, ipc, type FileEntry, type Page, type Project } from "../../lib/ipc";
import { Graph, type GraphEdge, type GraphNode } from "./Graph";

/** A folder shows at most this many children; the rest collapse into one node. */
const MAX_CHILDREN = 60;
/** Projects opened automatically when the screen loads. */
const AUTO_OPEN = 4;

const projectNode = (projectId: string) => `p:${projectId}`;
const entryNode = (projectId: string, relPath: string) => `f:${projectId}:${relPath}`;
const noteNode = (pageId: string) => `n:${pageId}`;

/** What a graph node stands for, worked out from its id. */
type Target =
  | { kind: "project"; project: Project }
  | { kind: "entry"; project: Project; entry: FileEntry }
  | { kind: "note"; page: Page };

interface Built {
  nodes: GraphNode[];
  edges: GraphEdge[];
  targets: Map<string, Target>;
}

function build(projects: Project[], pages: Page[], open: Map<string, FileEntry[]>): Built {
  const nodes: GraphNode[] = [];
  const edges: GraphEdge[] = [];
  const targets = new Map<string, Target>();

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
    nodes.push({ id, label: project.name, kind: "project", open: open.has(id), faded: !project.available });
    targets.set(id, { kind: "project", project });
    addChildren(project, id);
    for (const page of pages) {
      if (page.projectId !== project.id) continue;
      const note = noteNode(page.id);
      nodes.push({ id: note, label: page.title || "Untitled", kind: "note" });
      edges.push([id, note]);
      targets.set(note, { kind: "note", page });
    }
  }
  return { nodes, edges, targets };
}

export function ProjectsScreen({ workspace }: { workspace: Workspace }) {
  const { projects, pages, loaded, sidebarOpen, report } = workspace;
  /** Expanded projects and folders, by node id, with their contents. */
  const [open, setOpen] = useState<Map<string, FileEntry[]>>(new Map());
  const [selected, setSelected] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  const graph = useMemo(() => build(projects, pages, open), [projects, pages, open]);
  const target = selected ? graph.targets.get(selected) : undefined;

  const expand = useCallback(
    async (nodeId: string, project: Project, relDir: string) => {
      try {
        const entries = await ipc.projectEntries(project.id, relDir);
        setOpen((current) => new Map(current).set(nodeId, entries));
      } catch (error) {
        report(
          error instanceof IpcCallError && error.code === "unavailable"
            ? `The folder of ${project.name} isn't on this device right now.`
            : "That folder couldn't be read.",
        );
      }
    },
    [report],
  );

  const collapse = (nodeId: string) => {
    setOpen((current) => {
      const next = new Map(current);
      const prefix = nodeId.startsWith("p:") ? `f:${nodeId.slice(2)}:` : `${nodeId}/`;
      for (const key of next.keys()) {
        if (key === nodeId || key.startsWith(prefix)) next.delete(key);
      }
      return next;
    });
  };

  const toggle = (nodeId: string, node: Target) => {
    if (node.kind === "note") return;
    if (node.kind === "entry" && !node.entry.isDir) return;
    if (open.has(nodeId)) collapse(nodeId);
    else void expand(nodeId, node.project, node.kind === "entry" ? node.entry.relPath : "");
  };

  const pick = (nodeId: string | null) => {
    setSelected(nodeId);
    const node = nodeId ? graph.targets.get(nodeId) : undefined;
    if (nodeId && node) toggle(nodeId, node);
  };

  // Open the first few projects when the screen loads, and any project that
  // appears later (added by the button or dropped on the window).
  const seen = useRef<Set<string> | null>(null);
  useEffect(() => {
    if (!loaded) return;
    const first = seen.current === null;
    const known = (seen.current ??= new Set());
    const fresh = projects.filter((candidate) => candidate.available && !known.has(candidate.id));
    for (const project of projects) known.add(project.id);
    const toOpen = first ? fresh.slice(0, AUTO_OPEN) : fresh;
    if (toOpen.length === 0) return;
    void Promise.all(
      toOpen.map((project) =>
        ipc
          .projectEntries(project.id, "")
          .then((entries) => [projectNode(project.id), entries] as const)
          .catch(() => null),
      ),
    ).then((results) =>
      setOpen((current) => {
        const next = new Map(current);
        for (const result of results) if (result) next.set(result[0], result[1]);
        return next;
      }),
    );
  }, [loaded, projects]);

  const add = async () => {
    setAdding(true);
    const project = await workspace.addProject();
    setAdding(false);
    if (!project) return;
    setSelected(projectNode(project.id));
  };

  const remove = async (project: Project) => {
    collapse(projectNode(project.id));
    setSelected(null);
    await workspace.removeProject(project.id);
  };

  const notesOf = (project: Project) => pages.filter((page) => page.projectId === project.id);

  return (
    <>
      <aside className="sidebar" aria-label="Projects" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Projects</h2>
            {loaded && <span className="sidebar-count">{projects.length}</span>}
          </header>
          <button className="btn btn-primary btn-wide" onClick={() => void add()} disabled={adding}>
            <Icon name="plus" />
            Add folder
          </button>
          <ul className="pages">
            {projects.map((project) => {
              const id = projectNode(project.id);
              return (
                <li key={project.id} className="pages-item">
                  <button
                    className="page-row project-row"
                    aria-current={selected === id ? "true" : undefined}
                    onClick={() => setSelected(id)}
                  >
                    <span className="project-dot" data-missing={!project.available || undefined} />
                    <span className="page-name">{project.name}</span>
                    {!project.available && <span className="page-tag">missing</span>}
                  </button>
                </li>
              );
            })}
          </ul>
          {loaded && projects.length === 0 && (
            <p className="sidebar-empty">A project is a folder on this computer. Horus draws it as a graph.</p>
          )}
        </div>
      </aside>

      <main className="stage stage-graph">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={workspace.toggleSidebar}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide projects (Ctrl+\\)" : "Show projects (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide projects" : "Show projects"}</span>
          </button>
          <p className="crumbs">
            <span>projects</span>
            {target && target.kind !== "note" && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">
                  {target.project.name}
                  {target.kind === "entry" && `/${target.entry.relPath}`}
                </span>
              </>
            )}
          </p>
          <p className="save">
            {graph.nodes.length} {graph.nodes.length === 1 ? "node" : "nodes"}
          </p>
        </header>

        {projects.length === 0 ? (
          <div className="blank">
            <HorusMark />
            <h1 className="blank-title">Map your first project</h1>
            <p className="blank-text">
              Choose a folder, or drag one onto this window, and Horus draws its files as a graph you can explore. Only the project's name and
              your notes are stored in the vault; file names are read fresh each time.
            </p>
            <button className="btn btn-primary" onClick={() => void add()} disabled={adding}>
              <Icon name="plus" />
              Add folder
            </button>
          </div>
        ) : (
          <div className="graph-wrap">
            <Graph nodes={graph.nodes} edges={graph.edges} selected={selected} onPick={pick} />

            <aside className="inspector" aria-label="Selection" aria-live="polite">
              {!target && (
                <>
                  <h3 className="inspector-title">Graph</h3>
                  <ul className="legend">
                    <li>
                      <span className="legend-dot legend-project" /> project
                    </li>
                    <li>
                      <span className="legend-dot legend-dir" /> folder
                    </li>
                    <li>
                      <span className="legend-dot legend-file" /> file
                    </li>
                    <li>
                      <span className="legend-dot legend-note" /> your note
                    </li>
                  </ul>
                  <p className="inspector-text">
                    Click a project or folder to open or close it. Drag to move things, scroll to zoom.
                  </p>
                </>
              )}

              {target?.kind === "project" && (
                <>
                  <h3 className="inspector-title">{target.project.name}</h3>
                  <p className="inspector-path">{target.project.path ?? "No folder on this device"}</p>
                  {!target.project.available && (
                    <p className="inspector-text">This folder can't be found right now. Its notes are still here.</p>
                  )}
                  <p className="inspector-label">Notes</p>
                  <ul className="inspector-list">
                    {notesOf(target.project).map((page) => (
                      <li key={page.id}>
                        <button className="inspector-link" onClick={() => workspace.openPage(page.id)}>
                          {page.title || "Untitled"}
                        </button>
                      </li>
                    ))}
                    {notesOf(target.project).length === 0 && <li className="inspector-none">None yet</li>}
                  </ul>
                  <button className="btn btn-quiet btn-wide" onClick={() => void workspace.newPage(target.project.id)}>
                    <Icon name="plus" />
                    New note
                  </button>
                  <button className="btn btn-quiet btn-wide btn-danger" onClick={() => void remove(target.project)}>
                    Remove from Horus
                  </button>
                  <p className="inspector-foot">Removing never touches the folder on disk.</p>
                </>
              )}

              {target?.kind === "entry" && (
                <>
                  <h3 className="inspector-title">{target.entry.name}</h3>
                  <p className="inspector-path">{target.entry.relPath}</p>
                  <p className="inspector-text">
                    {target.entry.isDir ? "Folder" : "File"} in {target.project.name}
                  </p>
                </>
              )}

              {target?.kind === "note" && (
                <>
                  <h3 className="inspector-title">{target.page.title || "Untitled"}</h3>
                  <p className="inspector-text">A note of yours, kept in the vault.</p>
                  <button className="btn btn-primary btn-wide" onClick={() => workspace.openPage(target.page.id)}>
                    Open in Life
                  </button>
                </>
              )}
            </aside>
          </div>
        )}
      </main>
    </>
  );
}
