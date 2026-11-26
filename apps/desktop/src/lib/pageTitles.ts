/**
 * Current page titles, readable from outside React. Links to pages inside the
 * editor are plain DOM (ProseMirror node views), so they look titles up here
 * and are told when one changes.
 */
import type { Page } from "./ipc";

let titles = new Map<string, string>();
let icons = new Map<string, string | null>();
/** Document ids to their names, for `[[document]]` links. */
let documents = new Map<string, string>();
/** Event ids to their titles, for `[[event]]` links. */
let events = new Map<string, string>();
const listeners = new Set<() => void>();

export function setPageTitles(pages: Page[]): void {
  titles = new Map(pages.map((page) => [page.id, page.title || "Untitled"]));
  icons = new Map(pages.map((page) => [page.id, page.icon]));
  for (const listener of listeners) listener();
}

/** The title of a live page, or undefined if it was deleted. */
export function pageTitle(pageId: string): string | undefined {
  return titles.get(pageId);
}

/** The icon of a live page, for links drawn outside React. */
export function pageIcon(pageId: string): string | null | undefined {
  return icons.get(pageId);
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

/** The name of a live document, or undefined if it was deleted. */
export function documentTitle(documentId: string): string | undefined {
  return documents.get(documentId);
}

/** Every live document, for the `[[` menu. */
export function allDocumentTitles(): { id: string; title: string }[] {
  return [...documents].map(([id, title]) => ({ id, title }));
}

/** Replaces the document names links resolve against. */
export function setDocumentTitles(items: { id: string; name: string }[]): void {
  documents = new Map(items.map((item) => [item.id, item.name || "Untitled"]));
  for (const listener of listeners) listener();
}

/** Asks the shell to open a document; fired from document links. */
export const OPEN_DOCUMENT = "horus:open-document";
export function requestOpenDocument(documentId: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_DOCUMENT, { detail: documentId }));
}

/** Asks the shell to open a page; fired from page links in the editor. */
export const OPEN_PAGE = "horus:open-page";
export function requestOpenPage(pageId: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_PAGE, { detail: pageId }));
}

/** Asks the open editor to export its page as Markdown. */
export const EXPORT_PAGE = "horus:export-page";

/** Asks the shell to open the template picker. */
export const TEMPLATE_EVENT = "horus:template";

/** The title of a schedule event, or undefined when it is not in the vault. */
export function eventTitle(eventId: string): string | undefined {
  return events.get(eventId);
}

/** Every event the schedule knows, for the `[[` menu. */
export function allEventTitles(): { id: string; title: string }[] {
  return [...events].map(([id, title]) => ({ id, title }));
}

/** Replaces the event titles links resolve against. */
export function setEventTitles(items: { id: string; title: string }[]): void {
  events = new Map(items.map((item) => [item.id, item.title]));
  for (const listener of listeners) listener();
}

/** Asks the shell to show the Organizer with one event selected. */
export const OPEN_ORGANIZER = "horus:open-organizer";
export function requestOpenOrganizer(eventId: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_ORGANIZER, { detail: eventId }));
}
