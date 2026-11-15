import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { CommandPalette, type PaletteItem } from "../components/CommandPalette";
import { HorusMark } from "../components/HorusMark";
import { Icon } from "../components/Icon";
import { ShortcutSheet } from "../components/ShortcutSheet";
import { ConnectorScreen } from "../features/connector/ConnectorScreen";
import { InboxScreen } from "../features/inbox/InboxScreen";
import { LifeScreen } from "../features/life/LifeScreen";
import { OrganizerScreen } from "../features/organizer/OrganizerScreen";
import { ProjectsScreen } from "../features/projects/ProjectsScreen";
import { VaultPanel } from "../features/vault/VaultPanel";
import { autoLockMinutes, shouldLock } from "../lib/autoLock";
import { ipc, onInboxChanged, onInboxNew, type Page, type Project } from "../lib/ipc";
import { CLOSE_BLOCKED, saveAll } from "../lib/saveRegistry";
import { currentTheme, setTheme, type Theme } from "../lib/theme";
import { revealTheme } from "../lib/transition";

export type Section = "life" | "projects" | "organizer" | "inbox" | "connector";

/** What the sections can read and do. Owned here so both share one copy. */
export interface Workspace {
  pages: Page[];
  projects: Project[];
  loaded: boolean;
  selected: string | null;
  sidebarOpen: boolean;
  toggleSidebar: () => void;
  /** Opens a page in Life, from anywhere. */
  openPage: (pageId: string) => void;
  newPage: (projectId?: string | null) => Promise<void>;
  renamePage: (pageId: string, title: string) => void;
  pinPage: (pageId: string, pinned: boolean) => void;
  trashPage: (pageId: string) => Promise<void>;
  reloadPages: () => Promise<void>;
  addProject: () => Promise<Project | null>;
  removeProject: (projectId: string) => Promise<void>;
  /** Shows a short message at the bottom of the window. */
  report: (message: string) => void;
}

/** Pinned first, then oldest first: the order the backend lists them in. */
function sortPages(pages: Page[]): Page[] {
  return [...pages].sort(
    (a, b) => Number(b.pinned) - Number(a.pinned) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
}

const TOAST_MS = 6000;

export function Shell() {
  const [section, setSection] = useState<Section>("life");
  const [pages, setPages] = useState<Page[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [theme, setThemeState] = useState<Theme>(currentTheme);
  const [locking, setLocking] = useState(false);
  const [overlay, setOverlay] = useState<"palette" | "shortcuts" | "vault" | "close-blocked" | null>(null);
  const [dragging, setDragging] = useState(false);
  const [lockAfter, setLockAfter] = useState(autoLockMinutes);
  const [toast, setToast] = useState<{ message: string; id: number } | null>(null);
  const [mailNotice, setMailNotice] = useState<{ count: number; id: number } | null>(null);
  const [inboxUnread, setInboxUnread] = useState(0);

  const report = useCallback((message: string) => setToast({ message, id: Date.now() }), []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const reloadPages = useCallback(async () => {
    setPages(await ipc.pageList());
  }, []);

  useEffect(() => {
    Promise.all([ipc.pageList(), ipc.projectList()])
      .then(([loadedPages, loadedProjects]) => {
        setPages(loadedPages);
        setProjects(loadedProjects);
      })
      .catch(() => report("Your vault's contents couldn't be loaded. Lock it and unlock it again."))
      .finally(() => setLoaded(true));
  }, [report]);

  const loadInboxUnread = useCallback(() => {
    ipc
      .inboxUnreadTotal()
      .then(setInboxUnread)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    const initial = window.setTimeout(loadInboxUnread, 0);
    const timer = window.setInterval(loadInboxUnread, 60_000);
    let unlisten: (() => void) | undefined;
    void onInboxChanged(loadInboxUnread).then((stop) => {
      unlisten = stop;
    });
    return () => {
      window.clearTimeout(initial);
      window.clearInterval(timer);
      unlisten?.();
    };
  }, [loadInboxUnread]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void onInboxNew((event) => {
      if (event.source !== "gmail" || event.count <= 0) return;
      setMailNotice({ count: event.count, id: Date.now() });
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);

  useEffect(() => {
    if (!mailNotice) return;
    const timer = window.setTimeout(() => setMailNotice(null), 8_000);
    return () => window.clearTimeout(timer);
  }, [mailNotice]);

  const openPage = useCallback((pageId: string) => {
    setSection("life");
    setSelected(pageId);
  }, []);

  const newPage = useCallback(
    async (projectId: string | null = null) => {
      try {
        const page = await ipc.pageCreate("", projectId);
        setPages((current) => sortPages([...current, page]));
        openPage(page.id);
      } catch {
        report("The page couldn't be created. Try again.");
      }
    },
    [openPage, report],
  );

  const renamePage = useCallback(
    (pageId: string, title: string) => {
      setPages((current) => current.map((page) => (page.id === pageId ? { ...page, title } : page)));
      ipc.pageRename(pageId, title).catch(() => {
        report("The new name couldn't be saved.");
        void reloadPages();
      });
    },
    [reloadPages, report],
  );

  const pinPage = useCallback(
    (pageId: string, pinned: boolean) => {
      setPages((current) =>
        sortPages(current.map((page) => (page.id === pageId ? { ...page, pinned } : page))),
      );
      ipc.pageSetPinned(pageId, pinned).catch(() => {
        report("The pin couldn't be saved.");
        void reloadPages();
      });
    },
    [reloadPages, report],
  );

  const trashPage = useCallback(
    async (pageId: string) => {
      try {
        // An open editor must finish saving before its page goes to the trash.
        if (pageId === selected) {
          await saveAll();
          setSelected(null);
        }
        await ipc.pageTrash(pageId);
        setPages((current) => current.filter((page) => page.id !== pageId));
      } catch {
        report("The page couldn't be moved to the trash.");
      }
    },
    [report, selected],
  );

  const addProject = useCallback(async () => {
    try {
      const project = await ipc.projectAdd();
      if (project) {
        setProjects((current) =>
          current.some((existing) => existing.id === project.id) ? current : [...current, project],
        );
      }
      return project;
    } catch {
      report("That folder couldn't be added as a project.");
      return null;
    }
  }, [report]);

  const removeProject = useCallback(
    async (projectId: string) => {
      try {
        await ipc.projectRemove(projectId);
        setProjects((current) => current.filter((project) => project.id !== projectId));
        await reloadPages();
      } catch {
        report("The project couldn't be removed.");
      }
    },
    [reloadPages, report],
  );

  const toggleSidebar = useCallback(() => setSidebarOpen((open) => !open), []);

  const lock = useCallback(async () => {
    setLocking(true);
    try {
      // Never lock while an edit is unsaved: locking discards the editor.
      await saveAll();
    } catch {
      setLocking(false);
      report("Your latest changes couldn't be saved, so the vault is still open.");
      return;
    }
    try {
      await ipc.vaultLock();
    } catch {
      setLocking(false);
      report("The vault couldn't be locked. Try again.");
      return;
    }
    // Reloading discards every decrypted value held in the webview.
    window.location.reload();
  }, [report]);

  // Auto-lock: note the time of the last key press or pointer use, and lock
  // once it is further back than the chosen limit.
  const lastActivity = useRef(0);
  useEffect(() => {
    if (lockAfter === 0) return;
    const touch = () => {
      lastActivity.current = Date.now();
    };
    touch();
    const events = ["keydown", "pointerdown", "pointermove", "wheel"] as const;
    for (const name of events) window.addEventListener(name, touch, { passive: true, capture: true });
    const timer = window.setInterval(() => {
      if (shouldLock(lastActivity.current, Date.now(), lockAfter)) void lock();
    }, 15_000);
    return () => {
      for (const name of events) window.removeEventListener(name, touch, { capture: true });
      window.clearInterval(timer);
    };
  }, [lock, lockAfter]);

  // A window close that was stopped because saving failed: let the person choose.
  useEffect(() => {
    const onBlocked = () => setOverlay("close-blocked");
    window.addEventListener(CLOSE_BLOCKED, onBlocked);
    return () => window.removeEventListener(CLOSE_BLOCKED, onBlocked);
  }, []);

  // Folders dropped on the window are added as projects by the Rust side,
  // which then calls these.
  useEffect(() => {
    window.__horusDrag = setDragging;
    window.__horusDropped = (added) => {
      setDragging(false);
      if (added === 0) {
        report("Only folders can be dropped here. Drop a project folder to add it.");
        return;
      }
      setSection("projects");
      ipc.projectList().then(setProjects, () => report("The new project couldn't be shown. Lock and unlock the vault."));
    };
    return () => {
      delete window.__horusDrag;
      delete window.__horusDropped;
    };
  }, [report]);

  const applyTheme = useCallback(
    (origin: { x: number; y: number }) => {
      const next: Theme = theme === "dark" ? "light" : "dark";
      revealTheme(next, origin, () => {
        setTheme(next);
        setThemeState(next);
      });
    },
    [theme],
  );

  // The new theme spreads out from the button that was pressed.
  const switchTheme = (event: MouseEvent<HTMLButtonElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    applyTheme({ x: box.left + box.width / 2, y: box.top + box.height / 2 });
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && overlay) {
        setOverlay(null);
        return;
      }
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      const actions: Record<string, () => void> = {
        k: () => setOverlay((current) => (current === "palette" ? null : "palette")),
        p: () => setOverlay((current) => (current === "palette" ? null : "palette")),
        "/": () => setOverlay((current) => (current === "shortcuts" ? null : "shortcuts")),
        n: () => void newPage(),
        "\\": toggleSidebar,
        "1": () => setSection("life"),
        "2": () => setSection("projects"),
        "3": () => setSection("organizer"),
        "4": () => setSection("inbox"),
        "5": () => setSection("connector"),
      };
      const action = event.shiftKey ? (key === "l" ? () => void lock() : undefined) : actions[key];
      if (!action) return;
      event.preventDefault();
      action();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lock, newPage, overlay, toggleSidebar]);

  const paletteItems = useMemo<PaletteItem[]>(() => {
    const centre = { x: window.innerWidth / 2, y: window.innerHeight / 2 };
    const actions: PaletteItem[] = [
      { id: "new", group: "Actions", label: "New page", keys: "Ctrl N", run: () => void newPage() },
      { id: "life", group: "Actions", label: "Go to Life", keys: "Ctrl 1", run: () => setSection("life") },
      {
        id: "projects",
        group: "Actions",
        label: "Go to Projects",
        keys: "Ctrl 2",
        run: () => setSection("projects"),
      },
      {
        id: "organizer",
        group: "Actions",
        label: "Go to Organizer",
        keys: "Ctrl 3",
        run: () => setSection("organizer"),
      },
      {
        id: "inbox",
        group: "Actions",
        label: "Go to Inbox",
        keys: "Ctrl 4",
        run: () => setSection("inbox"),
      },
      {
        id: "connector",
        group: "Actions",
        label: "Go to Connector",
        keys: "Ctrl 5",
        run: () => setSection("connector"),
      },
      {
        id: "add-project",
        group: "Actions",
        label: "Add a project folder",
        run: () => {
          setSection("projects");
          void addProject();
        },
      },
      {
        id: "theme",
        group: "Actions",
        label: theme === "dark" ? "Switch to light theme" : "Switch to dark theme",
        run: () => applyTheme(centre),
      },
      { id: "sidebar", group: "Actions", label: "Show or hide the side panel", keys: "Ctrl \\", run: toggleSidebar },
      {
        id: "shortcuts",
        group: "Actions",
        label: "Keyboard shortcuts",
        keys: "Ctrl /",
        run: () => setOverlay("shortcuts"),
      },
      {
        id: "vault",
        group: "Actions",
        label: "Vault: passphrase, recovery key, auto-lock, backups",
        run: () => setOverlay("vault"),
      },
      { id: "lock", group: "Actions", label: "Lock vault", keys: "Ctrl Shift L", run: () => void lock() },
    ];
    const recent = [...pages]
      .sort((a, b) => b.updatedAt - a.updatedAt)
      .map<PaletteItem>((page) => ({
        id: page.id,
        group: "Pages",
        label: page.title || "Untitled",
        run: () => openPage(page.id),
      }));
    return [...recent, ...actions];
  }, [addProject, applyTheme, lock, newPage, openPage, pages, theme, toggleSidebar]);

  const workspace: Workspace = {
    pages,
    projects,
    loaded,
    selected,
    sidebarOpen,
    toggleSidebar,
    openPage,
    newPage,
    renamePage,
    pinPage,
    trashPage,
    reloadPages,
    addProject,
    removeProject,
    report,
  };

  const themeLabel = theme === "dark" ? "Switch to light theme" : "Switch to dark theme";

  return (
    <div className="shell" data-sidebar={sidebarOpen ? "open" : "closed"}>
      <nav className="ribbon" aria-label="Sections">
        <div className="ribbon-mark">
          <HorusMark variant="glyph" />
        </div>
        <button
          className="ribbon-btn"
          aria-current={section === "life" ? "true" : undefined}
          onClick={() => setSection("life")}
          title="Life (Ctrl+1)"
        >
          <Icon name="life" />
          <span className="sr-only">Life</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "projects" ? "true" : undefined}
          onClick={() => setSection("projects")}
          title="Projects (Ctrl+2)"
        >
          <Icon name="projects" />
          <span className="sr-only">Projects</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "organizer" ? "true" : undefined}
          onClick={() => setSection("organizer")}
          title="Organizer (Ctrl+3)"
        >
          <Icon name="organizer" />
          <span className="sr-only">Organizer</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "inbox" ? "true" : undefined}
          onClick={() => setSection("inbox")}
          title="Inbox (Ctrl+4)"
        >
          <Icon name="inbox" />
          {inboxUnread > 0 && (
            <span className="ribbon-badge" aria-hidden="true">
              {inboxUnread > 99 ? "99+" : inboxUnread}
            </span>
          )}
          <span className="sr-only">Inbox{inboxUnread > 0 ? `, ${inboxUnread} unread` : ""}</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "connector" ? "true" : undefined}
          onClick={() => setSection("connector")}
          title="Connector (Ctrl+5)"
        >
          <Icon name="terminal" />
          <span className="sr-only">Connector</span>
        </button>
        <div className="ribbon-spacer" />
        <button className="ribbon-btn" onClick={() => setOverlay("palette")} title="Search and commands (Ctrl+K)">
          <Icon name="search" />
          <span className="sr-only">Search and commands</span>
        </button>
        <button className="ribbon-btn" onClick={() => setOverlay("shortcuts")} title="Keyboard shortcuts (Ctrl+/)">
          <Icon name="keyboard" />
          <span className="sr-only">Keyboard shortcuts</span>
        </button>
        <button className="ribbon-btn" onClick={() => setOverlay("vault")} title="Vault: passphrase, recovery key, backups">
          <Icon name="shield" />
          <span className="sr-only">Vault settings</span>
        </button>
        <button className="ribbon-btn" onClick={switchTheme} title={themeLabel}>
          <Icon name={theme === "dark" ? "sun" : "moon"} />
          <span className="sr-only">{themeLabel}</span>
        </button>
        <button
          className="ribbon-btn ribbon-lock"
          onClick={() => void lock()}
          disabled={locking}
          title="Lock vault (Ctrl+Shift+L)"
        >
          <Icon name="lock" />
          <span className="sr-only">Lock vault</span>
        </button>
      </nav>

      {section === "life" ? (
        <LifeScreen workspace={workspace} />
      ) : section === "projects" ? (
        <ProjectsScreen workspace={workspace} />
      ) : section === "organizer" ? (
        <OrganizerScreen workspace={workspace} />
      ) : section === "inbox" ? (
        <InboxScreen workspace={workspace} />
      ) : (
        <ConnectorScreen workspace={workspace} />
      )}

      {overlay === "palette" && <CommandPalette items={paletteItems} onClose={() => setOverlay(null)} />}
      {overlay === "shortcuts" && <ShortcutSheet onClose={() => setOverlay(null)} />}
      {overlay === "vault" && <VaultPanel onClose={() => setOverlay(null)} onAutoLockChange={setLockAfter} />}
      {overlay === "close-blocked" && (
        <div className="overlay">
          <div className="sheet confirm" role="alertdialog" aria-label="Unsaved changes">
            <h2 className="confirm-title">Your latest changes aren't saved</h2>
            <p className="panel-text">
              Horus couldn't write them to the vault. If you close now, those changes are lost. Keeping the window
              open lets Horus try again.
            </p>
            <div className="confirm-actions">
              <button className="btn btn-primary" autoFocus onClick={() => setOverlay(null)}>
                Keep open
              </button>
              <button className="btn btn-quiet btn-danger" onClick={() => void ipc.appCloseReady(true)}>
                Close anyway
              </button>
            </div>
          </div>
        </div>
      )}

      {dragging && (
        <div className="dropzone" aria-hidden="true">
          <p>Drop a folder to add it as a project</p>
        </div>
      )}

      {mailNotice && (
        <button
          type="button"
          key={mailNotice.id}
          className="mail-notice"
          onClick={() => {
            setSection("inbox");
            setMailNotice(null);
          }}
        >
          <Icon name="inbox" />
          <span>
            {mailNotice.count === 1
              ? "1 new Gmail message"
              : `${mailNotice.count} new Gmail messages`}
          </span>
        </button>
      )}

      {toast && (
        <p key={toast.id} role="alert" className="toast">
          <Icon name="alert" />
          {toast.message}
        </p>
      )}

      {locking && (
        <div className="veil" role="status">
          <HorusMark state="closed" />
          <p>Locking your vault…</p>
        </div>
      )}
    </div>
  );
}
