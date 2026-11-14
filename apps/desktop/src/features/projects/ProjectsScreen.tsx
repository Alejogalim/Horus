import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { Workspace } from "../../app/Shell";
import { CommandPalette, type PaletteItem } from "../../components/CommandPalette";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  onProjectsChanged,
  type CrossGraph,
  type FileEntry,
  type PageGraph,
  type PendingTour,
  type Project,
  type ProjectContent,
  type ProjectTour,
} from "../../lib/ipc";
import { projectInfo, type ProjectFile } from "../../lib/projectInfo";
import { countLabel, relativeTime } from "./dashboard";
import { extensionOf } from "./files";
import { Graph, type FocusTarget } from "./Graph";
import { ProjectCards } from "./ProjectCards";
import { ProjectPage } from "./ProjectPage";
import { Treemap } from "./Treemap";
import { findTourNote, parseTourState, type TourStop } from "./tour";
import {
  buildGraph,
  entryNode,
  firstMatch,
  foldersIn,
  noteNode,
  pageSignature,
  pagesOfTag,
  projectNode,
  sameEntries,
  samePageGraph,
  type EdgeKind,
  type GraphEdge,
  type NodeKind,
  type Show,
  type Target,
} from "./graphModel";
import { NoteComposer } from "./NoteComposer";
import { notesAbout } from "./notesAbout";

/** Projects opened automatically when the screen loads. */
const AUTO_OPEN = 4;
/** How often the open folders are read again while the screen is watched. */
const FOLDER_POLL_MS = 4000;
/** How often the project list is read again, to notice a missing folder. */
const PROJECT_POLL_MS = 12_000;

const NO_GRAPH: PageGraph = { links: [], tags: [] };

/** What the Map is showing: one project's graph, every project, or the size map. */
type MapMode = "graph" | "cross" | "size";

const NO_CROSS: CrossGraph = { nodes: [], edges: [] };

/** A tour being followed, and the stop it is on. */
interface TourSession {
  projectId: string;
  stops: TourStop[];
  index: number;
}

const failOpen = (error: unknown, name?: string) => {
  if (error instanceof IpcCallError && error.code === "no_app") {
    return "No program on this computer could open that, not even its folder.";
  }
  return error instanceof IpcCallError && error.code === "unavailable"
    ? `The folder${name ? ` of ${name}` : ""} isn't on this device right now.`
    : "That couldn't be opened with another program.";
};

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
  /** Plain project data: notes, tags, links, tours and agent activity. */
  const [content, setContent] = useState<Map<string, ProjectContent>>(new Map());
  const [cross, setCross] = useState<CrossGraph>(NO_CROSS);
  const [crossSelected, setCrossSelected] = useState<string | null>(null);
  /** The file previewed on the project page, relative to its folder. */
  const [preview, setPreview] = useState<string | null>(null);
  /** The project's whole file list, for quick open and recent files; null while unread. */
  const [files, setFiles] = useState<ProjectFile[] | null>(null);
  const [quickOpen, setQuickOpen] = useState(false);
  /** Whether the Map shows the graph or the size map, and the size map's project. */
  const [mapMode, setMapMode] = useState<MapMode>("graph");
  const [mapProjectId, setMapProjectId] = useState<string | null>(null);
  /** The size map's file list; null while it is being read. */
  const [mapFiles, setMapFiles] = useState<ProjectFile[] | null>(null);
  const [tour, setTour] = useState<TourSession | null>(null);
  const [tourBusy, setTourBusy] = useState(false);
  /** The `open` map as of the last render, for callbacks that must not re-subscribe. */
  const openNow = useRef(open);
  useEffect(() => {
    openNow.current = open;
  }, [open]);

  const agentTargets = useMemo(() => {
    const targets = new Set<string>();
    for (const data of content.values()) {
      for (const entry of data.activity) targets.add(entry.target);
    }
    return targets;
  }, [content]);
  const graph = useMemo(
    () => buildGraph(projects, pages, open, pageGraph, show, content, agentTargets),
    [projects, pages, open, pageGraph, show, content, agentTargets],
  );
  const crossNodes = useMemo(
    () => cross.nodes.map((node) => ({ ...node, kind: node.kind as NodeKind })),
    [cross],
  );
  const crossEdges = useMemo(
    () => cross.edges.map((edge) => [edge.source, edge.target, edge.kind as EdgeKind] as GraphEdge),
    [cross],
  );
  const target = selected ? graph.targets.get(selected) : undefined;
  const openedProject = opened ? (projects.find((project) => project.id === opened) ?? null) : null;
  /** The project the size map shows: the chosen one, else the first that exists. */
  const mapProject = useMemo(
    () =>
      projects.find((project) => project.id === mapProjectId) ??
      projects.find((project) => project.available) ??
      projects[0] ??
      null,
    [projects, mapProjectId],
  );
  const mapProjectKey = mapProject?.id ?? null;
  const mapProjectAvailable = mapProject?.available ?? false;
  const targetTour = target?.kind === "project" ? findTourNote(pages, target.project.id) : null;
  const tourStop = tour ? tour.stops[tour.index] : undefined;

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

  const reloadContent = useCallback(async () => {
    const results = await Promise.all(
      projects.map(async (project) => {
        try {
          return [project.id, await ipc.projectContent(project.id)] as const;
        } catch {
          return [project.id, null] as const;
        }
      }),
    );
    const next = new Map<string, ProjectContent>();
    for (const [id, data] of results) if (data) next.set(id, data);
    setContent(next);
  }, [projects]);

  useEffect(() => {
    void reloadContent();
  }, [reloadContent, pageKey]);

  // A Projects write through the door emits this event, so an open screen
  // redraws without a reload. Regaining focus reads the store too.
  useEffect(() => {
    const stop = onProjectsChanged(() => void reloadContent());
    const onFocus = () => void reloadContent();
    window.addEventListener("focus", onFocus);
    return () => {
      stop();
      window.removeEventListener("focus", onFocus);
    };
  }, [reloadContent]);

  // The cross-project map is read while it is showing.
  useEffect(() => {
    if (view !== "map" || mapMode !== "cross") return;
    ipc
      .projectCrossGraph()
      .then(setCross, () => report("The cross-project map couldn't be read."));
  }, [view, mapMode, content, report]);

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

  /** The project's whole file list, for quick open and recent files; null while unread. */
  const openedId = openedProject?.id ?? null;
  // The folder behind the id: "Choose folder again" keeps the id and moves the
  // path, so the list has to be read again when either changes.
  const openedPath = openedProject?.path ?? null;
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
  }, [openedId, openedPath]);

  // Coming back to the window: the files may have changed on disk meanwhile
  // (the preview and the panels follow the list, so the last read is redone).
  useEffect(() => {
    if (!openedId) return;
    const onFocus = () => {
      projectInfo.files(openedId).then(setFiles, () => undefined);
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [openedId, openedPath]);

  // A previewed file that is no longer in the folder is dropped, so the pane
  // does not keep showing a file that has gone. An empty list may just be a
  // failed read, so it does not clear a file picked in the tree.
  useEffect(() => {
    if (preview === null || files === null || files.length === 0) return;
    if (!files.some((file) => file.path === preview)) setPreview(null);
  }, [files, preview]);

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

  // The size map reads the project's whole file list while it is showing.
  useEffect(() => {
    setMapFiles(null);
    if (mapMode !== "size" || !mapProjectKey || !mapProjectAvailable) return;
    let live = true;
    projectInfo.files(mapProjectKey).then(
      (list) => {
        if (live) setMapFiles(list);
      },
      () => {
        if (live) setMapFiles([]);
      },
    );
    return () => {
      live = false;
    };
  }, [mapMode, mapProjectKey, mapProjectAvailable]);

  /** Opens a file's folders in the graph, selects its node and centres it. */
  const focusPath = useCallback(async (project: Project, relPath: string) => {
    const folders = relPath.split("/").slice(0, -1).filter(Boolean);
    const targets = [{ nodeId: projectNode(project.id), relDir: "" }];
    let dir = "";
    for (const part of folders) {
      dir = dir ? `${dir}/${part}` : part;
      targets.push({ nodeId: entryNode(project.id, dir), relDir: dir });
    }
    const results = await Promise.all(
      targets.map(async ({ nodeId, relDir }) => {
        if (openNow.current.has(nodeId)) return null;
        try {
          return [nodeId, await ipc.projectEntries(project.id, relDir)] as const;
        } catch {
          return null;
        }
      }),
    );
    setOpen((current) => {
      const next = new Map(current);
      for (const result of results) if (result) next.set(result[0], result[1]);
      return next;
    });
    const id = relPath ? entryNode(project.id, relPath) : projectNode(project.id);
    setSelected(id);
    setFocus((current) => ({ id, nonce: (current?.nonce ?? 0) + 1 }));
  }, []);

  /** Reads the project's tour note and follows it on the Map. */
  const startTour = async (project: Project) => {
    const note = findTourNote(pages, project.id);
    if (!note) return;
    setTourBusy(true);
    try {
      const loaded = await ipc.pageLoad(note.id);
      const stops = parseTourState(loaded.state);
      if (stops.length === 0) {
        report('That tour has no "path: sentence" lines yet.');
        return;
      }
      setView("map");
      setMapMode("graph");
      setMapProjectId(project.id);
      setTour({ projectId: project.id, stops, index: 0 });
      await focusPath(project, stops[0]!.path);
    } catch {
      report("That tour couldn't be read.");
    } finally {
      setTourBusy(false);
    }
  };

  const tourStep = async (delta: number) => {
    if (!tour) return;
    const index = Math.max(0, Math.min(tour.stops.length - 1, tour.index + delta));
    setTour({ ...tour, index });
    const project = projects.find((candidate) => candidate.id === tour.projectId);
    const stop = tour.stops[index];
    if (project && stop) await focusPath(project, stop.path);
  };

  /** Follows a tour stored as data, the same way a tour note is followed. */
  const startTourId = async (project: Project, tour: ProjectTour) => {
    if (tour.steps.length === 0) {
      report("That tour has no stops yet.");
      return;
    }
    setView("map");
    setMapMode("graph");
    setMapProjectId(project.id);
    setTour({
      projectId: project.id,
      stops: tour.steps.map((step) => ({ path: step.path, text: step.note })),
      index: 0,
    });
    await focusPath(project, tour.steps[0]!.path);
  };

  const saveNote = async (
    project: Project,
    markdown: string,
    about: string | null = null,
  ): Promise<boolean> => {
    try {
      await ipc.projectNoteAdd(project.id, markdown, about);
      report("Note saved.");
      await reloadContent();
      return true;
    } catch {
      report("The note couldn't be saved.");
      return false;
    }
  };

  const acceptDraft = async (draft: PendingTour) => {
    try {
      await ipc.projectAcceptTour(draft.id);
      report(`Accepted “${draft.title}”.`);
      await reloadContent();
    } catch {
      report("That draft tour couldn't be accepted.");
    }
  };

  const rejectDraft = async (draft: PendingTour) => {
    try {
      await ipc.projectRejectTour(draft.id);
      report("The draft tour was rejected.");
      await reloadContent();
    } catch {
      report("That draft tour couldn't be rejected.");
    }
  };

  const openFileFromMap = (project: Project, relPath: string) => {
    setView("projects");
    setOpened(project.id);
    revealFile(project, relPath);
  };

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
      if ((await ipc.projectOpen(project.id, relPath)) === "opened_folder") {
        const extension = extensionOf(relPath);
        report(
          extension
            ? `No app is set to open .${extension} files, so its folder was opened instead.`
            : "No app could open that file, so its folder was opened instead.",
        );
      }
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
            {view === "map" && mapMode === "graph" && target && target.kind !== "note" && target.kind !== "tag" && (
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
            {view === "map" && mapMode === "cross" && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">all projects</span>
              </>
            )}
            {view === "map" && mapMode === "size" && mapProject && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{mapProject.name}</span>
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
            <div className="view-tabs" role="group" aria-label="Map view">
              <button className="view-tab" aria-pressed={mapMode === "graph"} onClick={() => setMapMode("graph")}>
                Graph
              </button>
              <button className="view-tab" aria-pressed={mapMode === "cross"} onClick={() => setMapMode("cross")}>
                All projects
              </button>
              <button className="view-tab" aria-pressed={mapMode === "size"} onClick={() => setMapMode("size")}>
                Size map
              </button>
            </div>
          )}

          {view === "map" && mapMode === "graph" && (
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

          {view === "map" && mapMode === "size" && projects.length > 1 && (
            <label className="map-project">
              <span className="sr-only">Project for the size map</span>
              <select
                value={mapProject?.id ?? ""}
                onChange={(event) => setMapProjectId(event.target.value)}
              >
                {projects.map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.name}
                  </option>
                ))}
              </select>
            </label>
          )}

          <p className="save">
            {view === "map"
              ? mapMode === "size"
                ? `${mapFiles?.length ?? 0} ${mapFiles?.length === 1 ? "file" : "files"}`
                : mapMode === "cross"
                  ? `${cross.nodes.length} ${cross.nodes.length === 1 ? "node" : "nodes"}`
                  : `${graph.nodes.length} ${graph.nodes.length === 1 ? "node" : "nodes"}`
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
        ) : mapMode === "cross" ? (
          <div className="graph-wrap">
            <Graph
              nodes={crossNodes}
              edges={crossEdges}
              selected={crossSelected}
              query=""
              focus={null}
              onPick={(id) => {
                setCrossSelected(id);
                if (!id || !id.startsWith("p:")) return;
                const project = projects.find((candidate) => projectNode(candidate.id) === id);
                if (!project) return;
                setMapMode("graph");
                setMapProjectId(project.id);
                setSelected(id);
                setFocus({ id, nonce: (focus?.nonce ?? 0) + 1 });
              }}
            />
            <aside className="inspector" aria-label="Selection" aria-live="polite">
              <h3 className="inspector-title">
                {cross.nodes.find((node) => node.id === crossSelected)?.label ?? "All projects"}
              </h3>
              <p className="inspector-text">
                Projects joined by shared tags, and Life pages that mention more than one project.
                Click a project to open its Map.
              </p>
            </aside>
          </div>
        ) : mapMode === "size" && mapProject ? (
          <div className="graph-wrap">
            <Treemap
              key={mapProject.id}
              files={mapFiles}
              name={mapProject.name}
              missing={!mapProject.available}
              onOpenFile={(relPath) => openFileFromMap(mapProject, relPath)}
            />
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
                  {targetTour && (
                    <button
                      className="btn btn-quiet btn-wide"
                      onClick={() => void startTour(target.project)}
                      disabled={tourBusy}
                    >
                      Start tour
                    </button>
                  )}
                  {target.project.available && (
                    <button className="btn btn-quiet btn-wide" onClick={() => void openInSystem(target.project, "")}>
                      Open folder
                    </button>
                  )}
                  <p className="inspector-label">Notes</p>
                  <ul className="inspector-list">
                    {(content.get(target.project.id)?.notes ?? []).map((note) => (
                      <li key={note.id}>
                        <button
                          className="inspector-link"
                          onClick={() => {
                            setSelected(noteNode(note.id));
                            setView("map");
                          }}
                        >
                          {note.title || "Untitled"}
                          {note.originApp && <span className="origin-badge">from {note.originApp}</span>}
                        </button>
                      </li>
                    ))}
                    {notesOf(target.project).map((page) => (
                      <li key={page.id}>
                        <button className="inspector-link" onClick={() => workspace.openPage(page.id)}>
                          {page.title || "Untitled"}
                        </button>
                      </li>
                    ))}
                    {notesOf(target.project).length === 0 &&
                      (content.get(target.project.id)?.notes.length ?? 0) === 0 && (
                        <li className="inspector-none">None yet</li>
                      )}
                  </ul>
                  <NoteComposer
                    about="this project"
                    onSave={(markdown) => saveNote(target.project, markdown)}
                  />
                  {(content.get(target.project.id)?.apps.length ?? 0) > 0 && (
                    <>
                      <p className="inspector-label">Agent activity</p>
                      <ul className="inspector-list">
                        {content.get(target.project.id)?.apps.map((app) => (
                          <li key={app.appName} className="agent-row">
                            <span className="agent-name">{app.appName}</span>
                            <span className="inspector-none">
                              {[
                                app.notes > 0 ? `${app.notes} notes` : null,
                                app.tags > 0 ? `${app.tags} tags` : null,
                                app.links > 0 ? `${app.links} links` : null,
                                app.tourSteps > 0 ? `${app.tourSteps} tour steps` : null,
                              ]
                                .filter(Boolean)
                                .join(", ")}
                            </span>
                          </li>
                        ))}
                      </ul>
                      <ul className="inspector-list">
                        {(content.get(target.project.id)?.activity ?? []).slice(0, 5).map((entry) => (
                          <li key={entry.id} className="agent-row">
                            <span className="agent-what" title={entry.label}>
                              {entry.label}
                            </span>
                            <span className="inspector-none">{relativeTime(entry.at)}</span>
                          </li>
                        ))}
                      </ul>
                    </>
                  )}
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
                  {(() => {
                    const about = `${target.entry.isDir ? "folder" : "file"}:${target.entry.relPath}`;
                    const here = notesAbout(content.get(target.project.id), about);
                    return (
                      <>
                        <p className="inspector-label">Notes on this {target.entry.isDir ? "folder" : "file"}</p>
                        <ul className="inspector-list">
                          {here.map((note) => (
                            <li key={note.id}>
                              <button
                                className="inspector-link"
                                onClick={() => setSelected(noteNode(note.id))}
                              >
                                {note.title || "Untitled"}
                              </button>
                            </li>
                          ))}
                          {here.length === 0 && <li className="inspector-none">None yet</li>}
                        </ul>
                        <NoteComposer
                          about={`this ${target.entry.isDir ? "folder" : "file"}`}
                          onSave={(markdown) => saveNote(target.project, markdown, about)}
                        />
                      </>
                    );
                  })()}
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

              {target?.kind === "projectNote" && (
                <>
                  <h3 className="inspector-title">{target.note.title || "Untitled"}</h3>
                  <p className="inspector-text">
                    {target.note.originApp ? `Written by ${target.note.originApp}` : "A note of yours"}
                    {" · "}
                    {relativeTime(target.note.updatedAt)}
                  </p>
                  <pre className="readme-text">{target.note.markdown}</pre>
                </>
              )}

              {target?.kind === "tour" && (
                <>
                  <h3 className="inspector-title">{target.tour.title}</h3>
                  <p className="inspector-text">
                    A tour with {countLabel(target.tour.steps.length, "stop", "stops")}
                    {target.tour.originApp && ` · written by ${target.tour.originApp}`}.
                  </p>
                  <button
                    className="btn btn-primary btn-wide"
                    onClick={() => void startTourId(target.project, target.tour)}
                  >
                    Start tour
                  </button>
                </>
              )}

              {target?.kind === "draftTour" && (
                <>
                  <h3 className="inspector-title">Draft · {target.draft.title}</h3>
                  <p className="inspector-text">
                    {target.draft.originApp} drafted {countLabel(target.draft.steps.length, "stop", "stops")}. Accept
                    it to make it playable.
                  </p>
                  <button className="btn btn-primary btn-wide" onClick={() => void acceptDraft(target.draft)}>
                    Accept tour
                  </button>
                  <button className="btn btn-quiet btn-wide" onClick={() => void rejectDraft(target.draft)}>
                    Reject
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
            {tour && tourStop && (
              <aside className="tour-card" aria-live="polite" aria-label="Guided tour">
                <p className="tour-count">
                  Stop {tour.index + 1} of {tour.stops.length}
                </p>
                <p className="tour-path">{tourStop.path}</p>
                <p className="tour-text">{tourStop.text}</p>
                <div className="tour-actions">
                  <button
                    className="btn btn-quiet"
                    onClick={() => void tourStep(-1)}
                    disabled={tour.index === 0}
                  >
                    Previous
                  </button>
                  <button
                    className="btn btn-quiet"
                    onClick={() => void tourStep(1)}
                    disabled={tour.index >= tour.stops.length - 1}
                  >
                    Next
                  </button>
                  <button className="btn btn-quiet" onClick={() => setTour(null)}>
                    End
                  </button>
                </div>
              </aside>
            )}
          </div>
          ))}
        {view === "projects" && (
          <div className="dashboard-scroll">
            {openedProject ? (
              <ProjectPage
                project={openedProject}
                pages={pages}
                content={content.get(openedProject.id) ?? null}
                open={open}
                files={files}
                preview={preview}
                onBack={() => setOpened(null)}
                onMap={() => showOnMap(openedProject)}
                onStartTour={() => void startTour(openedProject)}
                onStartTourId={(tour) => void startTourId(openedProject, tour)}
                onNewNoteSave={(markdown) => saveNote(openedProject, markdown)}
                onAcceptTour={(draft) => void acceptDraft(draft)}
                onRejectTour={(draft) => void rejectDraft(draft)}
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
                onNewNote={() => undefined}
                onOpenPage={workspace.openPage}
                onReport={report}
              />
            ) : (
              <ProjectCards
                projects={projects}
                pages={pages}
                content={content}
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
