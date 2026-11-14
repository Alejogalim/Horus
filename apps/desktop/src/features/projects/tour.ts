/**
 * Guided tours (roadmap 1.18). A tour is a project note whose title starts
 * with "Tour"; each list item is `path: sentence`, the path relative to the
 * project folder. This module only parses: the sentences come from the note's
 * Yjs document, read with `ipc.pageLoad` by the screens.
 */
import * as Y from "yjs";
import type { Page } from "../../lib/ipc";

export interface TourStop {
  /** Relative to the project folder, `/` separated. */
  path: string;
  /** The sentence shown while the graph is centred on `path`. */
  text: string;
}

/** The fragment Tiptap's Collaboration extension writes to. */
const FRAGMENT = "default";

const BLOCKS = new Set([
  "paragraph",
  "heading",
  "listItem",
  "bulletList",
  "orderedList",
  "taskList",
  "taskItem",
  "hardBreak",
  "horizontalRule",
  "blockquote",
  "codeBlock",
  "table",
  "tableRow",
  "tableCell",
  "tableHeader",
]);

/** The project's newest note that starts with "Tour", if there is one. */
export function findTourNote(pages: Page[], projectId: string): Page | null {
  const tours = pages
    .filter((page) => page.projectId === projectId && isTourTitle(page.title))
    .sort((a, b) => b.updatedAt - a.updatedAt);
  return tours[0] ?? null;
}

export function isTourTitle(title: string): boolean {
  return title.trim().toLowerCase().startsWith("tour");
}

/** A path typed in a tour: no leading `/` or `./`, `/` separated. */
export function normalizeRelPath(raw: string): string {
  let path = raw.trim().replace(/\\/g, "/");
  while (path.startsWith("./")) path = path.slice(2);
  return path.replace(/^\/+/, "");
}

/**
 * One stop per non-empty line of `path: sentence`. Lines without a colon, or
 * with an empty path or sentence, are not stops.
 */
export function parseTour(text: string): TourStop[] {
  const stops: TourStop[] = [];
  for (const raw of text.split("\n")) {
    const line = raw
      .replace(/^[-*•]\s+/, "")
      .replace(/^\d+[.)]\s+/, "")
      .trim();
    if (!line) continue;
    const colon = line.indexOf(":");
    if (colon <= 0) continue;
    const path = normalizeRelPath(line.slice(0, colon));
    const sentence = line.slice(colon + 1).trim();
    if (!path || !sentence) continue;
    stops.push({ path, text: sentence });
  }
  return stops;
}

/** The plain text of a Yjs document, paragraphs and list items on their own lines. */
export function fragmentText(doc: Y.Doc): string {
  const lines: string[] = [];
  const walk = (node: Y.XmlElement | Y.XmlText): string => {
    // `toString()` wraps formatted text in tags (`<code>src/a.ts</code>`), so
    // the inserts are joined instead: the text without the formatting.
    if (node instanceof Y.XmlText) {
      return node
        .toDelta()
        .map((op: { insert?: unknown }) => (typeof op.insert === "string" ? op.insert : ""))
        .join("");
    }
    let text = "";
    for (const child of node.toArray() as Array<Y.XmlElement | Y.XmlText>) text += walk(child);
    return BLOCKS.has(node.nodeName) ? `${text}\n` : text;
  };
  for (const child of doc.getXmlFragment(FRAGMENT).toArray() as Array<Y.XmlElement | Y.XmlText>) {
    lines.push(walk(child));
  }
  return lines.join("");
}

/** The tour stops of a page's full Yjs state. */
export function parseTourState(state: Uint8Array): TourStop[] {
  const doc = new Y.Doc();
  try {
    Y.applyUpdate(doc, state);
    return parseTour(fragmentText(doc));
  } finally {
    doc.destroy();
  }
}
