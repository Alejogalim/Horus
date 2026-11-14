import { useState } from "react";
import { Icon } from "../../components/Icon";
import type {
  CollectionEntry,
  CollectionField,
  CollectionView,
  FieldType,
  Filter,
  FilterCondition,
  SortKey,
} from "../../lib/ipc";
import {
  emptyConditionValue,
  opNeedsValue,
  opsFor,
} from "./model";

interface Props {
  fields: CollectionField[];
  views: CollectionView[];
  activeViewId: string | null;
  filter: Filter | null;
  sort: SortKey[];
  kind: "table" | "board";
  groupFieldId: string | null;
  linkChoices: CollectionEntry[];
  onApplyView: (id: string | null) => void;
  onFilter: (filter: Filter | null) => void;
  onSort: (sort: SortKey[]) => void;
  onKind: (kind: "table" | "board") => void;
  onGroup: (fieldId: string | null) => void;
  onSaveView: (name: string) => void;
  onDeleteView: (id: string) => void;
}

function fieldType(fields: CollectionField[], id: string | undefined): FieldType {
  if (!id) return "text";
  return fields.find((field) => field.id === id)?.type ?? "text";
}

function ConditionValue({
  fields,
  fieldId,
  op,
  value,
  linkChoices,
  onChange,
}: {
  fields: CollectionField[];
  fieldId: string | undefined;
  op: string;
  value: unknown;
  linkChoices: CollectionEntry[];
  onChange: (value: unknown) => void;
}) {
  const field = fields.find((candidate) => candidate.id === fieldId);
  const type = field?.type ?? "text";
  if (!opNeedsValue(op)) return null;
  if (type === "select" || type === "multi_select") {
    return (
      <select
        className="view-input"
        value={typeof value === "string" ? value : ""}
        aria-label="Value"
        onChange={(event) => onChange(event.target.value)}
      >
        <option value="">Choose…</option>
        {field?.options.choices.map((choice) => (
          <option key={choice.id} value={choice.id}>
            {choice.name}
          </option>
        ))}
      </select>
    );
  }
  if (type === "link") {
    const choices = field?.linkCollectionId
      ? linkChoices.filter((entry) => entry.collectionId === field.linkCollectionId)
      : linkChoices;
    return (
      <select
        className="view-input"
        value={typeof value === "string" ? value : ""}
        aria-label="Entry"
        onChange={(event) => onChange(event.target.value)}
      >
        <option value="">Choose…</option>
        {choices.map((entry) => (
          <option key={entry.id} value={entry.id}>
            {entry.title || "Untitled"}
          </option>
        ))}
      </select>
    );
  }
  return (
    <input
      className="view-input"
      type={type === "number" ? "number" : type === "date" ? "date" : "text"}
      value={typeof value === "number" ? String(value) : typeof value === "string" ? value : ""}
      aria-label="Value"
      onChange={(event) => onChange(type === "number" ? Number(event.target.value) : event.target.value)}
    />
  );
}

/** Filters, sorting, the saved views and the table/board switch. */
export function ViewBar({
  fields,
  views,
  activeViewId,
  filter,
  sort,
  kind,
  groupFieldId,
  linkChoices,
  onApplyView,
  onFilter,
  onSort,
  onKind,
  onGroup,
  onSaveView,
  onDeleteView,
}: Props) {
  const [fieldKey, setFieldKey] = useState("");
  const [op, setOp] = useState("contains");
  const [value, setValue] = useState<unknown>("");
  const [sortField, setSortField] = useState("");
  const [viewName, setViewName] = useState("");

  const conditions = filter?.conditions ?? [];
  const match = filter?.match ?? "and";

  const chooseField = (key: string) => {
    setFieldKey(key);
    const type = fieldType(fields, key);
    const nextOp = opsFor(type)[0] ?? "contains";
    setOp(nextOp);
    setValue(emptyConditionValue(nextOp));
  };

  const addFilter = () => {
    const condition: FilterCondition = {
      op,
      value: opNeedsValue(op) ? value : null,
    };
    if (fieldKey) condition.field_id = fieldKey;
    onFilter({ match, conditions: [...conditions, condition] });
  };

  const removeCondition = (index: number) => {
    const next = conditions.filter((_, at) => at !== index);
    onFilter(next.length === 0 ? null : { match, conditions: next });
  };

  const addSort = () => {
    if (sort.some((key) => (key.field_id ?? "") === sortField)) return;
    onSort([
      ...sort,
      { field_id: sortField || null, direction: "asc" } as SortKey,
    ]);
  };

  const selectFields = fields.filter((field) => field.type === "select");

  return (
    <div className="view-bar">
      <div className="view-tabs" role="tablist" aria-label="Saved views">
        <button
          className="view-tab"
          data-active={!activeViewId || undefined}
          onClick={() => onApplyView(null)}
        >
          All entries
        </button>
        {views.map((view) => (
          <button
            key={view.id}
            className="view-tab"
            data-active={activeViewId === view.id || undefined}
            onClick={() => onApplyView(view.id)}
          >
            {view.name}
          </button>
        ))}
        <span className="view-save">
          <input
            className="view-input"
            value={viewName}
            placeholder={activeViewId ? "Update the saved view" : "Name this view"}
            aria-label="View name"
            onChange={(event) => setViewName(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && viewName.trim()) {
                onSaveView(viewName.trim());
                setViewName("");
              }
            }}
          />
          <button
            className="btn btn-quiet"
            disabled={!viewName.trim()}
            onClick={() => {
              onSaveView(viewName.trim());
              setViewName("");
            }}
          >
            <Icon name="check" />
            {activeViewId ? "Save" : "Save view"}
          </button>
          {activeViewId && (
            <button
              className="row-btn row-btn-danger"
              title="Delete this saved view"
              onClick={() => onDeleteView(activeViewId)}
            >
              <Icon name="trash" />
              <span className="sr-only">Delete saved view</span>
            </button>
          )}
        </span>
      </div>

      <div className="view-controls">
        <span className="view-group" aria-label="Filter">
          <span className="view-label">Filter</span>
          {conditions.length > 1 && (
            <select
              className="view-input"
              value={match}
              aria-label="Combine filters"
              onChange={(event) =>
                onFilter({
                  match: event.target.value === "or" ? "or" : "and",
                  conditions,
                })
              }
            >
              <option value="and">all</option>
              <option value="or">any</option>
            </select>
          )}
          {conditions.map((condition, index) => {
            const field = fields.find((candidate) => candidate.id === condition.field_id);
            return (
              <span key={index} className="filter-chip">
                {field?.name ?? "Title"} {condition.op.replaceAll("_", " ")}
                {opNeedsValue(condition.op) && condition.value !== null && condition.value !== "" && (
                  <span className="filter-value">
                    {" "}
                    {String(
                      field?.options.choices.find((choice) => choice.id === condition.value)?.name ??
                        (linkChoices.find((entry) => entry.id === condition.value)?.title ??
                          condition.value),
                    )}
                  </span>
                )}
                <button className="row-btn" title="Remove filter" onClick={() => removeCondition(index)}>
                  <Icon name="close" />
                  <span className="sr-only">Remove filter</span>
                </button>
              </span>
            );
          })}
          <span className="view-add">
            <select
              className="view-input"
              value={fieldKey}
              aria-label="Filter field"
              onChange={(event) => chooseField(event.target.value)}
            >
              <option value="">Title</option>
              {fields.map((field) => (
                <option key={field.id} value={field.id}>
                  {field.name}
                </option>
              ))}
            </select>
            <select
              className="view-input"
              value={op}
              aria-label="Filter operator"
              onChange={(event) => {
                setOp(event.target.value);
                setValue(emptyConditionValue(event.target.value));
              }}
            >
              {opsFor(fieldType(fields, fieldKey)).map((candidate) => (
                <option key={candidate} value={candidate}>
                  {candidate.replaceAll("_", " ")}
                </option>
              ))}
            </select>
            <ConditionValue
              fields={fields}
              fieldId={fieldKey || undefined}
              op={op}
              value={value}
              linkChoices={linkChoices}
              onChange={setValue}
            />
            <button className="btn btn-quiet" onClick={addFilter}>
              Add
            </button>
          </span>
        </span>

        <span className="view-group">
          <span className="view-label">Sort</span>
          {sort.map((key, index) => {
            const field = fields.find((candidate) => candidate.id === key.field_id);
            return (
              <span key={index} className="filter-chip">
                {field?.name ?? "Title"} · {key.direction}
                <button
                  className="row-btn"
                  title="Remove sort"
                  onClick={() => onSort(sort.filter((_, at) => at !== index))}
                >
                  <Icon name="close" />
                  <span className="sr-only">Remove sort</span>
                </button>
              </span>
            );
          })}
          <span className="view-add">
            <select
              className="view-input"
              value={sortField}
              aria-label="Sort field"
              onChange={(event) => setSortField(event.target.value)}
            >
              <option value="">Title</option>
              {fields.map((field) => (
                <option key={field.id} value={field.id}>
                  {field.name}
                </option>
              ))}
            </select>
            <button className="btn btn-quiet" onClick={addSort}>
              Add
            </button>
          </span>
        </span>

        <span className="view-group view-kind">
          <button
            className="view-tab"
            data-active={kind === "table" || undefined}
            onClick={() => onKind("table")}
          >
            Table
          </button>
          <button
            className="view-tab"
            data-active={kind === "board" || undefined}
            onClick={() => onKind("board")}
          >
            Board
          </button>
          {kind === "board" && (
            <select
              className="view-input"
              value={groupFieldId ?? ""}
              aria-label="Group the board by"
              onChange={(event) => onGroup(event.target.value || null)}
            >
              <option value="">Group by…</option>
              {selectFields.map((field) => (
                <option key={field.id} value={field.id}>
                  {field.name}
                </option>
              ))}
            </select>
          )}
        </span>
      </div>
    </div>
  );
}
