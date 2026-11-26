/**
 * Small, testable helpers for the Documents screens: the folder tree, the
 * descendant rule used when a folder is selected or deleted, and the labels and
 * sizes shown in the list.
 */
import type { DocumentFolder, DocumentItem } from "../../lib/ipc";

export interface FolderNode {
  folder: DocumentFolder;
  depth: number;
}

/** Every folder in display order, nested under its parent. */
export function folderTree(folders: DocumentFolder[]): FolderNode[] {
  const children = new Map<string | null, DocumentFolder[]>();
  for (const folder of folders) {
    const key = folder.parentId;
    children.set(key, [...(children.get(key) ?? []), folder]);
  }
  for (const list of children.values()) {
    list.sort((a, b) => (a.position < b.position ? -1 : a.position > b.position ? 1 : 0));
  }
  const out: FolderNode[] = [];
  const walk = (parentId: string | null, depth: number, seen: Set<string>) => {
    for (const folder of children.get(parentId) ?? []) {
      if (seen.has(folder.id)) continue;
      seen.add(folder.id);
      out.push({ folder, depth });
      walk(folder.id, depth + 1, seen);
    }
  };
  walk(null, 0, new Set());
  // A folder whose parent is missing still belongs on the screen.
  for (const folder of folders) {
    if (!out.some((node) => node.folder.id === folder.id)) {
      out.push({ folder, depth: 0 });
    }
  }
  return out;
}

/** The folder and every folder inside it, for a selection or a delete. */
export function descendantFolderIds(folders: DocumentFolder[], id: string): Set<string> {
  const inside = new Set<string>([id]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const folder of folders) {
      if (folder.parentId && inside.has(folder.parentId) && !inside.has(folder.id)) {
        inside.add(folder.id);
        changed = true;
      }
    }
  }
  return inside;
}

/** "School / Chemistry", or "" for the top level. */
export function folderPath(folders: DocumentFolder[], id: string | null): string {
  if (!id) return "";
  const byId = new Map(folders.map((folder) => [folder.id, folder]));
  const names: string[] = [];
  const seen = new Set<string>();
  let at: string | null = id;
  while (at && !seen.has(at)) {
    seen.add(at);
    const folder = byId.get(at);
    if (!folder) break;
    names.unshift(folder.name);
    at = folder.parentId;
  }
  return names.join(" / ");
}

/** Bytes as a short, readable size. */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "kB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const rounded =
    unit === 0 || value >= 100 ? Math.round(value) : Math.round(value * 10) / 10;
  return `${rounded} ${units[unit]}`;
}

/** The device's own date and time, short. */
export function formatWhen(ms: number): string {
  if (!ms) return "";
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** How much of the original file a version kept. */
export function versionSource(source: DocumentItem["kind"] | string): string {
  switch (source) {
    case "import":
      return "Added to Horus";
    case "external_edit":
      return "Saved from your editor";
    case "horus_editor":
      return "Saved in Horus";
    case "restore":
      return "Restored";
    default:
      return source;
  }
}

/** The extension shown beside a name, upper-cased and short. */
export function kindLabel(document: DocumentItem): string {
  if (document.kind === "other") {
    const extension = document.name.includes(".") ? document.name.split(".").pop() ?? "" : "";
    return extension ? extension.toUpperCase().slice(0, 5) : "FILE";
  }
  if (document.kind === "image") return "IMG";
  return document.kind.toUpperCase();
}

/** A one-line subtitle: kind, size, when it changed. */
export function documentSubtitle(document: DocumentItem): string {
  return [kindLabel(document), formatSize(document.size), formatWhen(document.updatedAt)]
    .filter(Boolean)
    .join(" · ");
}

/** Newest change first, then by name. */
export function sortDocuments(documents: DocumentItem[]): DocumentItem[] {
  return [...documents].sort(
    (a, b) => b.updatedAt - a.updatedAt || a.name.localeCompare(b.name, undefined, { sensitivity: "base" }),
  );
}

/** Whether a document is in the selected folder or one of its subfolders. */
export function documentsInFolder(
  documents: DocumentItem[],
  folders: DocumentFolder[],
  folderId: string | null,
): DocumentItem[] {
  if (!folderId) return sortDocuments(documents);
  const inside = descendantFolderIds(folders, folderId);
  return sortDocuments(documents.filter((document) => document.folderId && inside.has(document.folderId)));
}
