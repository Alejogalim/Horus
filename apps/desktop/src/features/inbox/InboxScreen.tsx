import { useCallback, useEffect, useMemo, useState } from "react";
import { Icon } from "../../components/Icon";
import { CommandPalette, type PaletteItem } from "../../components/CommandPalette";
import { ipc, type InboxNote, type Page } from "../../lib/ipc";
import { filingTargets } from "./inboxModel";

const WAITING_REFRESH_MS = 5000;
const SHORT_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

interface Props {
  /** The pinned Inbox page; its notes are never shown in the page tree. */
  inboxPageId: string;
  pages: Page[];
  openPage: (pageId: string) => void;
  report: (message: string) => void;
  /** Called after a note is kept or discarded, so the sidebar count follows. */
  onChanged: () => void;
}

export function InboxScreen({ inboxPageId, pages, openPage, report, onChanged }: Props) {
  const [notes, setNotes] = useState<InboxNote[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  /** The note whose "Keep" picker is open. */
  const [picking, setPicking] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const waiting = await ipc.inboxList();
      setNotes(waiting);
      setError(null);
    } catch {
      setError("The Inbox couldn't be read.");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    const tick = () => {
      if (!cancelled) void load();
    };
    tick();
    const timer = window.setInterval(tick, WAITING_REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [load]);

  const keep = useCallback(
    async (note: InboxNote, parentId: string | null) => {
      setPicking(null);
      setBusy(note.page.id);
      try {
        await ipc.inboxKeep(note.page.id, parentId);
        const where = parentId
          ? (pages.find((page) => page.id === parentId)?.title || "Untitled")
          : "the top level";
        report(`Kept “${note.page.title || "Untitled"}” under ${where}.`);
        onChanged();
        await load();
      } catch {
        report("The note couldn't be filed. Try again.");
      } finally {
        setBusy(null);
      }
    },
    [load, onChanged, pages, report],
  );

  const discard = useCallback(
    async (note: InboxNote) => {
      setBusy(note.page.id);
      try {
        await ipc.inboxDiscard(note.page.id);
        report(`“${note.page.title || "Untitled"}” moved to the trash.`);
        onChanged();
        await load();
      } catch {
        report("The note couldn't be discarded.");
      } finally {
        setBusy(null);
      }
    },
    [load, onChanged, report],
  );

  // The page picker lists every page the note may be filed under: not the
  // Inbox itself, and not the note or anything inside it.
  const pickerItems = useMemo<PaletteItem[]>(() => {
    if (!picking) return [];
    return [
      {
        id: "top",
        group: "File under",
        label: "Top level (not inside any page)",
        run: () => {
          const note = notes.find((candidate) => candidate.page.id === picking);
          if (note) void keep(note, null);
        },
      },
      ...filingTargets(pages, inboxPageId, picking).map<PaletteItem>((page) => ({
        id: page.id,
        group: "Inside",
        label: page.title || "Untitled",
        run: () => {
          const note = notes.find((candidate) => candidate.page.id === picking);
          if (note) void keep(note, page.id);
        },
      })),
    ];
  }, [inboxPageId, keep, notes, pages, picking]);

  return (
    <article className="doc inbox">
      <header className="doc-head">
        <p className="doc-meta">
          <span>{notes.length === 0 ? "Nothing waiting" : `${notes.length} waiting`}</span>
        </p>
        <h1 className="doc-title">Inbox</h1>
        <p className="inbox-lead">
          Notes your apps wrote. Open one to read it, then keep it where it belongs or discard it.
        </p>
      </header>

      {error && (
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      )}

      {!error && loading && notes.length === 0 && (
        <div className="skeleton" role="status" aria-label="Reading the Inbox">
          <span />
          <span />
        </div>
      )}

      {!error && !loading && notes.length === 0 && (
        <p className="inbox-empty">Nothing waiting. Notes your apps write will appear here.</p>
      )}

      {notes.length > 0 && (
        <ul className="inbox-list">
          {notes.map((note) => (
            <li key={note.page.id} className="inbox-item">
              <button
                className="inbox-item-title"
                onClick={() => openPage(note.page.id)}
                title="Open this note"
              >
                {note.page.title || "Untitled"}
              </button>
              <p className="inbox-item-meta">
                <span className="origin-badge">from {note.originApp || "an app"}</span>
                {note.page.createdAt > 0 && (
                  <span className="inbox-date">{SHORT_DATE.format(new Date(note.page.createdAt))}</span>
                )}
              </p>
              <div className="inbox-item-actions">
                <button
                  className="btn btn-primary"
                  disabled={busy === note.page.id}
                  onClick={() => setPicking(note.page.id)}
                >
                  Keep
                </button>
                <button
                  className="btn btn-quiet"
                  disabled={busy === note.page.id}
                  onClick={() => void discard(note)}
                >
                  Discard
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}

      {picking && (
        <CommandPalette
          items={pickerItems}
          onClose={() => setPicking(null)}
          showAll
          placeholder="File this note under…"
        />
      )}
    </article>
  );
}
