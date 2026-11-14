import { useState } from "react";
import type { CollectionEntry, CollectionField } from "../../lib/ipc";
import { choiceOf, linkId } from "./model";

/** Text-like fields keep a draft while typing and commit on blur or Enter. */
function DraftInput({
  value,
  commit,
  type = "text",
  placeholder,
  ariaLabel,
  className = "",
}: {
  value: string;
  commit: (value: string) => void;
  type?: "text" | "number" | "url" | "date" | "datetime-local";
  placeholder?: string;
  ariaLabel: string;
  className?: string;
}) {
  const [draft, setDraft] = useState(value);
  const done = () => {
    if (draft !== value) commit(draft);
  };
  return (
    <input
      className={`cell-input ${className}`}
      type={type}
      value={draft}
      placeholder={placeholder}
      aria-label={ariaLabel}
      spellCheck={false}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={done}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          event.currentTarget.blur();
        }
        if (event.key === "Escape") {
          setDraft(value);
          event.currentTarget.blur();
        }
      }}
    />
  );
}

function MultiSelect({
  field,
  value,
  onChange,
}: {
  field: CollectionField;
  value: unknown;
  onChange: (value: unknown) => void;
}) {
  const chosen = Array.isArray(value) ? value.map(String) : [];
  const label =
    chosen.length === 0
      ? "—"
      : chosen
          .map((id) => choiceOf(field, id)?.name ?? id)
          .join(", ");
  return (
    <details className="cell-multi">
      <summary className="cell-multi-summary">{label}</summary>
      <div className="cell-multi-menu" role="group" aria-label={field.name}>
        {field.options.choices.map((choice) => {
          const checked = chosen.includes(choice.id);
          return (
            <label key={choice.id} className="cell-multi-choice">
              <input
                type="checkbox"
                checked={checked}
                onChange={() => {
                  const next = checked
                    ? chosen.filter((id) => id !== choice.id)
                    : [...chosen, choice.id];
                  onChange(next);
                }}
              />
              <span>{choice.name}</span>
            </label>
          );
        })}
        {field.options.choices.length === 0 && <p className="inspector-none">No choices yet.</p>}
      </div>
    </details>
  );
}

/**
 * The editor for one cell, used both in a table row and above an entry's text.
 * Every control commits one typed value; a null clears the cell.
 */
export function FieldInput({
  field,
  value,
  linkChoices,
  onChange,
  compact = false,
}: {
  field: CollectionField;
  value: unknown;
  linkChoices: CollectionEntry[];
  onChange: (value: unknown) => void;
  compact?: boolean;
}) {
  const className = compact ? "cell cell-compact" : "cell cell-wide";
  switch (field.type) {
    case "number": {
      const current = typeof value === "number" ? String(value) : "";
      return (
        <div className={className}>
          <DraftInput
            key={`${field.id}:${current}`}
            type="number"
            value={current}
            ariaLabel={field.name}
            commit={(text) => {
              const trimmed = text.trim();
              if (!trimmed) return onChange(null);
              const number = Number(trimmed);
              if (Number.isFinite(number)) onChange(number);
            }}
          />
        </div>
      );
    }
    case "date": {
      const current = typeof value === "string" ? value : "";
      const withTime = field.options.include_time;
      return (
        <div className={className}>
          <DraftInput
            key={`${field.id}:${current}:${withTime}`}
            type={withTime ? "datetime-local" : "date"}
            value={withTime ? current.slice(0, 16) : current}
            ariaLabel={field.name}
            commit={(text) => onChange(text.trim() ? text.trim() : null)}
          />
        </div>
      );
    }
    case "checkbox":
      return (
        <div className={className}>
          <input
            className="cell-check"
            type="checkbox"
            checked={value === true}
            aria-label={field.name}
            onChange={(event) => onChange(event.target.checked)}
          />
        </div>
      );
    case "select":
      if (!compact) {
        const currentId = typeof value === "string" ? value : "";
        return (
          <div className={className}>
            <div className="cell-chips" role="group" aria-label={field.name}>
              {field.options.choices.map((choice) => (
                <button
                  key={choice.id}
                  className="choice-chip"
                  data-active={currentId === choice.id || undefined}
                  aria-pressed={currentId === choice.id}
                  onClick={() => onChange(currentId === choice.id ? null : choice.id)}
                >
                  <span className="choice-dot" data-color={choice.color} aria-hidden="true" />
                  {choice.name}
                </button>
              ))}
              {field.options.choices.length === 0 && (
                <span className="inspector-none">No choices yet.</span>
              )}
            </div>
          </div>
        );
      }
      return (
        <div className={className}>
          <select
            className="cell-select"
            value={typeof value === "string" ? value : ""}
            aria-label={field.name}
            onChange={(event) => onChange(event.target.value || null)}
          >
            <option value="">—</option>
            {field.options.choices.map((choice) => (
              <option key={choice.id} value={choice.id}>
                {choice.name}
              </option>
            ))}
          </select>
        </div>
      );
    case "multi_select":
      return (
        <div className={className}>
          <MultiSelect field={field} value={value} onChange={onChange} />
        </div>
      );
    case "link": {
      const choices = field.linkCollectionId
        ? linkChoices.filter((entry) => entry.collectionId === field.linkCollectionId)
        : linkChoices;
      const current = linkId(value);
      return (
        <div className={className}>
          <select
            className="cell-select"
            value={current}
            aria-label={field.name}
            onChange={(event) => onChange(event.target.value || null)}
          >
            <option value="">—</option>
            {choices.map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.title || "Untitled"}
              </option>
            ))}
          </select>
        </div>
      );
    }
    case "url": {
      const current = typeof value === "string" ? value : "";
      return (
        <div className={className}>
          <DraftInput
            key={`${field.id}:${current}`}
            type="url"
            value={current}
            placeholder="https://"
            ariaLabel={field.name}
            commit={(text) => onChange(text.trim() ? text.trim() : null)}
          />
        </div>
      );
    }
    default: {
      const current = typeof value === "string" ? value : "";
      return (
        <div className={className}>
          <DraftInput
            key={`${field.id}:${current}`}
            value={current}
            ariaLabel={field.name}
            commit={(text) => onChange(text.trim() ? text : null)}
          />
        </div>
      );
    }
  }
}
