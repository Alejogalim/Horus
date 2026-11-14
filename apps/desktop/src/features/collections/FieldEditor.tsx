import { useState, type FormEventHandler } from "react";
import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type Choice,
  type Collection,
  type CollectionField,
  type FieldType,
} from "../../lib/ipc";
import { Confirm } from "./Confirm";
import { CHOICE_COLORS, FIELD_TYPES, FIELD_TYPE_LABEL, choiceSlug } from "./model";

interface Props {
  collection: Collection;
  fields: CollectionField[];
  collections: Collection[];
  onClose: () => void;
  onChanged: () => void;
  onReport: (message: string) => void;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError && error.code === "invalid_input" ? error.message : fallback;
}

/** One field: rename, choices, its link target, the date switch, reorder, delete. */
function FieldRow({
  field,
  index,
  total,
  collections,
  onMove,
  onChanged,
  onReport,
}: {
  field: CollectionField;
  index: number;
  total: number;
  collections: Collection[];
  onMove: (from: number, to: number) => void;
  onChanged: () => void;
  onReport: (message: string) => void;
}) {
  const [name, setName] = useState(field.name);
  const [choices, setChoices] = useState<Choice[]>(field.options.choices);
  const [includeTime, setIncludeTime] = useState(field.options.include_time);
  const [linkTarget, setLinkTarget] = useState(field.linkCollectionId ?? "");
  const [busy, setBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const save = async (overrides?: {
    name?: string;
    choices?: Choice[];
    includeTime?: boolean;
    linkTarget?: string;
  }) => {
    const nextName = overrides?.name ?? name;
    const nextChoices = overrides?.choices ?? choices;
    const nextInclude = overrides?.includeTime ?? includeTime;
    const nextLink = overrides?.linkTarget ?? linkTarget;
    if (!nextName.trim()) return;
    setBusy(true);
    try {
      await ipc.collectionFieldUpdate(
        field.id,
        nextName.trim(),
        { choices: nextChoices, include_time: nextInclude },
        nextLink || null,
      );
      onChanged();
    } catch (error) {
      onReport(messageOf(error, "That field couldn't be saved."));
    } finally {
      setBusy(false);
    }
  };

  const addChoice = () => {
    const name = "New choice";
    const taken = choices.map((choice) => choice.id);
    setChoices([
      ...choices,
      {
        id: choiceSlug(name, taken),
        name,
        color: CHOICE_COLORS[choices.length % CHOICE_COLORS.length] ?? "stone",
      },
    ]);
  };

  return (
    <li className="field-row">
      <div className="field-row-head">
        <span className="field-kind">{FIELD_TYPE_LABEL[field.type]}</span>
        <input
          className="field-input field-name-input"
          value={name}
          aria-label={`Name of ${field.name}`}
          maxLength={120}
          onChange={(event) => setName(event.target.value)}
          onBlur={() => {
            if (name.trim() && name !== field.name) void save();
          }}
        />
        <span className="field-row-actions">
          <button
            className="row-btn"
            title="Move up"
            disabled={index === 0 || busy}
            onClick={() => onMove(index, index - 1)}
          >
            <Icon name="chevron" />
            <span className="sr-only">Move {field.name} up</span>
          </button>
          <button
            className="row-btn field-down"
            title="Move down"
            disabled={index === total - 1 || busy}
            onClick={() => onMove(index, index + 1)}
          >
            <Icon name="chevron" />
            <span className="sr-only">Move {field.name} down</span>
          </button>
          <button
            className="row-btn row-btn-danger"
            title="Delete this field and its values"
            disabled={busy}
            onClick={() => setConfirmDelete(true)}
          >
            <Icon name="trash" />
            <span className="sr-only">Delete {field.name}</span>
          </button>
        </span>
      </div>

      {(field.type === "select" || field.type === "multi_select") && (
        <div className="field-choices">
          <span className="field-hint">Choices. Renaming one keeps its values.</span>
          <ul className="choice-list">
            {choices.map((choice, choiceIndex) => (
              <li key={choice.id} className="choice-row">
                <span className="choice-dot" data-color={choice.color} aria-hidden="true" />
                <input
                  className="field-input"
                  value={choice.name}
                  aria-label="Choice name"
                  onChange={(event) =>
                    setChoices(
                      choices.map((candidate, at) =>
                        at === choiceIndex ? { ...candidate, name: event.target.value } : candidate,
                      ),
                    )
                  }
                />
                <select
                  className="field-input choice-color"
                  value={choice.color}
                  aria-label="Choice colour"
                  onChange={(event) =>
                    setChoices(
                      choices.map((candidate, at) =>
                        at === choiceIndex ? { ...candidate, color: event.target.value } : candidate,
                      ),
                    )
                  }
                >
                  {CHOICE_COLORS.map((color) => (
                    <option key={color} value={color}>
                      {color}
                    </option>
                  ))}
                </select>
                <button
                  className="row-btn row-btn-danger"
                  title="Remove this choice"
                  onClick={() => setChoices(choices.filter((_, at) => at !== choiceIndex))}
                >
                  <Icon name="close" />
                  <span className="sr-only">Remove {choice.name}</span>
                </button>
              </li>
            ))}
          </ul>
          <div className="choice-actions">
            <button className="btn btn-quiet" onClick={addChoice} disabled={busy}>
              <Icon name="plus" />
              Add choice
            </button>
            <button className="btn btn-quiet" onClick={() => void save()} disabled={busy}>
              Save choices
            </button>
          </div>
        </div>
      )}

      {field.type === "date" && (
        <label className="app-check field-option">
          <input
            type="checkbox"
            checked={includeTime}
            onChange={(event) => {
              setIncludeTime(event.target.checked);
              void save({ includeTime: event.target.checked });
            }}
          />
          <span className="field-hint">Include a time, not just a day</span>
        </label>
      )}

      {confirmDelete && (
        <Confirm
          title={`Delete “${field.name}”?`}
          text="Every value in this field is removed. The entries and their text stay."
          confirmLabel="Delete field"
          onConfirm={() => {
            setConfirmDelete(false);
            setBusy(true);
            ipc
              .collectionFieldDelete(field.id)
              .then(onChanged, () => onReport("That field couldn't be deleted."))
              .finally(() => setBusy(false));
          }}
          onCancel={() => setConfirmDelete(false)}
        />
      )}

      {field.type === "link" && (
        <label className="field field-option">
          <span className="field-hint">Links to</span>
          <select
            className="field-input"
            value={linkTarget}
            onChange={(event) => {
              setLinkTarget(event.target.value);
              void save({ linkTarget: event.target.value });
            }}
          >
            <option value="">Any entry</option>
            {collections.map((collection) => (
              <option key={collection.id} value={collection.id}>
                {collection.name}
              </option>
            ))}
          </select>
        </label>
      )}
    </li>
  );
}

/** The field manager for one collection. */
export function FieldEditor({
  collection,
  fields,
  collections,
  onClose,
  onChanged,
  onReport,
}: Props) {
  const [name, setName] = useState("");
  const [type, setType] = useState<FieldType>("text");
  const [choicesText, setChoicesText] = useState("");
  const [linkTarget, setLinkTarget] = useState("");
  const [includeTime, setIncludeTime] = useState(false);
  const [busy, setBusy] = useState(false);

  const move = async (from: number, to: number) => {
    if (to < 0 || to >= fields.length) return;
    const ids = fields.map((field) => field.id);
    const [moved] = ids.splice(from, 1);
    if (!moved) return;
    ids.splice(to, 0, moved);
    try {
      await ipc.collectionFieldReorder(collection.id, ids);
      onChanged();
    } catch {
      onReport("The new field order couldn't be saved.");
    }
  };

  const add: FormEventHandler<HTMLFormElement> = (event) => {
    event.preventDefault();
    const wanted = FIELD_TYPES.find((candidate) => candidate.id === type);
    if (!wanted || !name.trim()) return;
    const names = choicesText
      .split(",")
      .map((value) => value.trim())
      .filter(Boolean);
    if ((type === "select" || type === "multi_select") && names.length === 0) {
      onReport("A select field needs at least one choice, separated by commas.");
      return;
    }
    const taken: string[] = [];
    const choices: Choice[] = names.map((choiceName, index) => {
      const id = choiceSlug(choiceName, taken);
      taken.push(id);
      return {
        id,
        name: choiceName,
        color: CHOICE_COLORS[index % CHOICE_COLORS.length] ?? "stone",
      };
    });
    setBusy(true);
    ipc
      .collectionFieldCreate(
        collection.id,
        name.trim(),
        type,
        { choices, include_time: includeTime },
        type === "link" ? linkTarget || null : null,
      )
      .then(
        () => {
          setName("");
          setChoicesText("");
          setIncludeTime(false);
          setLinkTarget("");
          onChanged();
        },
        (error: unknown) => onReport(messageOf(error, "That field couldn't be added.")),
      )
      .finally(() => setBusy(false));
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet panel field-panel"
        role="dialog"
        aria-label={`Fields of ${collection.name}`}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Fields of {collection.name}</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>
        <div className="panel-body">
          <p className="panel-text">
            A field's name and its choices can change at any time; stored values follow the field,
            not its name. A field's type stays, because its values were checked against it.
          </p>
          <ul className="field-list">
            {fields.map((field, index) => (
              <FieldRow
                key={`${field.id}:${field.name}:${JSON.stringify(field.options)}:${field.linkCollectionId ?? ""}`}
                field={field}
                index={index}
                total={fields.length}
                collections={collections}
                onMove={(from, to) => void move(from, to)}
                onChanged={onChanged}
                onReport={onReport}
              />
            ))}
            {fields.length === 0 && (
              <li className="inspector-none">No fields yet. Add the first one below.</li>
            )}
          </ul>

          <form className="panel-form field-add" onSubmit={add}>
            <h3 className="sheet-title">Add a field</h3>
            <label className="field">
              <span className="field-label">Name</span>
              <input
                className="field-input"
                value={name}
                maxLength={120}
                placeholder="Author"
                onChange={(event) => setName(event.target.value)}
                required
              />
            </label>
            <label className="field">
              <span className="field-label">Type</span>
              <select
                className="field-input"
                value={type}
                onChange={(event) => setType(event.target.value as FieldType)}
              >
                {FIELD_TYPES.map((candidate) => (
                  <option key={candidate.id} value={candidate.id}>
                    {candidate.label}
                  </option>
                ))}
              </select>
              <span className="field-hint">{FIELD_TYPES.find((c) => c.id === type)?.hint}</span>
            </label>
            {(type === "select" || type === "multi_select") && (
              <label className="field">
                <span className="field-label">Choices, separated by commas</span>
                <input
                  className="field-input"
                  value={choicesText}
                  placeholder="To read, Reading, Finished"
                  onChange={(event) => setChoicesText(event.target.value)}
                />
              </label>
            )}
            {type === "date" && (
              <label className="app-check">
                <input
                  type="checkbox"
                  checked={includeTime}
                  onChange={(event) => setIncludeTime(event.target.checked)}
                />
                <span className="field-hint">Include a time, not just a day</span>
              </label>
            )}
            {type === "link" && (
              <label className="field">
                <span className="field-label">Links to</span>
                <select
                  className="field-input"
                  value={linkTarget}
                  onChange={(event) => setLinkTarget(event.target.value)}
                >
                  <option value="">Any entry</option>
                  {collections.map((candidate) => (
                    <option key={candidate.id} value={candidate.id}>
                      {candidate.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <div className="app-form-actions">
              <button className="btn btn-primary" type="submit" disabled={busy || !name.trim()}>
                {busy ? "Adding…" : "Add field"}
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
}
