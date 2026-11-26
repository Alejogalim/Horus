import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { CommandPalette, type PaletteItem } from "../components/CommandPalette";
import { HorusMark } from "../components/HorusMark";
import { Icon } from "../components/Icon";
import { ShortcutSheet } from "../components/ShortcutSheet";
import { CollectionsScreen } from "../features/collections/CollectionsScreen";
import { ConnectorScreen } from "../features/connector/ConnectorScreen";
import { DocumentsScreen } from "../features/documents/DocumentsScreen";
import { IconPicker } from "../features/life/IconPicker";
import { LifeScreen } from "../features/life/LifeScreen";
import { QuickCapture } from "../features/life/QuickCapture";
import { TemplatesPanel } from "../features/life/TemplatesPanel";
import { TransferPanel } from "../features/life/TransferPanel";
import { MailScreen } from "../features/mail/MailScreen";
import { OrganizerScreen } from "../features/organizer/OrganizerScreen";
import { ProjectsScreen } from "../features/projects/ProjectsScreen";
import { sameProjects } from "../features/projects/graphModel";
import { ConnectedAppsPanel } from "../features/apps/ConnectedAppsPanel";
import { KeysScreen } from "../features/keys/KeysScreen";
import { VaultPanel } from "../features/vault/VaultPanel";
import {
  ipc,
  onDocumentsChanged,
  onInboxChanged,
  onInboxNew,
  onReminderDue,
  type DocumentItem,
  type Page,
  type Project,
} from "../lib/ipc";
import {
  EXPORT_PAGE,
  OPEN_DOCUMENT,
  OPEN_ORGANIZER,
  OPEN_PAGE,
  setDocumentTitles,
  setPageTitles,
  TEMPLATE_EVENT,
} from "../lib/pageTitles";
import { moveChoices, withDescendants } from "../lib/pageTree";
import { sectionVisible, type Section } from "../lib/sections";
import { CLOSE_BLOCKED, saveAll } from "../lib/saveRegistry";
import { currentTheme, setTheme, type Theme } from "../lib/theme";
import { revealTheme } from "../lib/transition";

export type { Section };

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
  /** Selects a collection entry and stays in Collections, even if it is brand new. */
  openEntryPage: (pageId: string) => void;
  /** Opens the Markdown dialog for this page and its subpages. */
  exportPage: (pageId: string) => void;
  newPage: (projectId?: string | null, parentId?: string | null) => Promise<void>;
  /** Opens the picker for choosing which page this one goes inside. */
  chooseParent: (pageId: string) => void;
  renamePage: (pageId: string, title: string) => void;
  pinPage: (pageId: string, pinned: boolean) => void;
  /** Places a page before a sibling, or last, inside a parent. */
  movePageOrdered: (pageId: string, parentId: string | null, beforeId: string | null) => void;
  /** Shows the page icon picker for this page. */
  chooseIcon: (pageId: string) => void;
  setIcon: (pageId: string, icon: string | null) => void;
  /** Opens the template picker; the new page goes inside `parentId`. */
  openTemplates: (parentId: string | null) => void;
  /** Mark a page Private, or clear it. Its subpages follow. */
  setPrivate: (pageId: string, isPrivate: boolean) => void;
  trashPage: (pageId: string) => Promise<void>;
  reloadPages: () => Promise<void>;
  addProject: () => Promise<Project | null>;
  removeProject: (projectId: string) => Promise<void>;
  /** Re-reads the project list, to notice a folder that moved on disk. */
  reloadProjects: () => Promise<void>;
  /** Shows a short message at the bottom of the window. */
  report: (message: string) => void;
  /** Pages that are Private themselves or under a Private page. */
  privateIds: ReadonlySet<string>;
}

/** Pinned first, then the fractional order within a level. */
function sortPages(pages: Page[]): Page[] {
  return [...pages].sort(
    (a, b) =>
      Number(b.pinned) - Number(a.pinned) ||
      (a.position < b.position ? -1 : a.position > b.position ? 1 : 0) ||
      (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
}

const TOAST_MS = 6000;
/** How often to look for newly edited pages while the vault is open. */
const SEMANTIC_POLL_MS = 30_000;

/** The device's own calendar day, not UTC's. */
function todayIso(): string {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

export function Shell() {
  const [section, setSection] = useState<Section>("life");
  const [pages, setPages] = useState<Page[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [loaded, setLoaded] = useState(false);
  /** True once the local embedding model is loaded, so "by meaning" can run. */
  const [semanticReady, setSemanticReady] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  /** The key open in the Keys section, if any. Never causes a reveal. */
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  /** The document open in Documents, if any. */
  const [selectedDocument, setSelectedDocument] = useState<string | null>(null);
  /** An event to focus in the Organizer, from a `[[event]]` link. */
  const [selectedEvent, setSelectedEvent] = useState<string | null>(null);
  /** Live documents, for Ctrl+K and for `[[document]]` links in pages. */
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [theme, setThemeState] = useState<Theme>(currentTheme);
  const [locking, setLocking] = useState(false);
  const [overlay, setOverlay] = useState<
    "palette" | "shortcuts" | "vault" | "apps" | "transfer" | "close-blocked" | "templates" | "capture" | null
  >(null);
  /** The parent a page made from a template goes inside (null is top level). */
  const [templateParent, setTemplateParent] = useState<string | null>(null);
  /** The page whose icon is being chosen. */
  const [iconPage, setIconPage] = useState<string | null>(null);
  /** Pages that are Private themselves or under a Private page, for the sidebar mark. */
  const [privateIds, setPrivateIds] = useState<ReadonlySet<string>>(new Set());
  const [dragging, setDragging] = useState(false);
  /** The page being moved, while the "move inside" picker is open. */
  const [moving, setMoving] = useState<string | null>(null);
  const [toast, setToast] = useState<{ message: string; id: number } | null>(null);
  const [mailNotice, setMailNotice] = useState<{ count: number; id: number } | null>(null);
  /** One schedule reminder or the on-start change summary, from the Rust loop. */
  const [reminderNotice, setReminderNotice] = useState<{ text: string; id: number } | null>(null);
  const [inboxUnread, setInboxUnread] = useState(0);
  /** The "Experimental connectors" switch, as last read from the vault. */
  const [experimental, setExperimental] = useState(false);

  const report = useCallback((message: string) => setToast({ message, id: Date.now() }), []);
  /** Stable so the vault panel does not re-read the model status every render. */
  const markSemanticReady = useCallback(() => setSemanticReady(true), []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const reloadPages = useCallback(async () => {
    setPages(await ipc.pageList());
  }, []);

  const reloadDocuments = useCallback(async () => {
    try {
      setDocuments(await ipc.documentAll());
    } catch {
      // A failed poll keeps the names links already resolve against.
    }
  }, []);

  // The listener fires from Rust, not from a render; a tick later keeps the
  // state write out of the effect body.
  useEffect(
    () =>
      onDocumentsChanged(() => {
        window.setTimeout(() => void reloadDocuments(), 0);
      }),
    [reloadDocuments],
  );

  useEffect(() => setDocumentTitles(documents), [documents]);

  useEffect(() => {
    ipc.experimentalGet().then(setExperimental, () => setExperimental(false));
  }, []);

  // Turning the switch off hides the Connector section; nothing may stay on a
  // section the ribbon no longer offers.
  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- leaving a hidden section is a reaction to the switch
    if (!sectionVisible(section, experimental)) setSection("life");
  }, [experimental, section]);

  useEffect(() => {
    Promise.all([ipc.pageList(), ipc.projectList(), ipc.documentAll()])
      .then(([loadedPages, loadedProjects, loadedDocuments]) => {
        setPages(loadedPages);
        setProjects(loadedProjects);
        setDocuments(loadedDocuments);
      })
      .catch(() => report("Your vault's contents couldn't be loaded. Lock it and unlock it again."))
      .finally(() => setLoaded(true));
  }, [report]);

  // Semantic search is optional: load a model that is already on disk (never
  // download here) and catch the index up in the background, one batch per
  // call so the vault lock is released in between.
  useEffect(() => {
    let cancelled = false;
    const catchUp = async () => {
      while (!cancelled) {
        try {
          let status = await ipc.semanticStatus();
          if (cancelled) return;
          if (status.downloaded && !status.ready) status = await ipc.semanticPrepare();
          if (cancelled) return;
          setSemanticReady(status.ready);
          while (status.ready && status.pendingPages > 0) {
            const batch = await ipc.semanticRefreshBatch();
            if (cancelled) return;
            status = batch.status;
            setSemanticReady(status.ready);
            if (batch.indexed === 0) break;
            await new Promise((resolve) => window.setTimeout(resolve, 30));
          }
          // Documents are a second source for search by meaning.
          while (status.ready && !cancelled) {
            const indexed = await ipc.documentEmbedBatch();
            if (cancelled || indexed === 0) break;
            await new Promise((resolve) => window.setTimeout(resolve, 30));
          }
        } catch {
          // No model, or the vault locked while we worked: semantic search is
          // simply off, and everything else in Horus keeps working.
        }
        // Edits during the session become searchable within this window,
        // without holding the vault lock between batches.
        await new Promise((resolve) => window.setTimeout(resolve, SEMANTIC_POLL_MS));
      }
    };
    void catchUp();
    return () => {
      cancelled = true;
    };
  }, []);

  const loadInboxUnread = useCallback(() => {
    ipc
      .mailUnreadTotal()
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

  // The Rust loop raises a reminder or the "while you were away" summary.
  // The notice replaces the previous one: the newest schedule news is the
  // one worth clicking, and the loop never floods (one emit per reminder).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void onReminderDue((event) => {
      setReminderNotice({ text: event.title, id: Date.now() });
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);

  // A reminder reads like "Chem test tomorrow", so it stays a little longer
  // than the mail badge before dismissing itself.
  useEffect(() => {
    if (!reminderNotice) return;
    const timer = window.setTimeout(() => setReminderNotice(null), 20_000);
    return () => window.clearTimeout(timer);
  }, [reminderNotice]);

  const openPage = useCallback(
    (pageId: string) => {
      // An entry opens under its collection; everything else is a Life page.
      const page = pages.find((candidate) => candidate.id === pageId);
      setSection(page?.collectionId ? "collections" : "life");
      setSelected(pageId);
    },
    [pages],
  );

  // A collection entry that was created a moment ago is not in `pages` yet, so
  // `openPage` would send it to Life. The Collections screen knows better.
  const openEntryPage = useCallback((pageId: string) => {
    setSection("collections");
    setSelected(pageId);
  }, []);

  const exportPage = useCallback((pageId: string) => {
    setSection("life");
    setSelected(pageId);
    setOverlay("transfer");
  }, []);

  /** Opens a key from Ctrl+K. It only opens the item; Reveal is a separate act. */
  const openKey = useCallback((keyId: string) => {
    setSection("keys");
    setSelectedKey(keyId);
  }, []);

  /** Opens a document from Ctrl+K or a `[[document]]` link in a page. */
  const openDocument = useCallback((documentId: string) => {
    setSection("documents");
    setSelectedDocument(documentId);
  }, []);

  /** Opens the Organizer at one event, from a `[[event]]` link in a page. */
  const openEvent = useCallback((eventId: string) => {
    setSection("organizer");
    setSelectedEvent(eventId);
  }, []);

  const newPage = useCallback(
    async (projectId: string | null = null, parentId: string | null = null) => {
      try {
        const page = await ipc.pageCreate("", projectId, parentId);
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

  const setPrivate = useCallback(
    (pageId: string, isPrivate: boolean) => {
      setPages((current) =>
        current.map((page) => (page.id === pageId ? { ...page, private: isPrivate } : page)),
      );
      ipc.pageSetPrivate(pageId, isPrivate).catch(() => {
        report(isPrivate ? "The page couldn't be marked Private." : "The Private mark couldn't be removed.");
        void reloadPages();
      });
    },
    [reloadPages, report],
  );

  const trashPage = useCallback(
    async (pageId: string) => {
      try {
        // An open editor must finish saving before its page goes to the trash.
        // Subpages go to the trash with their parent, so the check is for both.
        const gone = withDescendants(pages, pageId);
        if (selected && gone.has(selected)) {
          await saveAll();
          setSelected(null);
        }
        await ipc.pageTrash(pageId);
        setPages((current) => current.filter((page) => !gone.has(page.id)));
      } catch (error) {
        const reason = error instanceof Error ? error.message : (error as { message?: string })?.message;
        report(`The page couldn't be moved to the trash.${reason ? ` ${reason}` : ""}`);
      }
    },
    [pages, report, selected],
  );

  const movePage = useCallback(
    (pageId: string, parentId: string | null) => {
      setPages((current) => current.map((page) => (page.id === pageId ? { ...page, parentId } : page)));
      ipc.pageMove(pageId, parentId).then(
        () => reloadPages(),
        () => {
          report("The page couldn't be moved.");
          void reloadPages();
        },
      );
    },
    [reloadPages, report],
  );

  const movePageOrdered = useCallback(
    (pageId: string, parentId: string | null, beforeId: string | null) => {
      setPages((current) => current.map((page) => (page.id === pageId ? { ...page, parentId } : page)));
      ipc.pageMoveOrdered(pageId, parentId, beforeId).then(
        () => reloadPages(),
        () => {
          report("The page couldn't be moved there.");
          void reloadPages();
        },
      );
    },
    [reloadPages, report],
  );

  const setIcon = useCallback(
    (pageId: string, icon: string | null) => {
      setPages((current) => current.map((page) => (page.id === pageId ? { ...page, icon } : page)));
      ipc.pageSetIcon(pageId, icon).catch(() => {
        report("The page icon couldn't be saved.");
        void reloadPages();
      });
    },
    [reloadPages, report],
  );

  const chooseIcon = useCallback((pageId: string) => setIconPage(pageId), []);

  const openTemplates = useCallback((parentId: string | null) => {
    setTemplateParent(parentId);
    setOverlay("templates");
  }, []);

  /** Ctrl+D: today's Journal entry, created on the first press of the day. */
  const openDailyNote = useCallback(async () => {
    try {
      const page = await ipc.dailyNote(todayIso());
      await reloadPages();
      openPage(page.id);
    } catch {
      report("Today's Journal entry couldn't be opened.");
    }
  }, [openPage, reloadPages, report]);

  // Page links inside the editor read titles from here and ask to open pages.
  useEffect(() => setPageTitles(pages), [pages]);
  useEffect(() => {
    const onOpen = (event: Event) => openPage((event as CustomEvent<string>).detail);
    window.addEventListener(OPEN_PAGE, onOpen);
    return () => window.removeEventListener(OPEN_PAGE, onOpen);
  }, [openPage]);

  useEffect(() => {
    const onOpen = (event: Event) => openDocument((event as CustomEvent<string>).detail);
    window.addEventListener(OPEN_DOCUMENT, onOpen);
    return () => window.removeEventListener(OPEN_DOCUMENT, onOpen);
  }, [openDocument]);

  useEffect(() => {
    const onOpen = (event: Event) => openEvent((event as CustomEvent<string>).detail);
    window.addEventListener(OPEN_ORGANIZER, onOpen);
    return () => window.removeEventListener(OPEN_ORGANIZER, onOpen);
  }, [openEvent]);

  // The editor's slash menu asks for the template picker.
  useEffect(() => {
    const onTemplate = (event: Event) => {
      const detail = (event as CustomEvent<string | null>).detail;
      openTemplates(detail ?? null);
    };
    window.addEventListener(TEMPLATE_EVENT, onTemplate);
    return () => window.removeEventListener(TEMPLATE_EVENT, onTemplate);
  }, [openTemplates]);

  const reloadProjects = useCallback(async () => {
    try {
      const loadedProjects = await ipc.projectList();
      // Kept identical when nothing changed, so the graph does not re-layout.
      setProjects((current) => (sameProjects(current, loadedProjects) ? current : loadedProjects));
    } catch {
      // A failed poll keeps the list that is already on screen.
    }
  }, []);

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

  // The idle timer lives in Rust. The webview only says "the person is here",
  // throttled to once every few seconds; a reload cannot reset the backend's
  // clock, and requests from paired apps never send a ping.
  const pingedAt = useRef(0);
  useEffect(() => {
    const PING_MS = 4_000;
    const ping = () => {
      const now = Date.now();
      if (now - pingedAt.current < PING_MS) return;
      pingedAt.current = now;
      void ipc.hardeningActivityPing().catch(() => undefined);
    };
    ping();
    const events = ["keydown", "pointerdown", "pointermove", "wheel", "focus"] as const;
    for (const name of events) window.addEventListener(name, ping, { passive: true, capture: true });
    return () => {
      for (const name of events) window.removeEventListener(name, ping, { capture: true });
    };
  }, []);

  // A window close that was stopped because saving failed: let the person choose.
  useEffect(() => {
    const onBlocked = () => setOverlay("close-blocked");
    window.addEventListener(CLOSE_BLOCKED, onBlocked);
    return () => window.removeEventListener(CLOSE_BLOCKED, onBlocked);
  }, []);

  // Folders dropped on the window are added as projects by the Rust side,
  // which then calls these. A picture dropped with no page open has no editor
  // to go to, so the fallback says where it can go instead of losing it.
  // (An open editor overrides `__horusDropImage` while it is mounted.)
  useEffect(() => {
    window.__horusDrag = setDragging;
    window.__horusDropped = (added) => {
      setDragging(false);
      if (added === 0) {
        report("Drop a project folder to add it, or a picture into an open page.");
        return;
      }
      setSection("projects");
      ipc.projectList().then(setProjects, () => report("The new project couldn't be shown. Lock and unlock the vault."));
    };
    // Only the fallback: an editor that is already open keeps its own handler
    // (its effect runs before this one) and restores this on unmount.
    if (!window.__horusDropImage) {
      window.__horusDropImage = () => report("Open a page to drop a picture into it.");
    }
    return () => {
      delete window.__horusDrag;
      delete window.__horusDropped;
      delete window.__horusDropImage;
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
      if (event.key === "Escape" && (overlay || moving || iconPage)) {
        // Only the top layer closes; the move picker is drawn above the rest.
        if (iconPage) setIconPage(null);
        else if (moving) setMoving(null);
        else setOverlay(null);
        return;
      }
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      const actions: Record<string, () => void> = {
        k: () => setOverlay((current) => (current === "palette" ? null : "palette")),
        "/": () => setOverlay((current) => (current === "shortcuts" ? null : "shortcuts")),
        n: () => void newPage(),
        d: () => void openDailyNote(),
        "\\": toggleSidebar,
        "1": () => setSection("life"),
        "2": () => setSection("projects"),
        "3": () => setSection("collections"),
        "4": () => setSection("keys"),
        "5": () => setSection("documents"),
        "6": () => setSection("organizer"),
        "7": () => setSection("mail"),
      };
      const shifted: Record<string, () => void> = {
        l: () => void lock(),
        e: () => window.dispatchEvent(new Event(EXPORT_PAGE)),
        " ": () => setOverlay("capture"),
      };
      const action = event.shiftKey ? shifted[key] : actions[key];
      if (!action) return;
      event.preventDefault();
      action();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [iconPage, lock, moving, newPage, openDailyNote, overlay, toggleSidebar]);

  // Every overlay is a dialog. While one is open, Tab stays inside the topmost
  // one, and closing it puts focus back on whatever opened it.
  const layer = overlay ?? (iconPage ? "icon" : moving ? "move" : null);
  /** The last thing focused outside a dialog: where closing one goes back to. */
  const opener = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const remember = (event: FocusEvent) => {
      const target = event.target;
      if (target instanceof HTMLElement && !target.closest('[role="dialog"], [role="alertdialog"]')) {
        opener.current = target;
      }
    };
    document.addEventListener("focusin", remember);
    return () => document.removeEventListener("focusin", remember);
  }, []);
  useEffect(() => {
    if (!layer) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Tab") return;
      const dialogs = document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]');
      const dialog = dialogs[dialogs.length - 1];
      if (!dialog) return;
      const focusable = [
        ...dialog.querySelectorAll<HTMLElement>(
          'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      ].filter((element) => element.offsetParent !== null);
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (!first || !last) return;
      const current = document.activeElement;
      if (!dialog.contains(current)) {
        event.preventDefault();
        first.focus();
      } else if (event.shiftKey && current === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && current === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, [layer]);
  // Focus returns to the opener only when the last overlay closes. Going from
  // one overlay to another (palette to move picker) must keep the new one focused.
  const hadLayer = useRef(false);
  useEffect(() => {
    if (hadLayer.current && !layer) {
      const back = opener.current;
      if (back?.isConnected) back.focus();
    }
    hadLayer.current = layer !== null;
  }, [layer]);

  const paletteItems = useMemo<PaletteItem[]>(() => {
    const centre = { x: window.innerWidth / 2, y: window.innerHeight / 2 };
    const actions: PaletteItem[] = [
      { id: "new", group: "Actions", label: "New page", keys: "Ctrl N", run: () => void newPage() },
      {
        id: "daily-note",
        group: "Actions",
        label: "Today's Journal entry",
        keys: "Ctrl D",
        run: () => void openDailyNote(),
      },
      {
        id: "quick-capture",
        group: "Actions",
        label: "Quick capture into the Inbox",
        keys: "Ctrl Shift Space",
        run: () => setOverlay("capture"),
      },
      { id: "life", group: "Actions", label: "Go to Life", keys: "Ctrl 1", run: () => setSection("life") },
      {
        id: "projects",
        group: "Actions",
        label: "Go to Projects",
        keys: "Ctrl 2",
        run: () => setSection("projects"),
      },
      {
        id: "collections",
        group: "Actions",
        label: "Go to Collections",
        keys: "Ctrl 3",
        run: () => setSection("collections"),
      },
      {
        id: "keys",
        group: "Actions",
        label: "Go to Keys",
        keys: "Ctrl 4",
        run: () => setSection("keys"),
      },
      {
        id: "documents",
        group: "Actions",
        label: "Go to Documents",
        keys: "Ctrl 5",
        run: () => setSection("documents"),
      },
      {
        id: "organizer",
        group: "Actions",
        label: "Go to Organizer",
        keys: "Ctrl 6",
        run: () => setSection("organizer"),
      },
      {
        id: "mail",
        group: "Actions",
        label: "Go to Mail",
        keys: "Ctrl 7",
        run: () => setSection("mail"),
      },
      ...(sectionVisible("connector", experimental)
        ? [
            {
              id: "connector",
              group: "Actions",
              label: "Go to Connector",
              run: () => setSection("connector"),
            },
          ]
        : []),
      {
        id: "new-from-template",
        group: "Actions",
        label: "New page from template",
        run: () => openTemplates(null),
      },
      {
        id: "export-all",
        group: "Actions",
        label: "Export everything as Markdown",
        run: () => setOverlay("transfer"),
      },
      {
        id: "import-markdown",
        group: "Actions",
        label: "Import a folder of Markdown",
        run: () => setOverlay("transfer"),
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
      ...(section === "life" && selected
        ? (() => {
            const moves = moveChoices(pages, selected);
            const moveActions: PaletteItem[] = (
              [
                ["up", "Move this page up", moves.up],
                ["down", "Move this page down", moves.down],
                ["indent", "Nest this page under the one above", moves.indent],
                ["outdent", "Move this page out of its parent", moves.outdent],
              ] as const
            ).flatMap(([id, label, plan]) =>
              plan
                ? [
                    {
                      id: `move-${id}`,
                      group: "Arrange",
                      label,
                      run: () => movePageOrdered(selected, plan.parentId, plan.beforeId),
                    },
                  ]
                : [],
            );
            return [
              {
                id: "export",
                group: "Actions",
                label: "Export this page as Markdown",
                keys: "Ctrl Shift E",
                run: () => window.dispatchEvent(new Event(EXPORT_PAGE)),
              },
              {
                id: "export-page-tree",
                group: "Actions",
                label: "Export this page and its subpages as Markdown",
                run: () => setOverlay("transfer"),
              },
              {
                id: "subpage",
                group: "Actions",
                label: "New page inside this one",
                run: () => void newPage(null, selected),
              },
              { id: "move", group: "Actions", label: "Move this page inside another", run: () => setMoving(selected) },
              {
                id: "icon",
                group: "Arrange",
                label: "Choose a page icon",
                run: () => chooseIcon(selected),
              },
              {
                id: "save-template",
                group: "Arrange",
                label: "Save this page as a template",
                run: () => openTemplates(selected),
              },
              ...moveActions,
            ];
          })()
        : []),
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
      {
        id: "apps",
        group: "Actions",
        label: "Connected apps: what other apps may read",
        run: () => setOverlay("apps"),
      },
      { id: "lock", group: "Actions", label: "Lock vault", keys: "Ctrl Shift L", run: () => void lock() },
    ];
    const recent = [...pages]
      .sort((a, b) => b.updatedAt - a.updatedAt)
      .map<PaletteItem>((page) => ({
        id: page.id,
        group: "Pages",
        label: page.title || "Untitled",
        icon: page.icon,
        run: () => openPage(page.id),
      }));
    return [...recent, ...actions];
  }, [
    addProject,
    applyTheme,
    chooseIcon,
    experimental,
    lock,
    movePageOrdered,
    newPage,
    openDailyNote,
    openPage,
    openTemplates,
    pages,
    section,
    selected,
    theme,
    toggleSidebar,
  ]);

  const moveItems = useMemo<PaletteItem[]>(() => {
    if (!moving) return [];
    const blocked = withDescendants(pages, moving);
    const choices = moveChoices(pages, moving);
    const arrange: PaletteItem[] = (
      [
        ["up", "Move up one place", choices.up],
        ["down", "Move down one place", choices.down],
        ["indent", "Nest under the page above", choices.indent],
        ["outdent", "Move out of its parent", choices.outdent],
      ] as const
    ).flatMap(([id, label, plan]) =>
      plan
        ? [
            {
              id: `arrange-${id}`,
              group: "Arrange",
              label,
              run: () => movePageOrdered(moving, plan.parentId, plan.beforeId),
            },
          ]
        : [],
    );
    return [
      ...arrange,
      { id: "top", group: "Move to", label: "Top level (not inside any page)", run: () => movePage(moving, null) },
      ...pages
        .filter((page) => !blocked.has(page.id))
        .map<PaletteItem>((page) => ({
          id: page.id,
          group: "Inside",
          label: page.title || "Untitled",
          run: () => movePage(moving, page.id),
        })),
    ];
  }, [movePage, movePageOrdered, moving, pages]);

  // One object for both screens; it only changes when something in it does, so
  // a toast or an overlay does not re-render them.
  const workspace = useMemo<Workspace>(
    () => ({
      pages,
      projects,
      loaded,
      selected,
      sidebarOpen,
      toggleSidebar,
      openPage,
      openEntryPage,
      exportPage,
      newPage,
      chooseParent: setMoving,
      renamePage,
      pinPage,
      movePageOrdered,
      chooseIcon,
      setIcon,
      openTemplates,
      setPrivate,
      trashPage,
      reloadPages,
      addProject,
      removeProject,
      reloadProjects,
      report,
      privateIds,
    }),
    [
      addProject,
      chooseIcon,
      exportPage,
      loaded,
      movePageOrdered,
      newPage,
      openPage,
      openEntryPage,
      openTemplates,
      pages,
      setIcon,
      pinPage,
      projects,
      reloadPages,
      reloadProjects,
      privateIds,
      removeProject,
      renamePage,
      report,
      selected,
      setPrivate,
      sidebarOpen,
      toggleSidebar,
      trashPage,
    ],
  );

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
          aria-current={section === "collections" ? "true" : undefined}
          onClick={() => setSection("collections")}
          title="Collections (Ctrl+3)"
        >
          <Icon name="collections" />
          <span className="sr-only">Collections</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "keys" ? "true" : undefined}
          onClick={() => setSection("keys")}
          title="Keys (Ctrl+4)"
        >
          <Icon name="keys" />
          <span className="sr-only">Keys</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "documents" ? "true" : undefined}
          onClick={() => setSection("documents")}
          title="Documents (Ctrl+5)"
        >
          <Icon name="documents" />
          <span className="sr-only">Documents</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "organizer" ? "true" : undefined}
          onClick={() => setSection("organizer")}
          title="Organizer (Ctrl+6)"
        >
          <Icon name="organizer" />
          <span className="sr-only">Organizer</span>
        </button>
        <button
          className="ribbon-btn"
          aria-current={section === "mail" ? "true" : undefined}
          onClick={() => setSection("mail")}
          title="Mail (Ctrl+7)"
        >
          <Icon name="inbox" />
          {inboxUnread > 0 && (
            <span className="ribbon-badge" aria-hidden="true">
              {inboxUnread > 99 ? "99+" : inboxUnread}
            </span>
          )}
          <span className="sr-only">Mail{inboxUnread > 0 ? `, ${inboxUnread} unread` : ""}</span>
        </button>
        {sectionVisible("connector", experimental) && (
          <button
            className="ribbon-btn"
            aria-current={section === "connector" ? "true" : undefined}
            onClick={() => setSection("connector")}
            title="Connector"
          >
            <Icon name="terminal" />
            <span className="sr-only">Connector</span>
          </button>
        )}
        <div className="ribbon-spacer" />
        <button className="ribbon-btn" onClick={() => setOverlay("palette")} title="Search and commands (Ctrl+K)">
          <Icon name="search" />
          <span className="sr-only">Search and commands</span>
        </button>
        <button className="ribbon-btn" onClick={() => setOverlay("shortcuts")} title="Keyboard shortcuts (Ctrl+/)">
          <Icon name="keyboard" />
          <span className="sr-only">Keyboard shortcuts</span>
        </button>
        <button className="ribbon-btn" onClick={() => setOverlay("apps")} title="Connected apps: what other apps may read">
          <Icon name="apps" />
          <span className="sr-only">Connected apps</span>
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
      ) : section === "collections" ? (
        <CollectionsScreen workspace={workspace} />
      ) : section === "keys" ? (
        <KeysScreen
          selectedKeyId={selectedKey}
          onSelectKey={setSelectedKey}
          sidebarOpen={sidebarOpen}
          toggleSidebar={toggleSidebar}
          onReport={report}
        />
      ) : section === "documents" ? (
        <DocumentsScreen
          selectedId={selectedDocument}
          onSelect={setSelectedDocument}
          sidebarOpen={sidebarOpen}
          toggleSidebar={toggleSidebar}
          onReport={report}
        />
      ) : section === "organizer" ? (
        <OrganizerScreen
          workspace={workspace}
          connectorsEnabled={experimental}
          focusEvent={selectedEvent}
          onFocusEvent={setSelectedEvent}
        />
      ) : section === "mail" ? (
        <MailScreen workspace={workspace} connectorsEnabled={experimental} />
      ) : (
        <ConnectorScreen workspace={workspace} />
      )}

      {overlay === "palette" && (
        <CommandPalette
          items={paletteItems}
          onClose={() => setOverlay(null)}
          search={ipc.search}
          semanticSearch={semanticReady ? ipc.semanticSearch : undefined}
          keySearch={ipc.keySearch}
          documentSearch={ipc.documentSearch}
          documentSemanticSearch={semanticReady ? ipc.documentSemanticSearch : undefined}
          onOpenPage={openPage}
          onOpenKey={openKey}
          onOpenDocument={openDocument}
        />
      )}
      {moving && (
        <CommandPalette
          items={moveItems}
          onClose={() => setMoving(null)}
          showAll
          placeholder={`Move “${pages.find((page) => page.id === moving)?.title || "Untitled"}” inside…`}
        />
      )}
      {overlay === "shortcuts" && <ShortcutSheet onClose={() => setOverlay(null)} />}
      {overlay === "transfer" && (
        <TransferPanel
          page={pages.find((page) => page.id === selected) ?? null}
          onClose={() => setOverlay(null)}
          onReport={report}
          onImported={openPage}
        />
      )}
      {overlay === "capture" && (
        <QuickCapture onClose={() => setOverlay(null)} onSaved={() => void reloadPages()} />
      )}
      {overlay === "templates" && (
        <TemplatesPanel
          parentId={templateParent}
          selected={pages.find((page) => page.id === selected) ?? null}
          onClose={() => setOverlay(null)}
          onReport={report}
          onCreated={(created) => {
            setPages((current) => sortPages([...current, created]));
            void reloadPages().then(() => openPage(created.id));
          }}
        />
      )}
      {iconPage && (
        <IconPicker
          value={pages.find((page) => page.id === iconPage)?.icon ?? null}
          onPick={(icon) => setIcon(iconPage, icon)}
          onClose={() => setIconPage(null)}
        />
      )}
      {overlay === "vault" && (
        <VaultPanel
          onClose={() => setOverlay(null)}
          onSemanticReady={markSemanticReady}
          connectorsEnabled={experimental}
          onConnectorsEnabledChange={setExperimental}
        />
      )}
      {overlay === "apps" && (
        <ConnectedAppsPanel
          onClose={() => setOverlay(null)}
          pages={pages}
          onReport={report}
          onPrivateChange={setPrivateIds}
        />
      )}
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

      {reminderNotice && (
        <button
          type="button"
          key={reminderNotice.id}
          className="reminder-notice"
          onClick={() => {
            setSection("organizer");
            setReminderNotice(null);
          }}
        >
          <Icon name="organizer" />
          <span>{reminderNotice.text}</span>
        </button>
      )}

      {mailNotice && (
        <button
          type="button"
          key={mailNotice.id}
          className="mail-notice"
          onClick={() => {
            setSection("mail");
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
