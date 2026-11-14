/**
 * Project details for the Projects dashboard (roadmap Milestone 1).
 *
 * This file is the agreed interface between the backend and the screens. The
 * functions start as placeholders returning empty data; the backend work
 * replaces their bodies with real calls through `ipc.ts`, without changing
 * any signature or type below.
 */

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

const EMPTY_SUMMARY: ProjectSummary = {
  readme: null,
  languages: [],
  files: 0,
  dirs: 0,
  bytes: 0,
  modifiedAt: null,
  truncated: false,
};

export const projectInfo = {
  /** Rejects with `IpcCallError` code "unavailable" when the folder is missing. */
  summary: async (projectId: string): Promise<ProjectSummary> => (void projectId, EMPTY_SUMMARY),
  /** Null when the folder is not a git repository or git is not installed. */
  git: async (projectId: string): Promise<GitInfo | null> => (void projectId, null),
};
