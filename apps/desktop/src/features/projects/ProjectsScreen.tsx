import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { Workspace } from "../../app/Shell";
import { CommandPalette, type PaletteItem } from "../../components/CommandPalette";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { IpcCallError, ipc, type FileEntry, type PageGraph, type Project } from "../../lib/ipc";
import { projectInfo, type ProjectFile } from "../../lib/projectInfo";
import { Graph, type FocusTarget } from "./Graph";
import { ProjectCards } from "./ProjectCards";
import { ProjectPage } from "./ProjectPage";
import {
  buildGraph,
  entryNode,
  firstMatch,
  foldersIn,
  pageSignature,
  pagesOfTag,
  projectNode,
  sameEntries,
  samePageGraph,
  type Show,
  type Target,
} from "./graphModel";

/** Projects opened automatically when the screen loads. */
const AUTO_OPEN = 4;
/** How often the open folders are read again while the screen is watched. */
const FOLDER_POLL_MS = 4000;
/** How often the project list is read again, to notice a missing folder. */
const PROJECT_POLL_MS = 12_000;

const NO_GRAPH: PageGraph = { links: [], tags: [] };

const failOpen = (error: unknown, name?: string) =>
  error instanceof IpcCallError && error.code === "unavailable"
    ? `The folder${name ? ` of ${name}` : ""} isn't on this device right now.`
    : "That couldn't be opened with another program.";

export const ProjectsScreen = memo(function ProjectsScreen({ workspace }: { workspace: Workspace }) {
  const { projects, pages, loaded, sidebarOpen, report } = workspace;
  /** Projects (the cards) is the default; Map is the graph. */
  const [view, setView] = useState<"projects" | "map">("projects");
  /** The project whose page is open, by id. */
  const [opened, setOpened] = useState<string | null>(null);
  /** Expanded projects and folders, by node id, with their contents. */
  const [open, setOpen] = useState<Map<string, FileEntry[]>>(new Map());
  const [selected, setSelected] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [show, setShow] = useState<Show>({ files: true, notes: true, tags: true });
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<FocusTarget | null>(null);
  const [pageGraph, setPageGraph] = useState<PageGraph>(NO_GRAPH);
  /** The file previewed on the project page, relative to its folder. */
  const [preview, setPreview] = useState<string | null>(null);
  /** The project's whole file list, for quick open and recent files; null while unread. */
  const [files, setFiles] = useState<ProjectFile[] | null>(null);
  const [quickOpen, setQuickOpen] = useState(false);
  /** The `open` map as of the last render, for callbacks that must not re-subscribe. */
  const openNow = useRef(open);
  useEffect(() => {
    openNow.current = open;
  }, [open]);

  const graph = useMemo(() => buildGraph(projects, pages, open, pageGraph, show), [projects, pages, open, pageGraph, show]);
  const target = selected ? graph.targets.get(selected) : undefined;
  const openedProject = opened ? (projects.find((project) => project.id === opened) ?? null) : null;

  // Links and tags live in the page documents, so they are read back whenever
  // the page list changes (and once when the screen opens).
  const pageKey = useMemo(() => pageSignature(pages), [pages]);

  const applyGraph = useCallback((next: PageGraph) => {
    // Only a real change replaces the state, so the layout stays put.
    setPageGraph((current) => (samePageGraph(current, next) ? current : next));
  }, []);
  const readGraph = useCallback(
    () => ipc.pageGraph().then(applyGraph, () => report("The links between your pages couldn't be read.")),
    [applyGraph, report],
  );

  useEffect(() => {
    // The page list is the cheap signal that a note (and so its links and
    // tags) may have changed.
    void readGraph();
  }, [pageKey, readGraph]);

  const loadEntries = useCallback(
    async (projectId: string, relDir: string): Promise<FileEntry[] | null> => {
      try {
        return await ipc.projectEntries(projectId, relDir);
      } catch {
        return null;
      }
    },
    [],
  );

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

  /** The project's whole file list, for quick open and recent files. */
  const openedId = openedProject?.id ?? null;
  useEffect(() => {
    setPreview(null);
    setFiles(null);
    if (!openedId) return;
    let live = true;
    projectInfo.files(openedId).then(
      (list) => {
        if (live) setFiles(list);
      },
      () => {
        if (live) setFiles([]);
      },
    );
    return () => {
      live = false;
    };
  }, [openedId]);

  // The tree needs the project's root, even for a project that was not among
  // the few opened on load.
  useEffect(() => {
    if (!openedProject || !openedProject.available) return;
    const root = projectNode(openedProject.id);
    if (openNow.current.has(root)) return;
    void expand(root, openedProject, "");
  }, [expand, openedProject]);

  /** Opens every ancestor folder of a file, then previews it. */
  const revealFile = useCallback((project: Project, relPath: string) => {
    const folders = relPath.split("/").slice(0, -1);
    const targets = [{ nodeId: projectNode(project.id), relDir: "" }];
    let dir = "";
    for (const part of folders) {
      dir = dir ? `${dir}/${part}` : part;
      targets.push({ nodeId: entryNode(project.id, dir), relDir: dir });
    }
    void Promise.all(
      targets.map(async ({ nodeId, relDir }) => {
        if (openNow.current.has(nodeId)) return null;
        try {
          return [nodeId, await ipc.projectEntries(project.id, relDir)] as const;
        } catch {
          return null;
        }
      }),
    ).then((results) =>
      setOpen((current) => {
        const next = new Map(current);
        for (const result of results) if (result) next.set(result[0], result[1]);
        return next;
      }),
    );
    setSelected(entryNode(project.id, relPath));
    setPreview(relPath);
  }, []);

  // Ctrl+P on the project page: the quick open picker over the whole file list.
  const onProjectPage = view === "projects" && openedProject !== null;
  useEffect(() => {
    if (!onProjectPage) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.ctrlKey === false && event.metaKey === false) return;
      if (event.altKey || event.shiftKey) return;
      if (event.key.toLowerCase() !== "p") return;
      event.preventDefault();
      setQuickOpen(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onProjectPage]);

  const quickItems = useMemo<PaletteItem[]>(() => {
    if (!openedProject) return [];
    return [...(files ?? [])]
      .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
      .map((file) => ({
        id: file.path,
        group: "Files",
        label: file.path,
        run: () => revealFile(openedProject, file.path),
      }));
  }, [files, openedProject, revealFile]);


  const toggle = (nodeId: string, node: Target) => {
    if (node.kind === "note" || node.kind === "tag") return;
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
  // becomes available later (added, dropped on the window, or re-linked).
  /** The projects seen so far, and whether their folder was there. */
  const seen = useRef<Map<string, boolean> | null>(null);
  useEffect(() => {
    if (!loaded) return;
    const first = seen.current === null;
    const known = (seen.current ??= new Map());
    const fresh = projects.filter(
      (candidate) => candidate.available && (first || known.get(candidate.id) !== true),
    );
    for (const project of projects) known.set(project.id, project.available);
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

  // Follow the disk: re-read every expanded folder, and the project list. Each
  // update only happens when something actually differs, so an idle graph
  // keeps its settled layout.
  const reloadProjects = workspace.reloadProjects;
  useEffect(() => {
    let folderTimer: number | undefined;
    let projectTimer: number | undefined;

    const recheckFolders = async () => {
      const folders = foldersIn(openNow.current);
      if (folders.length === 0) return;
      const results = await Promise.all(
        folders.map(async (folder) => {
          const entries = await loadEntries(folder.projectId, folder.relDir);
          return [folder.nodeId, entries] as const;
        }),
      );
      setOpen((current) => {
        let changed = false;
        const next = new Map(current);
        for (const [nodeId, entries] of results) {
          if (!entries) {
            // A folder that can no longer be read closes: showing what it
            // used to hold would be a lie.
            if (!next.delete(nodeId)) continue;
            changed = true;
            continue;
          }
          const before = next.get(nodeId);
          // Closed (or its project removed) while the read was in flight.
          if (!before || sameEntries(before, entries)) continue;
          next.set(nodeId, entries);
          changed = true;
        }
        return changed ? next : current;
      });
    };

    // Every four seconds: the contents of every folder on screen. The links
    // and tags are read when the page list changes, not on this timer, so the
    // index is not rebuilt over and over.
    const recheck = () => void recheckFolders();
    // The screen is only mounted while it is the visible section, so this
    // tracks the window's focus and the tab's visibility only.
    let focused = document.hasFocus();
    const watching = () => focused && document.visibilityState === "visible";
    const start = () => {
      if (folderTimer !== undefined) return;
      folderTimer = window.setInterval(recheck, FOLDER_POLL_MS);
      projectTimer = window.setInterval(() => void reloadProjects(), PROJECT_POLL_MS);
    };
    const stop = () => {
      if (folderTimer === undefined) return;
      window.clearInterval(folderTimer);
      window.clearInterval(projectTimer);
      folderTimer = undefined;
      projectTimer = undefined;
    };
    const sync = () => (watching() ? start() : stop());
    const onFocus = () => {
      focused = true;
      // Read once on return, so a change made while away shows at once.
      recheck();
      void reloadProjects();
      sync();
    };
    const onBlur = () => {
      focused = false;
      sync();
    };

    const onVisibility = () => {
      if (document.visibilityState === "visible") onFocus();
      else sync();
    };

    sync();
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
    };
  }, [loadEntries, reloadProjects]);

  const add = async () => {
    setAdding(true);
    const project = await workspace.addProject();
    setAdding(false);
    if (!project) return;
    if (view === "map") setSelected(projectNode(project.id));
  };

  const remove = async (project: Project) => {
    collapse(projectNode(project.id));
    setSelected(null);
    if (opened === project.id) setOpened(null);
    await workspace.removeProject(project.id);
  };

  const openInSystem = async (project: Project, relPath: string) => {
    try {
      await ipc.projectOpen(project.id, relPath);
    } catch (error) {
      report(failOpen(error, project.name));
    }
  };

  const rename = async (project: Project, name: string): Promise<boolean> => {
    try {
      await ipc.projectRename(project.id, name);
    } catch {
      report("The new name couldn't be saved.");
      return false;
    }
    await workspace.reloadProjects();
    return true;
  };

  const relink = async (project: Project) => {
    try {
      if (!(await ipc.projectRelink(project.id))) return;
    } catch {
      report("The folder couldn't be linked to this project.");
      return;
    }
    await workspace.reloadProjects();
    // The old folder's contents are stale: forget every open node below the
    // project, then show its new root again if it was open.
    const root = projectNode(project.id);
    const wasOpen = open.has(root);
    collapse(root);
    if (wasOpen) await expand(root, project, "");
  };

  const notesOf = (project: Project) => pages.filter((page) => page.projectId === project.id);

  /** Opens the Map view with this project in the middle of the canvas. */
  const showOnMap = (project: Project) => {
    const id = projectNode(project.id);
    setView("map");
    setSelected(id);
    setFocus({ id, nonce: (focus?.nonce ?? 0) + 1 });
  };

  const search = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      const id = firstMatch(graph.nodes, query);
      if (id) {
        setSelected(id);
        setFocus({ id, nonce: (focus?.nonce ?? 0) + 1 });
      }
    } else if (event.key === "Escape") {
      setQuery("");
    }
  };

  const toggleShow = (key: keyof Show) => setShow((current) => ({ ...current, [key]: !current[key] }));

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
                    aria-current={
                      (view === "map" ? selected === id : opened === project.id) ? "true" : undefined
                    }
                    onClick={() => (view === "map" ? setSelected(id) : setOpened(project.id))}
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
            <p className="sidebar-empty">
              A project is a folder on this computer. Its card shows what is inside it.
            </p>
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
            {view === "map" && target && target.kind !== "note" && target.kind !== "tag" && (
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
            {view === "projects" && openedProject && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{openedProject.name}</span>
              </>
            )}
          </p>

          <div className="view-tabs" role="group" aria-label="Projects view">
            <button className="view-tab" aria-pressed={view === "projects"} onClick={() => setView("projects")}>
              Projects
            </button>
            <button className="view-tab" aria-pressed={view === "map"} onClick={() => setView("map")}>
              Map
            </button>
          </div>

          {view === "map" && (
            <div className="graph-tools">
              <label className="search-field">
                <Icon name="search" />
                <input
                  type="text"
                  value={query}
                  placeholder="Find a node"
                  aria-label="Search the graph"
                  spellCheck={false}
                  onChange={(event) => setQuery(event.target.value)}
                  onKeyDown={search}
                />
              </label>
              {(["files", "notes", "tags"] as const).map((key) => (
                <button
                  key={key}
                  className="toggle"
                  aria-pressed={show[key]}
                  onClick={() => toggleShow(key)}
                  // Tags join notes, so they need notes on screen to mean anything.
                  disabled={key === "tags" && !show.notes}
                  title={
                    key === "tags" && !show.notes ? "Tags appear with notes" : `Show ${key}`
                  }
                >
                  {key}
                </button>
              ))}
            </div>
          )}

          <p className="save">
            {view === "map"
              ? `${graph.nodes.length} ${graph.nodes.length === 1 ? "node" : "nodes"}`
              : `${projects.length} ${projects.length === 1 ? "project" : "projects"}`}
          </p>
        </header>

        {view === "map" && (
          projects.length === 0 ? (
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
            <Graph
              nodes={graph.nodes}
              edges={graph.edges}
              selected={selected}
              query={query}
              focus={focus}
              onPick={pick}
            />

            <aside className="inspector" aria-label="Selection" aria-live="polite">
              {!target && (
                <>
                  <h3 className="inspector-title">Graph</h3>
                  <ul className="legend">
                    <li>
                      <span className="legend-dot legend-project" /> project
                    </li>
                    {show.files && (
                      <>
                        <li>
                          <span className="legend-dot legend-dir" /> folder
                        </li>
                        <li>
                          <span className="legend-dot legend-file" /> file
                        </li>
                      </>
                    )}
                    {show.notes && (
                      <li>
                        <span className="legend-dot legend-note" /> note
                      </li>
                    )}
                    {show.tags && show.notes && (
                      <li>
                        <span className="legend-dot legend-tag" /> tag
                      </li>
                    )}
                    {show.notes && (
                      <>
                        <li>
                          <span className="legend-line" /> link
                        </li>
                        {show.tags && (
                          <li>
                            <span className="legend-line legend-line-tag" /> tag edge
                          </li>
                        )}
                      </>
                    )}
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
                    <p className="inspector-missing">
                      This folder can't be found right now, so its files aren't shown. Its notes are still here.
                    </p>
                  )}
                  <button
                    className="btn btn-quiet btn-wide"
                    onClick={() => {
                      setView("projects");
                      setOpened(target.project.id);
                    }}
                  >
                    Project page
                  </button>
                  {target.project.available && (
                    <button className="btn btn-quiet btn-wide" onClick={() => void openInSystem(target.project, "")}>
                      Open folder
                    </button>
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
                  <button
                    className="btn btn-primary btn-wide"
                    onClick={() => void openInSystem(target.project, target.entry.relPath)}
                  >
                    Open
                  </button>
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

              {target?.kind === "tag" && (
                <>
                  <h3 className="inspector-title">#{target.tag}</h3>
                  <p className="inspector-label">Pages</p>
                  <ul className="inspector-list">
                    {pagesOfTag(pages, pageGraph, target.tag).map((page) => (
                      <li key={page.id}>
                        <button className="inspector-link" onClick={() => workspace.openPage(page.id)}>
                          {page.title || "Untitled"}
                        </button>
                      </li>
                    ))}
                  </ul>
                  <p className="inspector-foot">A tag is written in a note's text, as #name.</p>
                </>
              )}
            </aside>
          </div>
          ))}
        {view === "projects" && (
          <div className="dashboard-scroll">
            {openedProject ? (
              <ProjectPage
                project={openedProject}
                pages={pages}
                open={open}
                files={files}
                preview={preview}
                onBack={() => setOpened(null)}
                onMap={() => showOnMap(openedProject)}
                onOpenFolder={() => void openInSystem(openedProject, "")}
                onOpenFile={(relPath) => void openInSystem(openedProject, relPath)}
                onToggleFolder={(relDir) => {
                  const nodeId = entryNode(openedProject.id, relDir);
                  if (open.has(nodeId)) collapse(nodeId);
                  else void expand(nodeId, openedProject, relDir);
                }}
                onPreview={setPreview}
                onRevealFile={(relPath) => revealFile(openedProject, relPath)}
                onRelink={() => void relink(openedProject)}
                onRename={(name) => rename(openedProject, name)}
                onNewNote={() => void workspace.newPage(openedProject.id)}
                onOpenPage={workspace.openPage}
                onReport={report}
              />
            ) : (
              <ProjectCards
                projects={projects}
                pages={pages}
                adding={adding}
                onAdd={() => void add()}
                onOpen={(project) => setOpened(project.id)}
                onRelink={(project) => void relink(project)}
              />
            )}
          </div>
        )}
      </main>

      {quickOpen && openedProject && (
        <CommandPalette
          items={quickItems}
          onClose={() => setQuickOpen(false)}
          showAll
          placeholder="Open a file in this project…"
        />
      )}
    </>
  );
});
