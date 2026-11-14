import { expect, test } from "vitest";

import type { DocumentFolder, DocumentItem } from "../../lib/ipc";
import {
  descendantFolderIds,
  documentsInFolder,
  documentSubtitle,
  folderPath,
  folderTree,
  formatSize,
  formatWhen,
  kindLabel,
  sortDocuments,
} from "./documentsModel";

function folder(id: string, name: string, parentId: string | null, position: string): DocumentFolder {
  return { id, name, parentId, position, createdAt: 0, updatedAt: 0 };
}

const FOLDERS: DocumentFolder[] = [
  folder("b", "School", null, "b0"),
  folder("a", "Archive", null, "a0"),
  folder("c", "Chemistry", "b", "a0"),
  folder("d", "Labs", "c", "a0"),
];

function document(id: string, name: string, folderId: string | null, updatedAt = 1): DocumentItem {
  return {
    id,
    name,
    kind: name.endsWith(".pdf")
      ? "pdf"
      : /\.(png|jpe?g|gif|webp)$/.test(name)
        ? "image"
        : "other",
    mime: "application/octet-stream",
    size: 1500,
    currentVersion: 1,
    folderId,
    private: false,
    createdAt: 0,
    updatedAt,
    deletedAt: null,
    tags: [],
    preview: "none",
    opensExternally: true,
  };
}

test("folders nest in position order and keep orphans visible", () => {
  const tree = folderTree([...FOLDERS, folder("e", "Orphan", "missing", "a0")]);
  expect(tree.map((node) => [node.folder.name, node.depth])).toEqual([
    ["Archive", 0],
    ["School", 0],
    ["Chemistry", 1],
    ["Labs", 2],
    ["Orphan", 0],
  ]);
  expect(folderPath(FOLDERS, "d")).toBe("School / Chemistry / Labs");
  expect(folderPath(FOLDERS, null)).toBe("");
});

test("a folder selection includes its subfolders", () => {
  const inside = descendantFolderIds(FOLDERS, "b");
  expect([...inside].sort()).toEqual(["b", "c", "d"]);
  expect(descendantFolderIds(FOLDERS, "d").size).toBe(1);
  const documents = [
    document("1", "school.pdf", "b", 3),
    document("2", "lab.pdf", "d", 5),
    document("3", "top.pdf", null, 4),
  ];
  expect(documentsInFolder(documents, FOLDERS, "b").map((entry) => entry.id)).toEqual(["2", "1"]);
  expect(documentsInFolder(documents, FOLDERS, null).map((entry) => entry.id)).toEqual(["2", "3", "1"]);
});

test("sizes and dates read the way a person expects", () => {
  expect(formatSize(0)).toBe("0 B");
  expect(formatSize(999)).toBe("999 B");
  expect(formatSize(1500)).toBe("1.5 kB");
  expect(formatSize(12_500_000)).toBe("12.5 MB");
  expect(formatSize(2_400_000_000)).toBe("2.4 GB");
  expect(formatWhen(0)).toBe("");
});

test("labels name the kind, and the list sorts newest first", () => {
  expect(kindLabel(document("1", "Essay.pdf", null))).toBe("PDF");
  expect(kindLabel(document("2", "photo.png", null))).toBe("IMG");
  expect(kindLabel(document("3", "archive.tar", null))).toBe("TAR");
  const sorted = sortDocuments([
    document("a", "B.pdf", null, 1),
    document("b", "A.pdf", null, 2),
    document("c", "C.pdf", null, 3),
  ]);
  expect(sorted.map((entry) => entry.name)).toEqual(["C.pdf", "A.pdf", "B.pdf"]);
  expect(documentSubtitle(document("a", "B.pdf", null, 1))).toContain("PDF");
});
