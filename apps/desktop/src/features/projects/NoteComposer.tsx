import { useState } from "react";
import { Icon } from "../../components/Icon";

interface Props {
  /** What the note is about, shown in the box: "this folder", "this file". */
  about: string;
  /** Saves the note. Resolves to true when it was stored. */
  onSave: (markdown: string) => Promise<boolean>;
}

/** A small "write a note here" box, used for a project, a folder or a file. */
export function NoteComposer({ about, onSave }: Props) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);

  if (!open) {
    return (
      <button className="btn btn-quiet btn-wide" onClick={() => setOpen(true)}>
        <Icon name="plus" />
        New note on {about}
      </button>
    );
  }
  return (
    <div className="note-compose">
      <textarea
        className="note-input"
        value={draft}
        autoFocus
        rows={5}
        placeholder={`Write a note about ${about} in Markdown…`}
        aria-label={`New note on ${about}`}
        onChange={(event) => setDraft(event.target.value)}
      />
      <div className="note-compose-actions">
        <button
          className="btn btn-primary"
          disabled={saving || draft.trim() === ""}
          onClick={async () => {
            setSaving(true);
            const saved = await onSave(draft);
            setSaving(false);
            if (saved) {
              setDraft("");
              setOpen(false);
            }
          }}
        >
          Save note
        </button>
        <button
          className="btn btn-quiet"
          onClick={() => {
            setOpen(false);
            setDraft("");
          }}
        >
          Cancel
        </button>
      </div>
    </div>
  );
}
