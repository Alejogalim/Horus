import { useCallback, useEffect, useMemo, useState } from "react";
import { Icon } from "../../components/Icon";
import { CommandPalette, type PaletteItem } from "../../components/CommandPalette";
import {
  ipc,
  type InboxNote,
  type InboxSuggestion,
  type Page,
  type PendingTour,
} from "../../lib/ipc";
import { lineDiff } from "./diff";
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
  const [suggestions, setSuggestions] = useState<InboxSuggestion[]>([]);
  const [drafts, setDrafts] = useState<PendingTour[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyNote, setBusyNote] = useState<string | null>(null);
  const [busySuggestion, setBusySuggestion] = useState<string | null>(null);
  const [busyDraft, setBusyDraft] = useState<string | null>(null);
  /** The note whose "Keep" picker is open. */
  const [picking, setPicking] = useState<string | null>(null);
  /** The suggestion that needs a second look because its page changed. */
  const [confirming, setConfirming] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [waiting, proposals, tourDrafts] = await Promise.all([
        ipc.inboxList(),
        ipc.inboxSuggestions(),
        ipc.projectPendingTours(null),
      ]);
      setNotes(waiting);
      setSuggestions(proposals);
      setDrafts(tourDrafts);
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
      setBusyNote(note.page.id);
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
        setBusyNote(null);
      }
    },
    [load, onChanged, pages, report],
  );

  const discard = useCallback(
    async (note: InboxNote) => {
      setBusyNote(note.page.id);
      try {
        await ipc.inboxDiscard(note.page.id);
        report(`“${note.page.title || "Untitled"}” moved to the trash.`);
        onChanged();
        await load();
      } catch {
        report("The note couldn't be discarded.");
      } finally {
        setBusyNote(null);
      }
    },
    [load, onChanged, report],
  );

  const accept = useCallback(
    async (suggestion: InboxSuggestion, force = false) => {
      setBusySuggestion(suggestion.id);
      try {
        const outcome = await ipc.inboxAcceptSuggestion(suggestion.id, force);
        if (!outcome.applied) {
          // The page changed since it was read: ask before overwriting.
          setConfirming(suggestion.id);
          return;
        }
        setConfirming(null);
        report(`Accepted the edit to “${suggestion.targetTitle || "Untitled"}”.`);
        onChanged();
        await load();
      } catch {
        report("The suggested edit couldn't be applied.");
      } finally {
        setBusySuggestion(null);
      }
    },
    [load, onChanged, report],
  );

  const reject = useCallback(
    async (suggestion: InboxSuggestion) => {
      setBusySuggestion(suggestion.id);
      try {
        await ipc.inboxRejectSuggestion(suggestion.id);
        report("The suggested edit was rejected. The page is unchanged.");
        onChanged();
        await load();
      } catch {
        report("The suggested edit couldn't be rejected.");
      } finally {
        setBusySuggestion(null);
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

  const acceptDraft = useCallback(
    async (draft: PendingTour) => {
      setBusyDraft(draft.id);
      try {
        await ipc.projectAcceptTour(draft.id);
        report(`Accepted the tour “${draft.title}” for ${draft.projectName}.`);
        await load();
      } catch {
        report("That tour couldn't be accepted.");
      } finally {
        setBusyDraft(null);
      }
    },
    [load, report],
  );

  const rejectDraft = useCallback(
    async (draft: PendingTour) => {
      setBusyDraft(draft.id);
      try {
        await ipc.projectRejectTour(draft.id);
        report(`Rejected the draft tour “${draft.title}”.`);
        await load();
      } catch {
        report("That draft tour couldn't be rejected.");
      } finally {
        setBusyDraft(null);
      }
    },
    [load, report],
  );

  const waiting = notes.length + suggestions.length + drafts.length;

  return (
    <article className="doc inbox">
      <header className="doc-head">
        <p className="doc-meta">
          <span>{waiting === 0 ? "Nothing waiting" : `${waiting} waiting`}</span>
        </p>
        <h1 className="doc-title">Inbox</h1>
        <p className="inbox-lead">
          What your apps sent: new notes, proposed edits and drafted project tours. Nothing touches your pages or
          projects until you accept it.
        </p>
      </header>

      {error && (
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      )}

      {!error && loading && waiting === 0 && (
        <div className="skeleton" role="status" aria-label="Reading the Inbox">
          <span />
          <span />
        </div>
      )}

      {!error && !loading && waiting === 0 && (
        <p className="inbox-empty">Nothing waiting. Notes and edits your apps send will appear here.</p>
      )}

      {drafts.length > 0 && (
        <section className="inbox-section" aria-label="Tours waiting">
          <h2 className="inbox-section-title">Tours waiting</h2>
          <ul className="inbox-list">
            {drafts.map((draft) => (
              <li key={draft.id} className="inbox-item">
                <p className="inbox-item-title">
                  {draft.title}
                  <span className="inbox-item-project"> · {draft.projectName}</span>
                </p>
                <p className="inbox-item-meta">
                  <span className="origin-badge">drafted by {draft.originApp}</span>
                  <span className="inbox-date">
                    {draft.steps.length} {draft.steps.length === 1 ? "stop" : "stops"}
                  </span>
                </p>
                <ol className="tour-draft-steps">
                  {draft.steps.slice(0, 6).map((step, index) => (
                    <li key={index} className="tour-draft-step">
                      <code>{step.path}</code> — {step.note}
                    </li>
                  ))}
                  {draft.steps.length > 6 && <li className="inbox-none">and {draft.steps.length - 6} more</li>}
                </ol>
                <div className="inbox-item-actions">
                  <button
                    className="btn btn-primary"
                    disabled={busyDraft === draft.id}
                    onClick={() => void acceptDraft(draft)}
                  >
                    Accept
                  </button>
                  <button
                    className="btn btn-quiet"
                    disabled={busyDraft === draft.id}
                    onClick={() => void rejectDraft(draft)}
                  >
                    Reject
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}

      {suggestions.length > 0 && (
        <section className="inbox-section" aria-label="Suggested edits">
          <h2 className="inbox-section-title">Suggested edits</h2>
          <ul className="inbox-list">
            {suggestions.map((suggestion) => {
              const changed = suggestion.pageChanged || confirming === suggestion.id;
              return (
                <li key={suggestion.id} className="inbox-item">
                  <button
                    className="inbox-item-title"
                    onClick={() => openPage(suggestion.targetPageId)}
                    title="Open the page this edit is for"
                  >
                    {suggestion.targetTitle || "Untitled"}
                  </button>
                  <p className="inbox-item-meta">
                    <span className="origin-badge">from {suggestion.originApp || "an app"}</span>
                    {suggestion.createdAt > 0 && (
                      <span className="inbox-date">
                        {SHORT_DATE.format(new Date(suggestion.createdAt))}
                      </span>
                    )}
                  </p>
                  <ol className="diff" aria-label="Proposed changes">
                    {lineDiff(suggestion.base, suggestion.proposal).map((line, index) => (
                      <li key={index} className={`diff-line diff-${line.kind}`}>
                        <span className="diff-sign" aria-hidden="true">
                          {line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " "}
                        </span>
                        <span className="diff-text">{line.text || " "}</span>
                      </li>
                    ))}
                  </ol>
                  {changed && (
                    <p className="inbox-warning" role="alert">
                      <Icon name="alert" />
                      This page changed since the suggestion was made. Accepting replaces its body with the
                      proposal above.
                    </p>
                  )}
                  <div className="inbox-item-actions">
                    {confirming === suggestion.id ? (
                      <>
                        <button
                          className="btn btn-primary"
                          disabled={busySuggestion === suggestion.id}
                          onClick={() => void accept(suggestion, true)}
                        >
                          Accept anyway
                        </button>
                        <button className="btn btn-quiet" onClick={() => setConfirming(null)}>
                          Cancel
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          className="btn btn-primary"
                          disabled={busySuggestion === suggestion.id}
                          onClick={() =>
                            suggestion.pageChanged
                              ? setConfirming(suggestion.id)
                              : void accept(suggestion)
                          }
                        >
                          Accept
                        </button>
                        <button
                          className="btn btn-quiet"
                          disabled={busySuggestion === suggestion.id}
                          onClick={() => void reject(suggestion)}
                        >
                          Reject
                        </button>
                      </>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {notes.length > 0 && (
        <section className="inbox-section" aria-label="New notes">
          {suggestions.length > 0 && <h2 className="inbox-section-title">New notes</h2>}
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
                    disabled={busyNote === note.page.id}
                    onClick={() => setPicking(note.page.id)}
                  >
                    Keep
                  </button>
                  <button
                    className="btn btn-quiet"
                    disabled={busyNote === note.page.id}
                    onClick={() => void discard(note)}
                  >
                    Discard
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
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
