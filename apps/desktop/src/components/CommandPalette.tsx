import { useState } from "react";
import { Icon } from "./Icon";

export interface PaletteItem {
  id: string;
  group: "Pages" | "Actions";
  label: string;
  /** Shortcut shown on the right, keys separated by spaces. */
  keys?: string;
  run: () => void;
}

interface Props {
  items: PaletteItem[];
  onClose: () => void;
}

const MAX_PAGES_WHEN_EMPTY = 6;
const MAX_RESULTS = 40;

/** Items whose label contains every word typed. */
function filter(items: PaletteItem[], query: string): PaletteItem[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) {
    const pages = items.filter((item) => item.group === "Pages").slice(0, MAX_PAGES_WHEN_EMPTY);
    return [...pages, ...items.filter((item) => item.group === "Actions")];
  }
  return items
    .filter((item) => words.every((word) => item.label.toLowerCase().includes(word)))
    .slice(0, MAX_RESULTS);
}

export function CommandPalette({ items, onClose }: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const results = filter(items, query);
  const active = Math.min(index, Math.max(results.length - 1, 0));

  const run = (item: PaletteItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="palette"
        role="dialog"
        aria-label="Search and commands"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <label className="palette-field">
          <Icon name="search" />
          <input
            autoFocus
            value={query}
            placeholder="Find a page or run a command"
            aria-label="Find a page or run a command"
            spellCheck={false}
            onChange={(event) => {
              setQuery(event.target.value);
              setIndex(0);
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                const step = event.key === "ArrowDown" ? 1 : -1;
                if (results.length > 0) setIndex((active + step + results.length) % results.length);
              } else if (event.key === "Enter") {
                event.preventDefault();
                run(results[active]);
              }
            }}
          />
        </label>
        <ul className="palette-list" role="listbox">
          {results.length === 0 && <li className="palette-empty">Nothing matches “{query}”</li>}
          {results.map((item, position) => (
            <li key={`${item.group}-${item.id}`}>
              {(position === 0 || results[position - 1]?.group !== item.group) && (
                <p className="palette-group">{item.group}</p>
              )}
              <button
                role="option"
                aria-selected={position === active}
                className="palette-item"
                ref={position === active ? (element) => element?.scrollIntoView({ block: "nearest" }) : undefined}
                onMouseMove={() => setIndex(position)}
                onClick={() => run(item)}
              >
                <span className="palette-label">{item.label}</span>
                {item.keys && (
                  <span className="keys">
                    {item.keys.split(" ").map((key) => (
                      <kbd key={key}>{key}</kbd>
                    ))}
                  </span>
                )}
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
