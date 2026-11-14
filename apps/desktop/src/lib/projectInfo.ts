/**
 * Project details for the Projects dashboard (roadmap Milestone 1).
 *
 * This file is the agreed interface between the backend and the screens. The
 * functions call the backend through `ipc.ts`, without changing any signature
 * or type below: the snake_case DTOs are mapped to the camelCase types here.
 */

import { ipc } from "./ipc";

export interface Language {
  /** Display name, e.g. "TypeScript", or "Other" for the rest. */
  name: string;
  /** Total size of this language's files. The bar is drawn by bytes. */
  bytes: number;
  files: number;
}

export interface ProjectSummary {
  /** The first ~2 KB of README.md (or README), cut at a word. */
  readme: { name: string; excerpt: string } | null;
  /** Top 5 languages by bytes, then "Other". */
  languages: Language[];
  files: number;
  dirs: number;
  bytes: number;
  /** Newest file modification time, Unix milliseconds. */
  modifiedAt: number | null;
  /** True when the walk stopped at its 50,000-entry cap. */
  truncated: boolean;
}

export interface Commit {
  /** Short hash. */
  hash: string;
  subject: string;
  author: string;
  /** Commit time, Unix milliseconds. */
  at: number;
}

export interface GitInfo {
  /** Current branch, or null on a detached HEAD. */
  branch: string | null;
  /** Newest first, at most 10. */
  commits: Commit[];
  /** Uncommitted changes; `status` is git's two-letter code, e.g. " M", "??". */
  changed: { path: string; status: string }[];
}

export interface ProjectFile {
  /** Relative to the project folder, `/` separated. */
  path: string;
  size: number;
  /** Unix milliseconds. */
  modifiedAt: number | null;
}

export interface TextPreview {
  /** At most 256 KB of the file, as UTF-8 (invalid bytes replaced). */
  text: string;
  /** True when the file was longer than what is returned. */
  truncated: boolean;
  /** True for a binary file; `text` is then empty. */
  binary: boolean;
  /** Full size of the file in bytes. */
  size: number;
}

export const projectInfo = {
  /** Rejects with `IpcCallError` code "unavailable" when the folder is missing. */
  summary: async (projectId: string): Promise<ProjectSummary> => {
    const dto = await ipc.projectSummary(projectId);
    return {
      readme: dto.readme ? { name: dto.readme.name, excerpt: dto.readme.excerpt } : null,
      languages: dto.languages.map((language) => ({
        name: language.name,
        bytes: language.bytes ?? 0,
        files: language.files ?? 0,
      })),
      files: dto.files ?? 0,
      dirs: dto.dirs ?? 0,
      bytes: dto.bytes ?? 0,
      modifiedAt: dto.modified_at,
      truncated: dto.truncated,
    };
  },
  /** Null when the folder is not a git repository or git is not installed. */
  git: async (projectId: string): Promise<GitInfo | null> => {
    const dto = await ipc.projectGit(projectId);
    if (!dto) return null;
    return {
      branch: dto.branch,
      commits: dto.commits.map((commit) => ({
        hash: commit.hash,
        subject: commit.subject,
        author: commit.author,
        at: commit.at ?? 0,
      })),
      changed: dto.changed.map((change) => ({ path: change.path, status: change.status })),
    };
  },
  /**
   * Every file in the project (same skip rules and 50,000-entry cap as the
   * summary), for quick open and recent files.
   */
  files: async (projectId: string): Promise<ProjectFile[]> => {
    const files = await ipc.projectFiles(projectId);
    return files.map((file) => ({
      path: file.path,
      size: file.size ?? 0,
      modifiedAt: file.modified_at,
    }));
  },
  /**
   * A text file of the project for the preview pane. Rejects with code
   * "invalid_input" for a path outside the project or a folder.
   */
  readText: async (projectId: string, relPath: string): Promise<TextPreview> => {
    const preview = await ipc.projectReadText(projectId, relPath);
    return {
      text: preview.text,
      truncated: preview.truncated,
      binary: preview.binary,
      size: preview.size ?? 0,
    };
  },
  /**
   * A picture of the project as a `data:` URL (PNG, JPEG, GIF, WebP, SVG is
   * refused). Rejects for anything else or files over 5 MB.
   */
  readImage: (projectId: string, relPath: string): Promise<string> =>
    ipc.projectReadImage(projectId, relPath),
};
