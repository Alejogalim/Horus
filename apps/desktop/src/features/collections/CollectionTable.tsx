import { useState } from "react";
import { Icon } from "../../components/Icon";
import type { CollectionEntry, CollectionField } from "../../lib/ipc";
import { displayValue, groupEntriesByChoice } from "./model";
import { FieldInput } from "./Fields";

interface Props {
  fields: CollectionField[];
  entries: CollectionEntry[];
  kind: "table" | "board";
  groupFieldId: string | null;
  linkChoices: CollectionEntry[];
  onOpenEntry: (entryId: string) => void;
  onNewEntry: () => void;
  onSaveValue: (entryId: string, fieldId: string, value: unknown) => void;
}

/** The table view: a title column, then one editable cell per field. */
export function CollectionTable({
  fields,
  entries,
  kind,
  groupFieldId,
  linkChoices,
  onOpenEntry,
  onNewEntry,
  onSaveValue,
}: Props) {
  if (kind === "board") {
    return (
      <Board
        fields={fields}
        entries={entries}
        kind={kind}
        groupFieldId={groupFieldId}
        linkChoices={linkChoices}
        onOpenEntry={onOpenEntry}
        onNewEntry={onNewEntry}
        onSaveValue={onSaveValue}
      />
    );
  }
  return (
    <div className="collection-table-wrap">
      <table className="collection-table">
        <thead>
          <tr>
            <th className="collection-title-col">Title</th>
            {fields.map((field) => (
              <th key={field.id}>{field.name}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {entries.map((entry) => (
            <tr key={entry.id}>
              <td className="collection-title-col">
                <button className="entry-link" onClick={() => onOpenEntry(entry.id)}>
                  {entry.title || "Untitled"}
                </button>
              </td>
              {fields.map((field) => (
                <td key={field.id}>
                  <FieldInput
                    field={field}
                    value={entry.values[field.id]}
                    linkChoices={linkChoices}
                    compact
                    onChange={(value) => onSaveValue(entry.id, field.id, value)}
                  />
                </td>
              ))}
            </tr>
          ))}
          <tr className="collection-new-row">
            <td className="collection-title-col" colSpan={Math.max(fields.length + 1, 1)}>
              <button className="collection-new" onClick={onNewEntry}>
                <Icon name="plus" />
                New entry
              </button>
            </td>
          </tr>
        </tbody>
      </table>
      {entries.length === 0 && (
        <p className="collection-empty">Nothing here yet. Add the first entry, or import a CSV.</p>
      )}
    </div>
  );
}

/** The board view: columns by choice, with drag between them. */
function Board({
  fields,
  entries,
  groupFieldId,
  linkChoices,
  onOpenEntry,
  onNewEntry,
  onSaveValue,
}: Props) {
  const [dragging, setDragging] = useState<string | null>(null);
  const field = fields.find((candidate) => candidate.id === groupFieldId);
  if (!field || field.type !== "select") {
    return (
      <p className="collection-empty">
        Choose a select field to group the board. {entries.length} entries are in this list.
      </p>
    );
  }
  const columns = groupEntriesByChoice(field, entries);
  return (
    <>
      <div className="board">
        {columns.map((column) => (
          <div
            key={column.id ?? "none"}
            className="board-column"
            data-color={column.color}
            onDragOver={(event) => event.preventDefault()}
            onDrop={(event) => {
              event.preventDefault();
              const entryId = event.dataTransfer.getData("text/entry");
              setDragging(null);
              if (entryId) onSaveValue(entryId, field.id, column.id);
            }}
          >
            <header className="board-head">
              <span className="board-dot" data-color={column.color} aria-hidden="true" />
              <span className="board-title">{column.name}</span>
              <span className="board-count">{column.entries.length}</span>
            </header>
            <ul className="board-list">
              {column.entries.map((entry) => (
                <li key={entry.id}>
                  <button
                    className="board-card"
                    draggable
                    data-dragging={dragging === entry.id || undefined}
                    onDragStart={(event) => {
                      event.dataTransfer.setData("text/entry", entry.id);
                      event.dataTransfer.effectAllowed = "move";
                      setDragging(entry.id);
                    }}
                    onDragEnd={() => setDragging(null)}
                    onClick={() => onOpenEntry(entry.id)}
                  >
                    <span className="board-card-title">{entry.title || "Untitled"}</span>
                    {fields
                      .filter((candidate) => candidate.id !== field.id)
                      .slice(0, 2)
                      .map((candidate) => {
                        const text = displayValue(candidate, entry.values[candidate.id]);
                        return text ? (
                          <span key={candidate.id} className="board-card-meta">
                            {text}
                          </span>
                        ) : null;
                      })}
                  </button>
                </li>
              ))}
              {column.id === null && column.entries.length === 0 && (
                <li className="board-hint">Drop an entry here to clear its {field.name.toLowerCase()}.</li>
              )}
            </ul>
          </div>
        ))}
      </div>
      <button className="collection-new board-new" onClick={onNewEntry}>
        <Icon name="plus" />
        New entry
      </button>
      <p className="collection-empty">{entries.length === 0 ? "The board is empty." : `${entries.length} entries across ${columns.length} columns.`}</p>
      <span className="sr-only">{linkChoices.length} linkable entries</span>
    </>
  );
}
