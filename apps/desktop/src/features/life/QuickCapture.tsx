import { useState } from "react";
import { Icon } from "../../components/Icon";
import { IpcCallError, ipc } from "../../lib/ipc";

interface Props {
  onClose: () => void;
  /** Called after the note lands in the Inbox, so the shell can count it. */
  onSaved: () => void;
}

/**
 * The quick-capture box: Ctrl+Shift+Space anywhere. The first line becomes
 * the note's title and the rest its body; Enter saves, Shift+Enter adds a line.
 */
export function QuickCapture({ onClose, onSaved }: Props) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const save = async () => {
    if (!text.trim() || saving) return;
    setSaving(true);
    setError(null);
    try {
      await ipc.quickCapture(text);
      onSaved();
      onClose();
    } catch (reason) {
      // The Inbox's own limits come back as a readable sentence; show it as
      // it is so "the Inbox is full" is not hidden behind a generic message.
      setError(reason instanceof IpcCallError ? reason.message : "The note couldn't be saved.");
      setSaving(false);
    }
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet capture"
        role="dialog"
        aria-label="Quick capture"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Quick capture</h2>
          <button className="icon-btn" onClick={onClose} title="Close">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>
        <textarea
          className="capture-input"
          autoFocus
          rows={4}
          value={text}
          aria-label="Note"
          placeholder="What is on your mind?"
          spellCheck
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              void save();
            } else if (event.key === "Escape") {
              event.preventDefault();
              onClose();
            }
          }}
        />
        {error && (
          <p role="alert" className="notice">
            <Icon name="alert" />
            {error}
          </p>
        )}
        <p className="panel-text">
          The first line becomes the title. It waits in the Inbox until you file or discard it.
        </p>
        <div className="confirm-actions">
          <button className="btn btn-quiet" onClick={onClose}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={() => void save()} disabled={!text.trim() || saving}>
            Save to Inbox
          </button>
        </div>
      </div>
    </div>
  );
}
