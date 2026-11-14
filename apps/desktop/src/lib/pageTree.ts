import type { Page } from "./ipc";

export interface TreeRow {
  page: Page;
  depth: number;
  hasChildren: boolean;
}

/** Where a dragged page would land. */
export interface DropPlan {
  parentId: string | null;
  /** The sibling it goes before; null means last. */
  beforeId: string | null;
}

export type DropZone = "before" | "inside" | "after";

function byPosition(a: Page, b: Page): number {
  if (a.position !== b.position) return a.position < b.position ? -1 : 1;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/** The order of two pages at the same level: pinned first, then position. */
function bySibling(a: Page, b: Page): number {
  return Number(b.pinned) - Number(a.pinned) || byPosition(a, b);
}

/**
 * Children of `parent`, in the order the sidebar shows them. A page whose
 * parent is missing counts as a child of the top level, so nothing can become
 * unreachable.
 */
export function siblingPages(pages: Page[], parent: string | null): Page[] {
  const ids = new Set(pages.map((page) => page.id));
  return pages
    .filter((page) => (page.parentId && ids.has(page.parentId) ? page.parentId : null) === parent)
    .sort(bySibling);
}

/**
 * The pages as the rows of a tree, parents before their subpages. Subpages of
 * a collapsed page are left out. A page whose parent is missing is shown at
 * the top level, so nothing can become unreachable.
 */
export function treeRows(pages: Page[], collapsed: ReadonlySet<string>): TreeRow[] {
  const rows: TreeRow[] = [];
  const visit = (parent: string | null, depth: number, seen: Set<string>) => {
    const children = siblingPages(pages, parent);
    for (const page of children) {
      // A parent loop cannot be created through the app; this only makes a
      // damaged vault render instead of hanging.
      if (seen.has(page.id)) continue;
      const hasChildren = siblingPages(pages, page.id).length > 0;
      rows.push({ page, depth, hasChildren });
      if (hasChildren && !collapsed.has(page.id)) visit(page.id, depth + 1, new Set(seen).add(page.id));
    }
  };
  visit(null, 0, new Set());
  return rows;
}

/** A page and everything inside it. */
export function withDescendants(pages: Page[], rootId: string): Set<string> {
  const found = new Set([rootId]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const page of pages) {
      if (page.parentId && found.has(page.parentId) && !found.has(page.id)) {
        found.add(page.id);
        grew = true;
      }
    }
  }
  return found;
}

/**
 * Where `draggedId` lands when dropped on `targetId` in `zone`. Null when the
 * drop is refused: on itself, or anywhere inside the dragged page's own
 * subtree (which would make a loop).
 */
export function dropPlan(
  pages: Page[],
  draggedId: string,
  targetId: string,
  zone: DropZone,
): DropPlan | null {
  if (draggedId === targetId || withDescendants(pages, draggedId).has(targetId)) return null;
  if (zone === "inside") return { parentId: targetId, beforeId: null };
  const target = pages.find((page) => page.id === targetId);
  if (!target) return null;
  const ids = new Set(pages.map((page) => page.id));
  const parentId = target.parentId && ids.has(target.parentId) ? target.parentId : null;
  const siblings = siblingPages(pages, parentId).filter((page) => page.id !== draggedId);
  const at = siblings.findIndex((page) => page.id === targetId);
  if (at < 0) return null;
  const beforeId = zone === "before" ? target.id : (siblings[at + 1]?.id ?? null);
  return { parentId, beforeId };
}

/** The four keyboard moves, each a place a page can go. */
export interface MoveChoices {
  up: DropPlan | null;
  down: DropPlan | null;
  indent: DropPlan | null;
  outdent: DropPlan | null;
}

/**
 * Where the keyboard moves take a page. `indent` nests it under the sibling
 * above; `outdent` puts it just after its parent.
 */
export function moveChoices(pages: Page[], pageId: string): MoveChoices {
  const page = pages.find((candidate) => candidate.id === pageId);
  const none: MoveChoices = { up: null, down: null, indent: null, outdent: null };
  if (!page) return none;
  const ids = new Set(pages.map((candidate) => candidate.id));
  const parentId = page.parentId && ids.has(page.parentId) ? page.parentId : null;
  const siblings = siblingPages(pages, parentId);
  const at = siblings.findIndex((candidate) => candidate.id === pageId);
  if (at < 0) return none;
  const previous = siblings[at - 1];
  const after = siblings[at + 2];
  const choices: MoveChoices = {
    up: previous ? { parentId, beforeId: previous.id } : null,
    down: at < siblings.length - 1 ? { parentId, beforeId: after?.id ?? null } : null,
    indent: previous ? { parentId: previous.id, beforeId: null } : null,
    outdent: null,
  };
  if (parentId) {
    const parent = pages.find((candidate) => candidate.id === parentId);
    const grandParent =
      parent?.parentId && ids.has(parent.parentId) ? parent.parentId : null;
    const parentSiblings = siblingPages(pages, grandParent);
    const parentAt = parentSiblings.findIndex((candidate) => candidate.id === parentId);
    choices.outdent = {
      parentId: grandParent,
      beforeId: parentSiblings[parentAt + 1]?.id ?? null,
    };
  }
  return choices;
}
