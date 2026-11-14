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
};
