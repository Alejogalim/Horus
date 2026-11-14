import { useState } from "react";

import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type KeyDraft,
  type KeyItem,
  type KeyKind,
} from "../../lib/ipc";
import {
  draftForKind,
  draftFromKey,
  emptyDraft,
  KEY_KINDS,
  kindInfo,
  strength,
} from "./keysModel";

interface Props {
  /** The key being edited, or null to add a new one. */
  editing: KeyItem | null;
  onClose: () => void;
  onSaved: (key: KeyItem) => void;
  onReport: (message: string) => void;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError && error.code === "invalid_input" ? error.message : fallback;
}

/** The add and edit form, with the password generator beside the secret. */
export function KeyForm({ editing, onClose, onSaved, onReport }: Props) {
  const [draft, setDraft] = useState<KeyDraft>(() =>
    editing ? draftFromKey(editing) : emptyDraft("password"),
  );
  const [secret, setSecret] = useState("");
  const [visible, setVisible] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const [mode, setMode] = useState<"password" | "passphrase">("password");
  const [length, setLength] = useState(24);
  const [symbols, setSymbols] = useState(true);
  const [digits, setDigits] = useState(true);
  const [excludeAmbiguous, setExcludeAmbiguous] = useState(true);
  const [words, setWords] = useState(5);
  const [separator, setSeparator] = useState("-");
  const [generating, setGenerating] = useState(false);

  const info = kindInfo(draft.kind);
  const hint = strength(secret);

  const set = (patch: Partial<KeyDraft>) => {
    setError(null);
    setDraft((current) => ({ ...current, ...patch }));
  };

  const pickKind = (kind: KeyKind) => {
    setError(null);
    setDraft((current) => ({ ...current, kind }));
  };

  const generate = async () => {
    setGenerating(true);
    setError(null);
    try {
      const value = await ipc.keyGenerate(mode, {
        length,
        symbols,
        digits,
        excludeAmbiguous,
        words,
        separator,
      });
      setSecret(value);
      setVisible(true);
    } catch (cause) {
      setError(messageOf(cause, "A password couldn't be generated."));
    } finally {
      setGenerating(false);
    }
  };

  const save = async () => {
    const cleaned = draftForKind(draft, draft.kind);
    if (!cleaned.name) {
      setError("Give the key a name.");
      return;
    }
    if (!editing && !secret) {
      setError(info.secretMultiline ? "Write the note." : `Fill in the ${info.secretLabel.toLowerCase()}.`);
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const saved = editing
        ? await ipc.keyUpdate(editing.id, cleaned, secret || null)
        : await ipc.keyCreate(cleaned, secret);
      onSaved(saved);
    } catch (cause) {
      setError(messageOf(cause, "That key couldn't be saved."));
      onReport("That key couldn't be saved.");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <form
        className="sheet panel key-form"
        role="dialog"
        aria-label={editing ? "Edit key" : "New key"}
        onMouseDown={(event) => event.stopPropagation()}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="panel-body">
          <div className="panel-section">
            <h2 className="sheet-title">{editing ? "Edit key" : "New key"}</h2>
            <div className="choices key-kinds" role="radiogroup" aria-label="Kind of key">
              {KEY_KINDS.map((candidate) => (
                <button
                  key={candidate.kind}
                  type="button"
                  role="radio"
                  aria-checked={candidate.kind === draft.kind}
                  className="choice"
                  onClick={() => pickKind(candidate.kind)}
                >
                  <span className="key-choice-label">{candidate.label}</span>
                  <span className="key-choice-hint">{candidate.hint}</span>
                </button>
              ))}
            </div>
          </div>

          <div className="panel-section key-fields">
            <label className="field">
              <span className="field-label">Name</span>
              <input
                className="field-input"
                value={draft.name}
                maxLength={200}
                autoFocus
                placeholder={draft.kind === "note" ? "Recovery codes" : "School Wi-Fi"}
                onChange={(event) => set({ name: event.target.value })}
              />
            </label>

            {info.username && (
              <label className="field">
                <span className="field-label">Username</span>
                <input
                  className="field-input"
                  value={draft.username ?? ""}
                  maxLength={2048}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) =>
                    set({ username: event.target.value.trim() ? event.target.value : null })
                  }
                />
              </label>
            )}

            {info.url && (
              <label className="field">
                <span className="field-label">{draft.kind === "api_key" ? "Service URL" : "URL"}</span>
                <input
                  className="field-input"
                  value={draft.url ?? ""}
                  maxLength={2048}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="https://example.com"
                  onChange={(event) =>
                    set({ url: event.target.value.trim() ? event.target.value : null })
                  }
                />
              </label>
            )}

            <label className="field">
              <span className="field-label">
                {info.secretLabel}
                {editing && <span className="key-optional"> (leave empty to keep it)</span>}
              </span>
              {info.secretMultiline ? (
                <textarea
                  className="field-input key-secret-input"
                  value={secret}
                  rows={6}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={editing ? "A new note, if it should change" : "The text to keep encrypted"}
                  onChange={(event) => setSecret(event.target.value)}
                />
              ) : (
                <span className="key-secret-row">
                  <input
                    className="field-input key-secret-input"
                    type={visible ? "text" : "password"}
                    value={secret}
                    maxLength={100_000}
                    autoComplete="new-password"
                    spellCheck={false}
                    placeholder={editing ? "A new secret, if it should change" : info.secretLabel}
                    onChange={(event) => setSecret(event.target.value)}
                  />
                  <button
                    type="button"
                    className="btn btn-quiet"
                    aria-pressed={visible}
                    onClick={() => setVisible((current) => !current)}
                  >
                    <Icon name="eye" />
                    {visible ? "Hide" : "Show"}
                  </button>
                </span>
              )}
              {secret && (
                <span className="key-strength" data-score={hint.score} aria-live="polite">
                  <span className="key-strength-bars" aria-hidden="true">
                    {[0, 1, 2, 3, 4].map((step) => (
                      <span key={step} data-on={step <= hint.score} />
                    ))}
                  </span>
                  {hint.label}
                </span>
              )}
            </label>

            {info.notes && (
              <label className="field">
                <span className="field-label">Notes</span>
                <textarea
                  className="field-input key-notes-input"
                  value={draft.notes ?? ""}
                  rows={3}
                  onChange={(event) =>
                    set({ notes: event.target.value.trim() ? event.target.value : null })
                  }
                />
              </label>
            )}
          </div>

          {!info.secretMultiline && (
            <div className="panel-section key-generator">
              <div className="key-generator-head">
                <h3 className="key-generator-title">Generator</h3>
                <span className="key-generator-modes">
                  <button
                    type="button"
                    className="btn btn-quiet"
                    aria-pressed={mode === "password"}
                    onClick={() => setMode("password")}
                  >
                    Password
                  </button>
                  <button
                    type="button"
                    className="btn btn-quiet"
                    aria-pressed={mode === "passphrase"}
                    onClick={() => setMode("passphrase")}
                  >
                    Passphrase
                  </button>
                </span>
              </div>
              {mode === "password" ? (
                <div className="key-generator-options">
                  <label className="check">
                    <input
                      type="number"
                      className="field-input key-number"
                      min={8}
                      max={128}
                      value={length}
                      aria-label="Length"
                      onChange={(event) => setLength(Number(event.target.value) || 8)}
                    />
                    characters
                  </label>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={symbols}
                      onChange={(event) => setSymbols(event.target.checked)}
                    />
                    Symbols
                  </label>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={digits}
                      onChange={(event) => setDigits(event.target.checked)}
                    />
                    Digits
                  </label>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={excludeAmbiguous}
                      onChange={(event) => setExcludeAmbiguous(event.target.checked)}
                    />
                    No 0/O or 1/l/I
                  </label>
                </div>
              ) : (
                <div className="key-generator-options">
                  <label className="check">
                    <input
                      type="number"
                      className="field-input key-number"
                      min={3}
                      max={12}
                      value={words}
                      aria-label="Words"
                      onChange={(event) => setWords(Number(event.target.value) || 3)}
                    />
                    words
                  </label>
                  <label className="check">
                    <input
                      type="text"
                      className="field-input key-number"
                      maxLength={3}
                      value={separator}
                      aria-label="Separator"
                      onChange={(event) => setSeparator(event.target.value)}
                    />
                    between words
                  </label>
                </div>
              )}
              <div className="choice-actions">
                <button
                  type="button"
                  className="btn btn-quiet"
                  disabled={generating}
                  onClick={() => void generate()}
                >
                  <Icon name="keys" />
                  {generating ? "Generating…" : "Generate"}
                </button>
              </div>
            </div>
          )}

          {error && (
            <p className="key-form-error" role="alert">
              <Icon name="alert" />
              {error}
            </p>
          )}

          <div className="confirm-actions">
            <button className="btn btn-primary" type="submit" disabled={saving}>
              {saving ? "Saving…" : editing ? "Save" : "Add key"}
            </button>
            <button className="btn btn-quiet" type="button" onClick={onClose}>
              Cancel
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}
