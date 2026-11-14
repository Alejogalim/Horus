/**
 * The project's file tree, on the left of the project page. It reads the
 * folders that `ProjectsScreen` keeps in its `open` map, so a folder opened in
 * the Map is already open here and the other way around.
 */
import type { FileEntry } from "../../lib/ipc";
import { entryNode, projectNode } from "./graphModel";
import { extensionOf, fileKind } from "./files";

/** Rows past this many are not drawn, so a huge folder cannot freeze the page. */
const MAX_ROWS = 2000;

export interface TreeProps {
  projectId: string;
  /** Expanded folders and their contents, shared with the Map. */
  open: Map<string, FileEntry[]>;
  /** The file whose preview is showing, relative to the project root. */
  selected: string | null;
  onToggle: (relDir: string) => void;
  onSelect: (relPath: string) => void;
}

interface Row {
  entry: FileEntry;
  depth: number;
  expanded: boolean;
}

function rowsOf(
  projectId: string,
  open: Map<string, FileEntry[]>,
  relDir: string,
  depth: number,
  rows: Row[],
): void {
  if (rows.length >= MAX_ROWS) return;
  const entries = open.get(relDir ? entryNode(projectId, relDir) : projectNode(projectId));
  if (!entries) return;
  for (const entry of entries) {
    if (rows.length >= MAX_ROWS) return;
    const expanded = entry.isDir && open.has(entryNode(projectId, entry.relPath));
    rows.push({ entry, depth, expanded });
    if (expanded) rowsOf(projectId, open, entry.relPath, depth + 1, rows);
  }
}

export function FileTree({ projectId, open, selected, onToggle, onSelect }: TreeProps) {
  const rows: Row[] = [];
  rowsOf(projectId, open, "", 0, rows);
  const root = open.get(projectNode(projectId));

  if (!root) {
    return (
      <div className="tree-empty">
        <p className="project-none">Reading this folder…</p>
      </div>
    );
  }
  if (root.length === 0) {
    return (
      <div className="tree-empty">
        <p className="project-none">This folder is empty.</p>
      </div>
    );
  }

  return (
    <ul className="tree" role="tree" aria-label="Project files">
      {rows.map(({ entry, depth, expanded }) => {
        const isDir = entry.isDir;
        return (
          <li key={entry.relPath} role="treeitem" aria-expanded={isDir ? expanded : undefined}>
            <button
              type="button"
              className="tree-row"
              data-dir={isDir || undefined}
              aria-current={selected === entry.relPath ? "true" : undefined}
              onClick={() => (isDir ? onToggle(entry.relPath) : onSelect(entry.relPath))}
              title={entry.relPath}
            >
              <span className="tree-lead">
                {Array.from({ length: Math.min(depth, 8) }, (_, level) => (
                  <span key={level} className="tree-guide" aria-hidden="true" />
                ))}
                {isDir ? (
                  <span className="tree-arrow" data-open={expanded || undefined}>
                    <Arrow />
                  </span>
                ) : (
                  <span className="tree-arrow" aria-hidden="true" />
                )}
              </span>
              {isDir ? (
                <span className="tree-icon tree-icon-dir" aria-hidden="true">
                  <FolderGlyph />
                </span>
              ) : (
                <span className={`tree-icon tree-icon-${fileKind(entry.relPath)}`} aria-hidden="true">
                  {extensionOf(entry.relPath).slice(0, 3) || "•"}
                </span>
              )}
              <span className="tree-name">{entry.name}</span>
            </button>
          </li>
        );
      })}
      {rows.length >= MAX_ROWS && <li className="project-foot">Showing the first {MAX_ROWS} entries.</li>}
    </ul>
  );
}

function Arrow() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9 6l6 6-6 6" />
    </svg>
  );
}

function FolderGlyph() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  );
}
