import { memo, useCallback, useEffect, useState } from "react";

import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type BreachResult,
  type KeyItem,
} from "../../lib/ipc";
import { KeyForm } from "./KeyForm";
import {
  breachText,
  keySubtitle,
  kindInfo,
  kindLabel,
  trashDaysLeft,
} from "./keysModel";

const BREACH_EXPLAINED = "horus.keys.breachExplained";
const NOTICE_MS = 5_000;
const SEARCH_DELAY_MS = 140;

/** A secret revealed in this view is forgotten after this long. */
const REVEAL_MS = 30_000;

interface Props {
  selectedKeyId: string | null;
  onSelectKey: (id: string | null) => void;
  sidebarOpen: boolean;
  toggleSidebar: () => void;
  onReport: (message: string) => void;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError ? error.message : fallback;
}

export const KeysScreen = memo(function KeysScreen({
  selectedKeyId,
  onSelectKey,
  sidebarOpen,
  toggleSidebar,
  onReport,
}: Props) {
  const [keys, setKeys] = useState<KeyItem[] | null>(null);
  const [trash, setTrash] = useState<KeyItem[] | null>(null);
  const [showingTrash, setShowingTrash] = useState(false);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<KeyItem[] | null>(null);
  const [form, setForm] = useState<{ key: KeyItem | null } | null>(null);
  const [revealed, setRevealed] = useState<{ id: string; value: string } | null>(null);
  const [notice, setNotice] = useState<{ text: string; id: number } | null>(null);
  const [confirmTrash, setConfirmTrash] = useState<KeyItem | null>(null);
  const [confirmPurge, setConfirmPurge] = useState<KeyItem | null>(null);
  const [breachTarget, setBreachTarget] = useState<KeyItem | null>(null);
  const [breach, setBreach] = useState<{ id: string; result: BreachResult } | null>(null);
  const [checking, setChecking] = useState(false);

  const report = useCallback(
    (message: string) => {
      setNotice({ text: message, id: Date.now() });
    },
    [],
  );

  const reload = useCallback(async () => {
    try {
      setKeys(await ipc.keyList());
    } catch {
      onReport("Keys couldn't be loaded. Lock and unlock the vault.");
    }
  }, [onReport]);

  const reloadTrash = useCallback(async () => {
    try {
      setTrash(await ipc.keyTrashList());
    } catch {
      onReport("The Keys trash couldn't be opened.");
    }
  }, [onReport]);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), NOTICE_MS);
    return () => window.clearTimeout(timer);
  }, [notice]);

  // Leaving an item hides its secret at once.
  useEffect(() => {
    setRevealed(null);
  }, [selectedKeyId, showingTrash]);

  // A revealed secret lives for 30 seconds, then the view forgets it.
  useEffect(() => {
    if (!revealed) return;
    const timer = window.setTimeout(() => setRevealed(null), REVEAL_MS);
    return () => window.clearTimeout(timer);
  }, [revealed]);

  // Escape closes the topmost Keys dialog.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (confirmPurge) setConfirmPurge(null);
      else if (confirmTrash) setConfirmTrash(null);
      else if (breachTarget) setBreachTarget(null);
      else if (form) setForm(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [breachTarget, confirmPurge, confirmTrash, form]);

  // Typing in the sidebar searches names, usernames, urls, kinds and sources.
  useEffect(() => {
    const wanted = query.trim();
    if (!wanted) {
      setResults(null);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      ipc.keySearch(wanted).then(
        (found) => {
          if (!cancelled) setResults(found);
        },
        () => {
          if (!cancelled) setResults([]);
        },
      );
    }, SEARCH_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query]);

  const selected =
    (showingTrash ? trash : keys)?.find((key) => key.id === selectedKeyId) ??
    keys?.find((key) => key.id === selectedKeyId) ??
    null;
  const list = results ?? (showingTrash ? trash : keys);

  const openCreate = () => {
    setRevealed(null);
    setBreach(null);
    setForm({ key: null });
  };

  const openEdit = () => {
    if (!selected) return;
    setRevealed(null);
    setForm({ key: selected });
  };

  const saved = async (key: KeyItem) => {
    const edited = form?.key !== null && form?.key !== undefined;
    setForm(null);
    setShowingTrash(false);
    setQuery("");
    setResults(null);
    await reload();
    onSelectKey(key.id);
    report(edited ? "Changes saved." : "Key saved.");
  };

  const reveal = async (key: KeyItem) => {
    try {
      const value = await ipc.keyReveal(key.id);
      setRevealed({ id: key.id, value });
    } catch {
      onReport("That secret couldn't be revealed.");
    }
  };

  const copy = async (key: KeyItem) => {
    try {
      await ipc.keyCopySecret(key.id);
      report("Copied. The clipboard clears in 30 seconds, or when you lock.");
    } catch (error) {
      report(messageOf(error, "The secret couldn't be copied."));
    }
  };

  const moveToTrash = async (key: KeyItem) => {
    setConfirmTrash(null);
    try {
      await ipc.keyDelete(key.id);
      setRevealed(null);
      await reload();
      if (selectedKeyId === key.id) onSelectKey(null);
      report("Moved to the Keys trash. It stays for 30 days.");
    } catch {
      onReport("That key couldn't be moved to the trash.");
    }
  };

  const restore = async (key: KeyItem) => {
    try {
      await ipc.keyRestore(key.id);
      await Promise.all([reload(), reloadTrash()]);
      setShowingTrash(false);
      onSelectKey(key.id);
      report("Key restored.");
    } catch {
      onReport("That key couldn't be restored.");
    }
  };

  const purge = async (key: KeyItem) => {
    setConfirmPurge(null);
    try {
      await ipc.keyPurge(key.id);
      await reloadTrash();
      if (selectedKeyId === key.id) onSelectKey(null);
      report("Deleted forever.");
    } catch {
      onReport("That key couldn't be deleted.");
    }
  };

  const openTrash = async () => {
    setShowingTrash(true);
    setQuery("");
    setResults(null);
    setRevealed(null);
    onSelectKey(null);
    await reloadTrash();
  };

  const runBreach = async () => {
    const target = breachTarget;
    setBreachTarget(null);
    if (!target) return;
    window.localStorage.setItem(BREACH_EXPLAINED, "1");
    setChecking(true);
    try {
      const result = await ipc.keyCheckBreach(target.id);
      setBreach({ id: target.id, result });
      await reload();
    } catch (error) {
      report(messageOf(error, "The leak check service could not be reached."));
    } finally {
      setChecking(false);
    }
  };

  const info = selected ? kindInfo(selected.kind) : null;
  const breachResult =
    selected && breach?.id === selected.id
      ? breach.result
      : selected && selected.breachCount !== null
        ? { count: selected.breachCount, checkedAt: selected.breachCheckedAt ?? 0 }
        : null;
  const firstBreach = window.localStorage.getItem(BREACH_EXPLAINED) !== "1";

  return (
    <>
      <aside className="sidebar" aria-label="Keys" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">{showingTrash ? "Keys trash" : "Keys"}</h2>
            <span className="sidebar-count">{list?.length ?? ""}</span>
          </header>
          {showingTrash ? (
            <button className="btn btn-quiet btn-wide" onClick={() => setShowingTrash(false)}>
              <Icon name="back" />
              Back to keys
            </button>
          ) : (
            <button className="btn btn-primary btn-wide" onClick={openCreate}>
              <Icon name="plus" />
              New key
            </button>
          )}
          {!showingTrash && (
            <label className="keys-search">
              <Icon name="search" />
              <input
                className="field-input"
                value={query}
                placeholder="Name, user, URL, kind"
                aria-label="Search keys"
                spellCheck={false}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
          )}
          <ul className="pages keys-list">
            {list?.map((key) => (
              <li key={key.id} className="pages-item">
                <button
                  className="page-row keys-row"
                  aria-current={key.id === selectedKeyId ? "page" : undefined}
                  onClick={() => onSelectKey(key.id)}
                >
                  <span className="page-name">
                    <Icon name="keys" />
                    <span className="keys-row-text">
                      <span className="keys-row-name">{key.name}</span>
                      <span className="keys-row-sub">{keySubtitle(key)}</span>
                    </span>
                  </span>
                  <span className="keys-row-kind">{kindLabel(key.kind)}</span>
                </button>
              </li>
            ))}
          </ul>
          {list && list.length === 0 && (
            <p className="sidebar-empty">
              {showingTrash
                ? "The Keys trash is empty."
                : query.trim()
                  ? "No key matches that."
                  : "No keys yet. Add the first one."}
            </p>
          )}
          {!showingTrash && (
            <div className="sidebar-foot">
              <button className="foot-btn" onClick={() => void openTrash()}>
                <Icon name="trash" />
                Trash
              </button>
            </div>
          )}
        </div>
      </aside>

      <main className="stage">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={toggleSidebar}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide keys (Ctrl+\\)" : "Show keys (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide keys" : "Show keys"}</span>
          </button>
          <p className="crumbs">
            <span>{showingTrash ? "keys / trash" : "keys"}</span>
            {selected && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{selected.name || "Untitled"}</span>
              </>
            )}
          </p>
        </header>

        <div className="stage-scroll keys-scroll">
          {selected && info ? (
            <article className="key-detail">
              <div className="key-head">
                <Icon name="keys" />
                <h1 className="key-title">{selected.name || "Untitled"}</h1>
                <span className="key-badge">{info.label}</span>
                {selected.usedBy && (
                  <span className="key-used-by" title="A source in Horus uses this secret">
                    used by {selected.usedBy}
                  </span>
                )}
              </div>

              {selected.deletedAt !== null ? (
                <div className="key-trash-actions">
                  <p className="panel-text">
                    In the trash. {trashDaysLeft(selected.deletedAt)} before it is removed.
                  </p>
                  <div className="choice-actions">
                    <button className="btn btn-primary" onClick={() => void restore(selected)}>
                      <Icon name="restore" />
                      Restore
                    </button>
                    <button
                      className="btn btn-quiet btn-danger"
                      onClick={() => setConfirmPurge(selected)}
                    >
                      <Icon name="trash" />
                      Delete forever
                    </button>
                  </div>
                </div>
              ) : (
                <>
                  <div className="key-meta">
                    {info.username && selected.username && (
                      <div className="key-meta-row">
                        <span className="key-meta-label">Username</span>
                        <span className="key-meta-value">{selected.username}</span>
                      </div>
                    )}
                    {info.url && selected.url && (
                      <div className="key-meta-row">
                        <span className="key-meta-label">
                          {selected.kind === "api_key" ? "Service" : "URL"}
                        </span>
                        <span className="key-meta-value key-url">{selected.url}</span>
                      </div>
                    )}
                    {info.notes && selected.notes && (
                      <div className="key-meta-row">
                        <span className="key-meta-label">Notes</span>
                        <span className="key-meta-value key-notes">{selected.notes}</span>
                      </div>
                    )}
                  </div>

                  <div className="key-secret-card">
                    <div className="key-secret-head">
                      <span className="key-meta-label">{info.secretLabel}</span>
                      <span className="key-secret-actions">
                        {revealed?.id === selected.id ? (
                          <button className="btn btn-quiet" onClick={() => setRevealed(null)}>
                            <Icon name="eye" />
                            Hide
                          </button>
                        ) : (
                          <button className="btn btn-quiet" onClick={() => void reveal(selected)}>
                            <Icon name="eye" />
                            Reveal
                          </button>
                        )}
                        <button className="btn btn-quiet" onClick={() => void copy(selected)}>
                          <Icon name="copy" />
                          Copy
                        </button>
                      </span>
                    </div>
                    {revealed?.id === selected.id ? (
                      <code className="key-secret-value">{revealed.value}</code>
                    ) : (
                      <p className="key-secret-hidden" aria-label="Secret hidden">
                        ••••••••••••••••••••
                      </p>
                    )}
                    <p className="key-secret-hint">
                      {revealed?.id === selected.id
                        ? "Hidden again after 30 seconds, when you leave this key, and when the vault locks."
                        : "Press Reveal to show it. Horus forgets it again after 30 seconds."}
                    </p>
                  </div>

                  <div className="key-breach">
                    <div className="key-breach-text">
                      <span className="key-meta-label">Leak check</span>
                      {breachResult ? (
                        <p className={breachResult.count > 0 ? "key-breach-found" : "panel-text"}>
                          {breachText(breachResult.count)}
                          {breachResult.checkedAt > 0 && (
                            <span className="key-breach-date">
                              {" "}
                              Checked {new Date(breachResult.checkedAt).toLocaleDateString("en-GB")}.
                            </span>
                          )}
                        </p>
                      ) : (
                        <p className="panel-text">
                          Optional. Asks Have I Been Pwned, which sees only the first five
                          characters of a hash, never the secret.
                        </p>
                      )}
                    </div>
                    <button
                      className="btn btn-quiet"
                      disabled={checking}
                      onClick={() => setBreachTarget(selected)}
                    >
                      <Icon name="shield" />
                      {checking ? "Checking…" : "Check for leaks"}
                    </button>
                  </div>

                  <div className="key-actions">
                    <button className="btn btn-quiet" onClick={openEdit}>
                      Edit
                    </button>
                    <button
                      className="btn btn-quiet btn-danger"
                      onClick={() => setConfirmTrash(selected)}
                    >
                      <Icon name="trash" />
                      Move to trash
                    </button>
                  </div>
                </>
              )}
            </article>
          ) : (
            <div className="key-empty">
              <Icon name="keys" />
              <h1>Keys stay in Horus</h1>
              <p>
                Passwords, API keys and secure notes are encrypted in the vault. No other app can
                read them, and they never reach search, exports or the door.
              </p>
              <button className="btn btn-primary" onClick={openCreate}>
                <Icon name="plus" />
                Add the first key
              </button>
            </div>
          )}

          {notice && (
            <p key={notice.id} className="key-notice" role="status">
              <Icon name="check" />
              {notice.text}
            </p>
          )}
        </div>
      </main>

      {form && (
        <KeyForm
          editing={form.key}
          onClose={() => setForm(null)}
          onSaved={(key) => void saved(key)}
          onReport={onReport}
        />
      )}

      {confirmTrash && (
        <div className="overlay" onMouseDown={() => setConfirmTrash(null)}>
          <div
            className="sheet confirm"
            role="alertdialog"
            aria-label="Move to the Keys trash"
            onMouseDown={(event) => event.stopPropagation()}
          >
            <h2 className="confirm-title">Move this key to the trash?</h2>
            <p className="panel-text">
              “{confirmTrash.name}” can be restored from the Keys trash for 30 days.
            </p>
            <div className="confirm-actions">
              <button className="btn btn-primary" autoFocus onClick={() => void moveToTrash(confirmTrash)}>
                Move to trash
              </button>
              <button className="btn btn-quiet" onClick={() => setConfirmTrash(null)}>
                Keep it
              </button>
            </div>
          </div>
        </div>
      )}

      {confirmPurge && (
        <div className="overlay" onMouseDown={() => setConfirmPurge(null)}>
          <div
            className="sheet confirm"
            role="alertdialog"
            aria-label="Delete forever"
            onMouseDown={(event) => event.stopPropagation()}
          >
            <h2 className="confirm-title">Delete this key forever?</h2>
            <p className="panel-text">
              “{confirmPurge.name}” and its secret are removed from the vault. This cannot be
              undone.
            </p>
            <div className="confirm-actions">
              <button className="btn btn-danger" autoFocus onClick={() => void purge(confirmPurge)}>
                Delete forever
              </button>
              <button className="btn btn-quiet" onClick={() => setConfirmPurge(null)}>
                Keep it
              </button>
            </div>
          </div>
        </div>
      )}

      {breachTarget && (
        <div className="overlay" onMouseDown={() => setBreachTarget(null)}>
          <div
            className="sheet confirm key-breach-dialog"
            role="alertdialog"
            aria-label="Check for leaks"
            onMouseDown={(event) => event.stopPropagation()}
          >
            <h2 className="confirm-title">Check this secret for leaks?</h2>
            <p className="panel-text">
              Horus computes a SHA-1 hash in Rust and sends only its first five characters to Have
              I Been Pwned. The secret, its full hash and your notes never leave this computer.
            </p>
            {firstBreach && (
              <p className="panel-text">
                This is the first check. Nothing is ever checked automatically; each key is
                checked only when you ask.
              </p>
            )}
            <div className="confirm-actions">
              <button className="btn btn-primary" autoFocus onClick={() => void runBreach()}>
                Check for leaks
              </button>
              <button className="btn btn-quiet" onClick={() => setBreachTarget(null)}>
                Not now
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
});
