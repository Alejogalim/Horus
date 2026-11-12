import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
} from "react";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { ipc, type Page } from "../../lib/ipc";
import { saveAll } from "../../lib/saveRegistry";
import { currentTheme, setTheme, type Theme } from "../../lib/theme";
import { revealTheme } from "../../lib/transition";
import type { SaveState } from "./PageEditor";
// The editor (Tiptap, ProseMirror, Yjs) is the heaviest part; load it on demand.
const PageEditor = lazy(() => import("./PageEditor").then((m) => ({ default: m.PageEditor })));

const TITLE_MAX = 200;

const SHORT_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

const SAVE_LABEL: Record<SaveState, string> = {
  idle: "",
  pending: "saving",
  saving: "saving",
  saved: "saved",
  error: "not saved",
};

function EditorSkeleton() {
  return (
    <div className="skeleton" role="status" aria-label="Opening page">
      <span />
      <span />
      <span />
    </div>
  );
}

export function LifeScreen() {
  const [pages, setPages] = useState<Page[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<SaveState>("idle");
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [theme, setThemeState] = useState<Theme>(currentTheme);
  const [locking, setLocking] = useState(false);

  useEffect(() => {
    ipc
      .pageList()
      .then(setPages)
      .catch(() => setError("Your pages couldn't be loaded. Lock the vault and unlock it again."))
      .finally(() => setLoaded(true));
  }, []);

  const select = (id: string) => {
    if (id === selected) return;
    setSaveState("idle");
    setSelected(id);
  };

  const startDraft = useCallback(() => {
    setSidebarOpen(true);
    setDraft((current) => current ?? "");
  }, []);

  const commitDraft = async () => {
    if (draft === null) return;
    const title = draft.trim() || "Untitled";
    setDraft(null);
    try {
      const page = await ipc.pageCreate(title);
      setPages((current) => [...current, page]);
      setSaveState("idle");
      setSelected(page.id);
    } catch {
      setError("The page couldn't be created. Try again.");
    }
  };

  const lock = async () => {
    setLocking(true);
    try {
      // Never lock while an edit is unsaved: locking discards the editor.
      await saveAll();
    } catch {
      setLocking(false);
      setError("Your latest changes couldn't be saved, so the vault is still open.");
      return;
    }
    try {
      await ipc.vaultLock();
    } catch {
      setLocking(false);
      setError("The vault couldn't be locked. Try again.");
      return;
    }
    // Reloading discards every decrypted value held in the webview.
    window.location.reload();
  };

  // The new theme spreads out from the button that was pressed.
  const switchTheme = (event: MouseEvent<HTMLButtonElement>) => {
    const next: Theme = theme === "dark" ? "light" : "dark";
    const box = event.currentTarget.getBoundingClientRect();
    revealTheme(next, { x: box.left + box.width / 2, y: box.top + box.height / 2 }, () => {
      setTheme(next);
      setThemeState(next);
    });
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      if (event.key === "n") {
        event.preventDefault();
        startDraft();
      } else if (event.key === "\\") {
        event.preventDefault();
        setSidebarOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [startDraft]);

  // The selection marker is one element that slides to the selected row.
  const listRef = useRef<HTMLUListElement>(null);
  const pillRef = useRef<HTMLSpanElement>(null);
  const pillPlaced = useRef(false);
  useLayoutEffect(() => {
    const pill = pillRef.current;
    const row = listRef.current?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!pill) return;
    if (!row) {
      pill.style.opacity = "0";
      pillPlaced.current = false;
      return;
    }
    const item = row.parentElement ?? row;
    // First placement appears in place; later ones slide.
    if (!pillPlaced.current) pill.style.transition = "none";
    pill.style.transform = `translateY(${item.offsetTop}px)`;
    pill.style.height = `${item.offsetHeight}px`;
    pill.style.opacity = "1";
    if (!pillPlaced.current) {
      void pill.offsetHeight;
      pill.style.transition = "";
      pillPlaced.current = true;
    }
  }, [selected, pages.length]);

  const page = pages.find((candidate) => candidate.id === selected) ?? null;

  return (
    <div className="shell" data-sidebar={sidebarOpen ? "open" : "closed"}>
      <nav className="ribbon" aria-label="Sections">
        <div className="ribbon-mark">
          <HorusMark variant="glyph" />
        </div>
        <button className="ribbon-btn" aria-current="true" title="Life">
          <Icon name="life" />
          <span className="sr-only">Life</span>
        </button>
        <button className="ribbon-btn" disabled title="Projects (not built yet)">
          <Icon name="projects" />
          <span className="sr-only">Projects, not built yet</span>
        </button>
        <button className="ribbon-btn" disabled title="Organizer (not built yet)">
          <Icon name="organizer" />
          <span className="sr-only">Organizer, not built yet</span>
        </button>
        <div className="ribbon-spacer" />
        <button
          className="ribbon-btn"
          onClick={switchTheme}
          title={theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
        >
          <Icon name={theme === "dark" ? "sun" : "moon"} />
          <span className="sr-only">
            {theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
          </span>
        </button>
        <button className="ribbon-btn ribbon-lock" onClick={lock} disabled={locking} title="Lock vault">
          <Icon name="lock" />
          <span className="sr-only">Lock vault</span>
        </button>
      </nav>

      <aside className="sidebar" aria-label="Pages" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Life</h2>
            {loaded && (
              <span className="sidebar-count">
                {pages.length}
              </span>
            )}
          </header>
          <button className="btn btn-primary btn-wide" onClick={startDraft}>
            <Icon name="plus" />
            New page
          </button>
          {error && (
            <p role="alert" className="notice">
              <Icon name="alert" />
              {error}
            </p>
          )}
          <ul className="pages" ref={listRef}>
            <li className="page-pill" aria-hidden="true">
              <span ref={pillRef} />
            </li>
            {pages.map((item) => (
              <li key={item.id} className="pages-item">
                <button
                  onClick={() => select(item.id)}
                  aria-current={item.id === selected ? "page" : undefined}
                  className="page-row"
                >
                  <span className="page-name">{item.title || "Untitled"}</span>
                  {item.updatedAt > 0 && (
                    <span className="page-date">{SHORT_DATE.format(new Date(item.updatedAt))}</span>
                  )}
                </button>
              </li>
            ))}
            {draft !== null && (
              <li className="pages-item pages-draft">
                <input
                  className="draft-input"
                  autoFocus
                  value={draft}
                  maxLength={TITLE_MAX}
                  placeholder="Name this page"
                  aria-label="Name of the new page"
                  onChange={(event) => setDraft(event.target.value)}
                  onBlur={() => (draft.trim() ? void commitDraft() : setDraft(null))}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") void commitDraft();
                    if (event.key === "Escape") setDraft(null);
                  }}
                />
              </li>
            )}
          </ul>
          {loaded && pages.length === 0 && draft === null && (
            <p className="sidebar-empty">No pages yet. Your first one starts with a name.</p>
          )}
        </div>
      </aside>

      <main className="stage">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={() => setSidebarOpen((open) => !open)}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide pages (Ctrl+\\)" : "Show pages (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide pages" : "Show pages"}</span>
          </button>
          <p className="crumbs">
            <span>life</span>
            {page && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{page.title || "Untitled"}</span>
              </>
            )}
          </p>
          <p className="save" data-state={saveState} role="status">
            {saveState !== "idle" && <span className="save-dot" />}
            {SAVE_LABEL[saveState]}
          </p>
        </header>

        <div className="stage-scroll">
          {page ? (
            <Suspense fallback={<EditorSkeleton />}>
              <PageEditor key={page.id} page={page} onSaveState={setSaveState} />
            </Suspense>
          ) : (
            <div className="blank">
              <HorusMark />
              <h1 className="blank-title">
                {pages.length === 0 ? "Start your first page" : "Pick up where you left off"}
              </h1>
              <p className="blank-text">
                {pages.length === 0
                  ? "Notes, plans, anything you want to keep. It is encrypted before it touches the disk."
                  : "Choose a page from the list, or start a new one."}
              </p>
              <button className="btn btn-primary" onClick={startDraft}>
                <Icon name="plus" />
                New page
              </button>
              <p className="blank-keys">
                <kbd>Ctrl</kbd>
                <kbd>N</kbd> new page
                <kbd>Ctrl</kbd>
                <kbd>\</kbd> hide the list
              </p>
            </div>
          )}
        </div>
      </main>

      {locking && (
        <div className="veil" role="status">
          <HorusMark state="closed" />
          <p>Locking your vault…</p>
        </div>
      )}
    </div>
  );
}
