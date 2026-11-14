import { useEffect, useState } from "react";
import { PageIcon } from "../features/life/PageIcon";
import { keySubtitle, kindLabel } from "../features/keys/keysModel";
import type {
  DocumentHit,
  DocumentSemanticHit,
  KeyItem,
  SearchHit,
  SemanticHit,
} from "../lib/ipc";
import { shortSnippet } from "../lib/semantic";
import { Icon } from "./Icon";

export interface PaletteItem {
  id: string;
  /** Heading the item is listed under. */
  group: string;
  label: string;
  /** Shortcut shown on the right, keys separated by spaces. */
  keys?: string;
  /** A page's icon, shown before its title. */
  icon?: string | null;
  run: () => void;
}

interface Props {
  items: PaletteItem[];
  onClose: () => void;
  placeholder?: string;
  /** With nothing typed, list every item (a picker) and not just a few. */
  showAll?: boolean;
  /** Searches inside page content; results are listed under "In pages". */
  search?: (query: string) => Promise<SearchHit[]>;
  /** Searches by meaning; results are listed under "By meaning". */
  semanticSearch?: (query: string) => Promise<SemanticHit[]>;
  /** Searches Keys; results get their own group and only open the item. */
  keySearch?: (query: string) => Promise<KeyItem[]>;
  /** Searches document names and extracted text. */
  documentSearch?: (query: string) => Promise<DocumentHit[]>;
  /** Searches documents by meaning, listed beside page hits. */
  documentSemanticSearch?: (query: string) => Promise<DocumentSemanticHit[]>;
  onOpenPage?: (pageId: string) => void;
  onOpenKey?: (keyId: string) => void;
  onOpenDocument?: (documentId: string) => void;
}

interface Entry extends PaletteItem {
  snippet?: string | SearchHit["snippet"];
}

const MAX_PAGES_WHEN_EMPTY = 6;
const MAX_RESULTS = 40;
const SEARCH_DELAY_MS = 140;
const SEMANTIC_DELAY_MS = 220;
const KEY_DELAY_MS = 160;

/** Items whose label contains every word typed. */
function filter(items: PaletteItem[], query: string, showAll: boolean): PaletteItem[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) {
    if (showAll) return items.slice(0, MAX_RESULTS);
    const pages = items.filter((item) => item.group === "Pages").slice(0, MAX_PAGES_WHEN_EMPTY);
    return [...pages, ...items.filter((item) => item.group !== "Pages")];
  }
  return items
    .filter((item) => words.every((word) => item.label.toLowerCase().includes(word)))
    .slice(0, MAX_RESULTS);
}

export function CommandPalette({
  items,
  onClose,
  placeholder,
  showAll = false,
  search,
  semanticSearch,
  keySearch,
  documentSearch,
  documentSemanticSearch,
  onOpenPage,
  onOpenKey,
  onOpenDocument,
}: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [byMeaning, setByMeaning] = useState(false);
  const [found, setFound] = useState<{ query: string; hits: SearchHit[] }>({ query: "", hits: [] });
  const [semantic, setSemantic] = useState<{ query: string; hits: SemanticHit[] }>({
    query: "",
    hits: [],
  });
  const [keys, setKeys] = useState<{ query: string; hits: KeyItem[] }>({ query: "", hits: [] });
  const [files, setFiles] = useState<{ query: string; hits: DocumentHit[] }>({ query: "", hits: [] });
  const [fileMeaning, setFileMeaning] = useState<{ query: string; hits: DocumentSemanticHit[] }>({
    query: "",
    hits: [],
  });

  const wanted = query.trim();
  useEffect(() => {
    if (byMeaning || !search || wanted.length < 2) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      search(wanted).then(
        (hits) => {
          if (!cancelled) setFound({ query: wanted, hits });
        },
        () => undefined,
      );
    }, SEARCH_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [byMeaning, search, wanted]);

  useEffect(() => {
    if (!byMeaning || !semanticSearch || wanted.length < 2) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      semanticSearch(wanted).then(
        (hits) => {
          if (!cancelled) setSemantic({ query: wanted, hits });
        },
        () => {
          // A model that is not set up simply finds nothing here.
          if (!cancelled) setSemantic({ query: wanted, hits: [] });
        },
      );
    }, SEMANTIC_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [byMeaning, semanticSearch, wanted]);

  // Keys have their own query. It searches labels only, never a secret, and
  // opening one just opens the item.
  useEffect(() => {
    if (!keySearch || wanted.length < 2) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      keySearch(wanted).then(
        (hits) => {
          if (!cancelled) setKeys({ query: wanted, hits });
        },
        () => {
          if (!cancelled) setKeys({ query: wanted, hits: [] });
        },
      );
    }, KEY_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [keySearch, wanted]);

  // Documents have their own indexes: words in the name or extracted text, and
  // the same "by meaning" switch as pages.
  useEffect(() => {
    if (!documentSearch || wanted.length < 2) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      documentSearch(wanted).then(
        (hits) => {
          if (!cancelled) setFiles({ query: wanted, hits });
        },
        () => {
          if (!cancelled) setFiles({ query: wanted, hits: [] });
        },
      );
    }, SEARCH_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [documentSearch, wanted]);

  useEffect(() => {
    if (!byMeaning || !documentSemanticSearch || wanted.length < 2) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      documentSemanticSearch(wanted).then(
        (hits) => {
          if (!cancelled) setFileMeaning({ query: wanted, hits });
        },
        () => {
          if (!cancelled) setFileMeaning({ query: wanted, hits: [] });
        },
      );
    }, SEMANTIC_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [byMeaning, documentSemanticSearch, wanted]);

  const matched = filter(items, query, showAll);
  const titled = new Set(matched.filter((item) => item.group === "Pages").map((item) => item.id));
  // Content hits, minus pages already listed whose only match is the title.
  const hits: Entry[] =
    !byMeaning && wanted.length >= 2 && found.query === wanted
      ? found.hits
          .filter((hit) => !titled.has(hit.page.id) || hit.snippet.some((piece) => piece.match))
          .map((hit) => ({
            id: hit.page.id,
            group: "In pages",
            label: hit.page.title || "Untitled",
            icon: hit.page.icon,
            snippet: hit.snippet,
            run: () => onOpenPage?.(hit.page.id),
          }))
      : [];
  const meaning: Entry[] =
    byMeaning && wanted.length >= 2 && semantic.query === wanted
      ? semantic.hits
          .filter((hit) => !titled.has(hit.page.id))
          .map((hit) => ({
            id: hit.page.id,
            group: "By meaning",
            label: hit.page.title || "Untitled",
            snippet: hit.snippet,
            run: () => onOpenPage?.(hit.page.id),
          }))
      : [];
  const keyEntries: Entry[] =
    wanted.length >= 2 && keys.query === wanted
      ? keys.hits.map((key) => ({
          id: key.id,
          group: "Keys",
          label: key.name || "Untitled",
          snippet: keySubtitle(key) || kindLabel(key.kind),
          run: () => onOpenKey?.(key.id),
        }))
      : [];
  const documentEntries: Entry[] =
    !byMeaning && wanted.length >= 2 && files.query === wanted
      ? files.hits.map((hit) => ({
          id: hit.document.id,
          group: "Documents",
          label: hit.document.name || "Untitled",
          snippet: hit.snippet.split(String.fromCharCode(2)).join("").split(String.fromCharCode(3)).join(""),
          run: () => onOpenDocument?.(hit.document.id),
        }))
      : [];
  const documentMeaning: Entry[] =
    byMeaning && wanted.length >= 2 && fileMeaning.query === wanted
      ? fileMeaning.hits.map((hit) => ({
          id: hit.document.id,
          group: "Documents by meaning",
          label: hit.document.name || "Untitled",
          snippet: hit.snippet,
          run: () => onOpenDocument?.(hit.document.id),
        }))
      : [];
  const results: Entry[] = [
    ...matched.filter((item) => item.group === "Pages"),
    ...hits,
    ...meaning,
    ...keyEntries,
    ...documentEntries,
    ...documentMeaning,
    ...matched.filter((item) => item.group !== "Pages"),
  ];
  const active = Math.min(index, Math.max(results.length - 1, 0));

  const run = (item: PaletteItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  const label = byMeaning
    ? "Describe what the page or document is about"
    : (placeholder ?? "Find a page or document, search inside them, or run a command");

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="palette" role="dialog" aria-label={label} onMouseDown={(event) => event.stopPropagation()}>
        <label className="palette-field">
          <Icon name="search" />
          <input
            autoFocus
            value={query}
            placeholder={label}
            aria-label={label}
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
          {semanticSearch && (
            <button
              type="button"
              className="palette-mode"
              aria-pressed={byMeaning}
              title="Find pages by what they mean, not by the words they contain"
              onClick={() => {
                setByMeaning((current) => !current);
                setIndex(0);
              }}
            >
              By meaning
            </button>
          )}
        </label>
        <ul className="palette-list" role="listbox">
          {results.length === 0 && (
            <li className="palette-empty">
              {byMeaning ? `Nothing means “${query}” yet` : `Nothing matches “${query}”`}
            </li>
          )}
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
                <span className="palette-label">
                  {item.icon && <PageIcon icon={item.icon} className="palette-icon" />}
                  {item.label}
                  {item.snippet && (
                    <span className="palette-snippet">
                      {typeof item.snippet === "string"
                        ? shortSnippet(item.snippet)
                        : item.snippet.map((piece, i) =>
                            piece.match ? <mark key={i}>{piece.text}</mark> : piece.text,
                          )}
                    </span>
                  )}
                </span>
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
