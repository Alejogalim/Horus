import { useCallback, useEffect, useMemo, useState, type SubmitEventHandler } from "react";
import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type AccessLogEntry,
  type ConnectedApp,
  type DoorStatus,
  type PairedApp,
  type Page,
  type ScopeInput,
} from "../../lib/ipc";
import { withDescendants } from "../../lib/pageTree";
import {
  DEFAULT_SCOPES,
  KNOWN_SCOPES,
  canPair,
  isRefusal,
  parseTagList,
  resultLabel,
  scopeLabel,
  toggleSection,
} from "./appsModel";

const LOG_DATE = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

const CREATED_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });

interface Note {
  text: string;
  bad: boolean;
}

function Status({ note }: { note: Note | null }) {
  if (!note) return null;
  return (
    <p className={note.bad ? "notice" : "panel-ok"} role={note.bad ? "alert" : "status"}>
      <Icon name={note.bad ? "alert" : "check"} />
      {note.text}
    </p>
  );
}

/** The token card shown once right after pairing. */
function TokenCard({ paired, onDone }: { paired: PairedApp; onDone: () => void }) {
  const [copied, setCopied] = useState<"command" | "token" | null>(null);

  const copy = async (what: "command" | "token") => {
    const text = what === "command" ? paired.mcpCommand : paired.token;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
      window.setTimeout(() => setCopied(null), 2000);
    } catch {
      // Clipboard access can be refused; the text is selectable either way.
    }
  };

  return (
    <div className="app-token" role="group" aria-label="New app token">
      <p className="panel-text">
        This token is shown once and kept nowhere. Paste the command into a terminal to connect Claude Code, or copy
        the token into any app that speaks the local API.
      </p>
      <p className="app-token-value" aria-label="Token">
        {paired.token}
      </p>
      <div className="app-token-actions">
        <button className="btn btn-quiet" onClick={() => void copy("token")}>
          {copied === "token" ? "Copied" : "Copy token"}
        </button>
        <button className="btn btn-primary" onClick={() => void copy("command")}>
          {copied === "command" ? "Copied" : "Copy the claude mcp add command"}
        </button>
      </div>
      <pre className="app-command">{paired.mcpCommand}</pre>
      <button className="btn btn-quiet" onClick={onDone}>
        Done
      </button>
    </div>
  );
}

/** The form that pairs a new app, or edits an existing one's scopes. */
function AppForm({
  pages,
  editing,
  busy,
  onSubmit,
  onCancel,
}: {
  pages: Page[];
  editing: ConnectedApp | null;
  busy: boolean;
  onSubmit: (input: {
    name: string;
    sections: string[];
    tags: string[];
    subtrees: string[];
    collections: string[];
    cloudAllowed: boolean;
  }) => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState(editing?.name ?? "");
  const [sections, setSections] = useState<string[]>(editing?.scopes.sections ?? DEFAULT_SCOPES);
  const [tagsText, setTagsText] = useState(editing?.scopes.tags.join(", ") ?? "");
  const [subtrees, setSubtrees] = useState<string[]>(editing?.scopes.subtrees ?? []);
  const [collectionsText, setCollectionsText] = useState(
    editing?.scopes.collections.join(", ") ?? "",
  );
  const [documentFoldersText, setDocumentFoldersText] = useState(
    editing?.scopes.document_folders?.join(", ") ?? "",
  );
  const [cloudAllowed, setCloudAllowed] = useState(editing?.cloudAllowed ?? false);

  // Pages a subtree filter can name: any live page, at any depth.
  const choices = useMemo(() => pages.filter((page) => !page.private), [pages]);

  const submit: SubmitEventHandler<HTMLFormElement> = (event) => {
    event.preventDefault();
    if (!canPair(name, sections)) return;
    onSubmit({
      name,
      sections,
      tags: parseTagList(tagsText),
      subtrees,
      collections: parseTagList(collectionsText),
      cloudAllowed,
    });
  };

  return (
    <form className="panel-form app-form" onSubmit={submit}>
      <label className="field">
        <span className="field-label">Name</span>
        <input
          className="field-input"
          value={name}
          onChange={(event) => setName(event.target.value)}
          placeholder="Claude Code"
          maxLength={80}
          autoFocus
          required
        />
      </label>

      <fieldset className="app-fieldset">
        <legend className="field-label">What it may do</legend>
        {KNOWN_SCOPES.map((scope) => (
          <label key={scope.id} className="app-check">
            <input
              type="checkbox"
              checked={sections.includes(scope.id)}
              onChange={() => setSections((current) => toggleSection(current, scope.id))}
            />
            <span>
              <span className="app-check-label">{scope.label}</span>
              <span className="field-hint">{scope.hint}</span>
            </span>
          </label>
        ))}
      </fieldset>

      <label className="field">
        <span className="field-label">Only pages with these tags</span>
        <input
          className="field-input"
          value={tagsText}
          onChange={(event) => setTagsText(event.target.value)}
          placeholder="Leave empty for every page"
          spellCheck={false}
        />
        <span className="field-hint">Comma separated. A page needs one of these tags, unless no tag is set.</span>
      </label>

      <label className="field">
        <span className="field-label">Only these collections</span>
        <input
          className="field-input"
          value={collectionsText}
          onChange={(event) => setCollectionsText(event.target.value)}
          placeholder="Leave empty for every collection"
          spellCheck={false}
        />
        <span className="field-hint">
          Comma separated names or ids. Applies to collections and their entries; Private collections stay hidden.
        </span>
      </label>
      <label className="field">
        <span className="field-label">Only documents in these folders</span>
        <input
          className="field-input"
          value={documentFoldersText}
          onChange={(event) => setDocumentFoldersText(event.target.value)}
          placeholder="School, Chemistry"
          spellCheck={false}
        />
        <span className="field-hint">
          Comma separated folder names or ids, subfolders included. Empty means every document.
          Private documents stay hidden.
        </span>
      </label>

      <div className="field">
        <span className="field-label">Only inside these pages</span>
        <span className="field-hint">
          Leave empty for the whole tree. A page here also opens its subpages.
        </span>
        <div className="app-subtrees" role="listbox" aria-label="Pages this app may read" aria-multiselectable="true">
          {choices.length === 0 && <p className="inspector-none">No pages to choose from yet.</p>}
          {choices.map((page) => (
            <button
              key={page.id}
              type="button"
              role="option"
              aria-selected={subtrees.includes(page.id)}
              className="app-subtree"
              onClick={() =>
                setSubtrees((current) =>
                  current.includes(page.id)
                    ? current.filter((id) => id !== page.id)
                    : [...current, page.id],
                )
              }
            >
              <Icon name="life" />
              {page.title || "Untitled"}
            </button>
          ))}
        </div>
      </div>

      <label className="app-check">
        <input
          type="checkbox"
          checked={cloudAllowed}
          onChange={(event) => setCloudAllowed(event.target.checked)}
        />
        <span>
          <span className="app-check-label">May send what it reads to the cloud</span>
          <span className="field-hint">
            Off unless you turn it on. Private pages never leave, whatever this says.
          </span>
        </span>
      </label>

      <div className="app-form-actions">
        <button type="submit" className="btn btn-primary" disabled={busy || !canPair(name, sections)}>
          {busy ? "Saving…" : editing ? "Save changes" : "Pair this app"}
        </button>
        {editing && (
          <button type="button" className="btn btn-quiet" onClick={onCancel}>
            Cancel
          </button>
        )}
      </div>
    </form>
  );
}

/** One app's access log, newest first. */
function AppLog({ app }: { app: ConnectedApp }) {
  const [entries, setEntries] = useState<AccessLogEntry[] | null>(null);

  useEffect(() => {
    let cancelled = false;
    // The vault log and the Projects log, shown as one list. Projects entries
    // live in the plain store, so they are read even while the rest is locked.
    Promise.all([
      ipc.doorAppLog(app.id).catch(() => [] as AccessLogEntry[]),
      ipc.doorProjectsLog(app.id).catch(() => [] as AccessLogEntry[]),
    ]).then(
      ([vaultLog, projectsLog]) => {
        if (cancelled) return;
        setEntries([...vaultLog, ...projectsLog].sort((a, b) => b.at - a.at));
      },
      () => {
        if (!cancelled) setEntries([]);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [app.id]);

  if (entries === null) {
    return <p className="panel-text">Reading the log…</p>;
  }
  if (entries.length === 0) {
    return <p className="inspector-none">Nothing requested yet.</p>;
  }
  return (
    <ul className="app-log">
      {entries.map((entry) => (
        <li key={entry.id} className="app-log-row" data-refused={isRefusal(entry.resultCode) || undefined}>
          <span className="app-log-time">{LOG_DATE.format(new Date(entry.at))}</span>
          <span className="app-log-what">
            {entry.kind === "resource" ? "fetched" : "called"} <code>{entry.name}</code>
          </span>
          <span className="app-log-result">
            {entry.itemCount > 0 && <span className="app-log-count">{entry.itemCount}</span>}
            {resultLabel(entry.resultCode)}
          </span>
        </li>
      ))}
    </ul>
  );
}

interface Props {
  onClose: () => void;
  pages: Page[];
  onReport: (message: string) => void;
  /** Tells the shell which page subtrees are Private, for the sidebar. */
  onPrivateChange: (ids: Set<string>) => void;
}

/** The Connected apps screen: pairing, scopes, the log and revoke. */
export function ConnectedAppsPanel({ onClose, pages, onReport, onPrivateChange }: Props) {
  const [apps, setApps] = useState<ConnectedApp[] | null>(null);
  const [status, setStatus] = useState<DoorStatus | null>(null);
  const [paired, setPaired] = useState<PairedApp | null>(null);
  const [editing, setEditing] = useState<ConnectedApp | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note | null>(null);
  const [openLog, setOpenLog] = useState<string | null>(null);
  const [confirmRevoke, setConfirmRevoke] = useState<string | null>(null);

  const reload = useCallback(
    () =>
      Promise.all([ipc.doorPairedApps(), ipc.doorStatus()]).then(
        ([loadedApps, loadedStatus]) => {
          setApps(loadedApps);
          setStatus(loadedStatus);
        },
        (error: unknown) => {
          setApps([]);
          setNote({
            text:
              error instanceof IpcCallError && error.code === "locked"
                ? "Unlock the vault to manage connected apps."
                : "The paired apps couldn't be loaded.",
            bad: true,
          });
        },
      ),
    [],
  );

  useEffect(() => {
    let cancelled = false;
    Promise.all([ipc.doorPairedApps(), ipc.doorStatus()]).then(
      ([loadedApps, loadedStatus]) => {
        if (cancelled) return;
        setApps(loadedApps);
        setStatus(loadedStatus);
      },
      (error: unknown) => {
        if (cancelled) return;
        setApps([]);
        setNote({
          text:
            error instanceof IpcCallError && error.code === "locked"
              ? "Unlock the vault to manage connected apps."
              : "The paired apps couldn't be loaded.",
          bad: true,
        });
      },
    );
    return () => {
      cancelled = true;
    };
  }, []);

  const pair = async (input: {
    name: string;
    sections: string[];
    tags: string[];
    subtrees: string[];
    collections: string[];
    document_folders?: string[];
    cloudAllowed: boolean;
  }) => {
    setBusy(true);
    setNote(null);
    const scopes: ScopeInput = {
      sections: input.sections,
      tags: input.tags,
      subtrees: input.subtrees,
      collections: input.collections,
      document_folders: input.document_folders ?? [],
    };
    try {
      if (editing) {
        await ipc.doorUpdateApp(editing.id, input.name, scopes, input.cloudAllowed);
        setNote({ text: "Saved.", bad: false });
        setEditing(null);
      } else {
        setPaired(await ipc.doorPairApp(input.name, scopes, input.cloudAllowed));
      }
      await reload();
    } catch (error) {
      setNote({
        text:
          error instanceof IpcCallError && error.code === "invalid_input"
            ? error.message
            : "That app couldn't be saved.",
        bad: true,
      });
    } finally {
      setBusy(false);
    }
  };

  const revoke = async (app: ConnectedApp) => {
    setBusy(true);
    setNote(null);
    try {
      await ipc.doorRevokeApp(app.id);
      setConfirmRevoke(null);
      await reload();
      onReport(`${app.name} can no longer read Horus.`);
    } catch {
      setNote({ text: "The app couldn't be revoked.", bad: true });
    } finally {
      setBusy(false);
    }
  };

  // Private pages are chosen by marking a page, not by scopes: this screen only
  // reports which subtrees are Private so the sidebar can mark them.
  const privateRoots = useMemo(() => pages.filter((page) => page.private).map((page) => page.id), [pages]);
  useEffect(() => {
    const ids = new Set<string>();
    for (const root of privateRoots) {
      for (const id of withDescendants(pages, root)) ids.add(id);
    }
    onPrivateChange(ids);
  }, [onPrivateChange, pages, privateRoots]);

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet panel apps-panel"
        role="dialog"
        aria-label="Connected apps"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Connected apps</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>

        <div className="panel-body">
          <section className="panel-section">
            <p className="panel-text">
              Apps you pair can search and read Life while the vault is unlocked, within the scopes you give them.
              Every request is logged below. Pages you mark Private are invisible to every app.
            </p>
            <p className="panel-path">
              {status === null
                ? "Checking the door…"
                : status.listening
                  ? `Listening at ${status.socketPath ?? "the local socket"}${
                      status.httpPort ? `, HTTP on 127.0.0.1:${status.httpPort}` : ""
                    }`
                  : apps && apps.some((app) => !app.revoked)
                    ? "Unlock the vault to open the door for the apps paired below."
                    : "Off until you pair an app."}
            </p>
          </section>

          {paired && (
            <section className="panel-section">
              <h3 className="sheet-title">Pair {paired.app.name}</h3>
              <TokenCard paired={paired} onDone={() => setPaired(null)} />
            </section>
          )}

          <section className="panel-section">
            <h3 className="sheet-title">{editing ? `Edit ${editing.name}` : "Pair a new app"}</h3>
            <AppForm
              key={editing?.id ?? "new"}
              pages={pages}
              editing={editing}
              busy={busy}
              onSubmit={(input) => void pair(input)}
              onCancel={() => setEditing(null)}
            />
            <Status note={note} />
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Paired</h3>
            {apps === null && <p className="panel-text">Loading…</p>}
            {apps?.length === 0 && (
              <p className="inspector-none">Nothing is paired yet. Pair an app above to let it read Life.</p>
            )}
            <ul className="app-list">
              {apps?.map((app) => (
                <li key={app.id} className="app-card" data-cloud={app.cloudAllowed || undefined} data-revoked={app.revoked || undefined}>
                  <div className="app-card-head">
                    <div className="app-card-title">
                      <span className="app-card-name">{app.name}</span>
                      {app.cloudAllowed && (
                        <span className="app-badge app-badge-cloud" title="This app may send what it reads to the cloud">
                          cloud allowed
                        </span>
                      )}
                      {app.revoked && <span className="app-badge">revoked</span>}
                    </div>
                    <span className="app-card-token">{app.tokenHint}…</span>
                  </div>
                  <p className="app-card-meta">
                    Paired {CREATED_DATE.format(new Date(app.createdAt))}
                    {" · "}
                    {app.lastUsedAt ? `last used ${LOG_DATE.format(new Date(app.lastUsedAt))}` : "never used"}
                  </p>
                  <div className="app-scopes">
                    {app.scopes.sections.map((scope) => (
                      <span key={scope} className="app-scope">
                        {scopeLabel(scope)}
                      </span>
                    ))}
                    {app.scopes.tags.length > 0 && (
                      <span className="app-scope" title={app.scopes.tags.join(", ")}>
                        {app.scopes.tags.length} tag {app.scopes.tags.length === 1 ? "filter" : "filters"}
                      </span>
                    )}
                    {app.scopes.subtrees.length > 0 && (
                      <span className="app-scope">
                        {app.scopes.subtrees.length} {app.scopes.subtrees.length === 1 ? "subtree" : "subtrees"}
                      </span>
                    )}
                    {(app.scopes.document_folders?.length ?? 0) > 0 && (
                      <span
                        className="app-scope"
                        title={app.scopes.document_folders?.join(", ")}
                      >
                        {app.scopes.document_folders?.length}{" "}
                        {(app.scopes.document_folders?.length ?? 0) === 1 ? "folder" : "folders"}
                      </span>
                    )}
                    {app.scopes.collections.length > 0 && (
                      <span className="app-scope" title={app.scopes.collections.join(", ")}>
                        {app.scopes.collections.length}{" "}
                        {app.scopes.collections.length === 1 ? "collection" : "collections"}
                      </span>
                    )}
                  </div>

                  <div className="app-card-actions">
                    <button
                      className="btn btn-quiet"
                      onClick={() => setOpenLog(openLog === app.id ? null : app.id)}
                      aria-expanded={openLog === app.id}
                    >
                      {openLog === app.id ? "Hide the log" : "Show the log"}
                    </button>
                    {!app.revoked && (
                      <>
                        <button className="btn btn-quiet" onClick={() => setEditing(app)}>
                          Edit scopes
                        </button>
                        {confirmRevoke === app.id ? (
                          <>
                            <button
                              className="btn btn-danger"
                              disabled={busy}
                              onClick={() => void revoke(app)}
                              autoFocus
                            >
                              Revoke now
                            </button>
                            <button className="btn btn-quiet" onClick={() => setConfirmRevoke(null)}>
                              Keep
                            </button>
                          </>
                        ) : (
                          <button className="btn btn-quiet btn-danger" onClick={() => setConfirmRevoke(app.id)}>
                            Revoke
                          </button>
                        )}
                      </>
                    )}
                  </div>

                  {openLog === app.id && (
                    <div className="app-log-wrap">
                      <p className="field-hint">
                        Latest 200 requests. Horus records what was asked and how much came back, never the content.
                      </p>
                      <AppLog app={app} />
                    </div>
                  )}
                </li>
              ))}
            </ul>
          </section>
        </div>
      </div>
    </div>
  );
}
