import type { ProjectContent, ProjectNote } from "../../lib/ipc";

/**
 * The plain notes written about one part of a project: the notes linked to
 * `about`, which is `folder:<path>` or `file:<path>`, oldest last.
 */
export function notesAbout(content: ProjectContent | undefined, about: string): ProjectNote[] {
  if (!content) return [];
  const ids = new Set(
    content.links
      .filter((link) => link.target === about && link.source.startsWith("note:"))
      .map((link) => link.source.slice("note:".length)),
  );
  return content.notes
    .filter((note) => ids.has(note.id))
    .sort((a, b) => b.updatedAt - a.updatedAt);
}
