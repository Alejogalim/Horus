import type { Page } from "./ipc";

export interface TreeRow {
  page: Page;
  depth: number;
  hasChildren: boolean;
}

/**
 * The pages as the rows of a tree, parents before their subpages. Subpages of
 * a collapsed page are left out. A page whose parent is missing is shown at
 * the top level, so nothing can become unreachable.
 */
export function treeRows(pages: Page[], collapsed: ReadonlySet<string>): TreeRow[] {
  const ids = new Set(pages.map((page) => page.id));
  const children = new Map<string | null, Page[]>();
  for (const page of pages) {
    const parent = page.parentId && ids.has(page.parentId) ? page.parentId : null;
    const list = children.get(parent);
    if (list) list.push(page);
    else children.set(parent, [page]);
  }
  const rows: TreeRow[] = [];
  const visit = (parent: string | null, depth: number, seen: Set<string>) => {
    for (const page of children.get(parent) ?? []) {
      // A parent loop cannot be created through the app; this only makes a
      // damaged vault render instead of hanging.
      if (seen.has(page.id)) continue;
      const kids = children.get(page.id) ?? [];
      rows.push({ page, depth, hasChildren: kids.length > 0 });
      if (kids.length > 0 && !collapsed.has(page.id)) visit(page.id, depth + 1, new Set(seen).add(page.id));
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
