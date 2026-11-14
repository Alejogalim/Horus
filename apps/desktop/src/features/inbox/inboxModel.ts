import type { Page } from "../../lib/ipc";
import { withDescendants } from "../../lib/pageTree";

/**
 * Pages a waiting note may be filed under: every page except the Inbox itself
 * and the note with everything inside it (a page cannot move into itself).
 */
export function filingTargets(pages: Page[], inboxPageId: string, noteId: string): Page[] {
  const blocked = withDescendants(pages, noteId);
  blocked.add(inboxPageId);
  return pages.filter((page) => !blocked.has(page.id));
}
