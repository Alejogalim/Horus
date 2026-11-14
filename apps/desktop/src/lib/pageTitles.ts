/**
 * Current page titles, readable from outside React. Links to pages inside the
 * editor are plain DOM (ProseMirror node views), so they look titles up here
 * and are told when one changes.
 */
import type { Page } from "./ipc";

let titles = new Map<string, string>();
const listeners = new Set<() => void>();

export function setPageTitles(pages: Page[]): void {
  titles = new Map(pages.map((page) => [page.id, page.title || "Untitled"]));
  for (const listener of listeners) listener();
}

/** The title of a live page, or undefined if it was deleted. */
export function pageTitle(pageId: string): string | undefined {
  return titles.get(pageId);
}

export function allPageTitles(): { id: string; title: string }[] {
  return [...titles].map(([id, title]) => ({ id, title }));
}

export function onPageTitles(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Asks the shell to open a page; fired from page links in the editor. */
export const OPEN_PAGE = "horus:open-page";
export function requestOpenPage(pageId: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_PAGE, { detail: pageId }));
}

/** Asks the open editor to export its page as Markdown. */
export const EXPORT_PAGE = "horus:export-page";
