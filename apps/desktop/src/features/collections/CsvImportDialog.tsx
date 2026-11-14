import { useState } from "react";
import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type CollectionField,
  type CsvColumnMapping,
  type CsvImportSummary,
  type CsvPreview,
} from "../../lib/ipc";
import { defaultCsvMapping, mappingIsValid } from "./model";

interface Props {
  preview: CsvPreview;
  /** Null creates a new collection named after the file. */
  collectionId: string | null;
  collectionName: string | null;
  fields: CollectionField[];
  onClose: () => void;
  onImported: (summary: CsvImportSummary) => void;
  onReport: (message: string) => void;
}

function targetOf(mapping: CsvColumnMapping): string {
  if (mapping.target === "existing") return `field:${mapping.field_id ?? ""}`;
  return mapping.target;
}

/** The preview and column mapping shown before a CSV becomes entries. */
export function CsvImportDialog({
  preview,
  collectionId,
  collectionName,
  fields,
  onClose,
  onImported,
  onReport,
}: Props) {
  const [mapping, setMapping] = useState<CsvColumnMapping[]>(() =>
    defaultCsvMapping(preview, fields),
  );
  const [busy, setBusy] = useState(false);

  const update = (column: number, value: string) => {
    setMapping((current) =>
      current.map((entry) => {
        if (entry.column !== column) return entry;
        if (value === "skip" || value === "title") return { column, target: value };
        if (value === "new") {
          return { column, target: "new", name: preview.headers[column] ?? `Column ${column + 1}` };
        }
        return { column, target: "existing", field_id: value.replace("field:", "") };
      }),
    );
  };

  const importing = async () => {
    setBusy(true);
    try {
      const summary = await ipc.collectionCsvImport(preview.token, collectionId, mapping);
      onImported(summary);
    } catch (error) {
      onReport(
        error instanceof IpcCallError && error.code === "invalid_input"
          ? error.message
          : "That file couldn't be imported.",
      );
      setBusy(false);
    }
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet panel csv-panel"
        role="dialog"
        aria-label="Import CSV"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Import {preview.fileName}</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>
        <div className="panel-body">
          <p className="panel-text">
            {preview.hasHeader ? "A header row was found." : "No header row was found; columns are named by position."}{" "}
            Delimiter: {preview.delimiter === "\t" ? "tab" : preview.delimiter}. {preview.totalRows}{" "}
            {preview.totalRows === 1 ? "row" : "rows"}.
            {collectionId === null
              ? " A new collection will be made from this file."
              : ` Importing into ${collectionName ?? "this collection"}.`}
          </p>
          {preview.errors.length > 0 && (
            <ul className="csv-errors">
              {preview.errors.slice(0, 5).map((error, index) => (
                <li key={index} className="notice">
                  <Icon name="alert" />
                  {error}
                </li>
              ))}
            </ul>
          )}

          <div className="csv-mapping">
            {preview.headers.map((header, column) => (
              <label key={column} className="csv-map-row">
                <span className="csv-map-header">{header}</span>
                <select
                  className="field-input"
                  value={targetOf(mapping[column] ?? { column, target: "skip" })}
                  onChange={(event) => update(column, event.target.value)}
                >
                  <option value="skip">Skip this column</option>
                  <option value="title">Use as the entry title</option>
                  {fields.map((field) => (
                    <option key={field.id} value={`field:${field.id}`}>
                      {field.name}
                    </option>
                  ))}
                  <option value="new">Create a field (guess its type)</option>
                </select>
              </label>
            ))}
          </div>

          <div className="csv-preview">
            <table className="collection-table csv-table">
              <thead>
                <tr>
                  {preview.headers.map((header) => (
                    <th key={header}>{header}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {preview.rows.slice(0, 10).map((row, index) => (
                  <tr key={index}>
                    {preview.headers.map((_, column) => (
                      <td key={column}>{row[column] ?? ""}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <div className="app-form-actions">
            <button
              className="btn btn-primary"
              disabled={busy || !mappingIsValid(mapping)}
              onClick={() => void importing()}
            >
              {busy ? "Importing…" : "Import"}
            </button>
            <button className="btn btn-quiet" onClick={onClose} disabled={busy}>
              Cancel
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
