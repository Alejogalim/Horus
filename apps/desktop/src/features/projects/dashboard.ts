/**
 * Pure helpers for the Projects dashboard: how sizes, times and paths read,
 * and how the pinned ids and the sort choice are kept between sessions.
 */
import type { Project } from "../../lib/ipc";

export type ProjectSort = "recent" | "name";

export interface ProjectPrefs {
  /** Pinned project ids. Only ids are stored, never names or paths. */
  pinned: string[];
  sort: ProjectSort;
}

const PREFS_KEY = "horus.projects.prefs";

export function readProjectPrefs(): ProjectPrefs {
  const nothing: ProjectPrefs = { pinned: [], sort: "recent" };
  try {
    const raw = window.localStorage.getItem(PREFS_KEY);
    if (!raw) return nothing;
    const parsed = JSON.parse(raw) as { pinned?: unknown; sort?: unknown } | null;
    if (typeof parsed !== "object" || parsed === null) return nothing;
    return {
      pinned: Array.isArray(parsed.pinned)
        ? parsed.pinned.filter((id): id is string => typeof id === "string")
        : [],
      sort: parsed.sort === "name" ? "name" : "recent",
    };
  } catch {
    return nothing;
  }
}

export function writeProjectPrefs(prefs: ProjectPrefs): void {
  try {
    window.localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // The choice just isn't kept; the dashboard still works.
  }
}

export function isPinned(prefs: ProjectPrefs, projectId: string): boolean {
  return prefs.pinned.includes(projectId);
}

export function togglePinned(prefs: ProjectPrefs, projectId: string): ProjectPrefs {
  const pinned = prefs.pinned.includes(projectId)
    ? prefs.pinned.filter((id) => id !== projectId)
    : [...prefs.pinned, projectId];
  return { ...prefs, pinned };
}

function compareNames(a: string, b: string): number {
  const left = a.toLowerCase();
  const right = b.toLowerCase();
  return left < right ? -1 : left > right ? 1 : 0;
}

/** Pinned projects first, then the chosen order. `modifiedAt` is 0 when unknown. */
export function orderProjects(
  projects: Project[],
  prefs: ProjectPrefs,
  modifiedAt: (project: Project) => number,
): Project[] {
  const pinned = new Set(prefs.pinned);
  return [...projects].sort((a, b) => {
    const pinA = pinned.has(a.id) ? 0 : 1;
    const pinB = pinned.has(b.id) ? 0 : 1;
    if (pinA !== pinB) return pinA - pinB;
    if (prefs.sort === "name") {
      const byName = compareNames(a.name, b.name);
      if (byName !== 0) return byName;
    } else {
      const byTime = modifiedAt(b) - modifiedAt(a);
      if (byTime !== 0) return byTime;
      const byName = compareNames(a.name, b.name);
      if (byName !== 0) return byName;
    }
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
  });
}

const UNITS = ["KB", "MB", "GB", "TB"];

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${UNITS[unit] ?? "TB"}`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "just now", "4 min ago", "2 h ago", "3 d ago", then a date. */
export function relativeTime(at: number | null, now = Date.now()): string {
  if (at === null || !Number.isFinite(at)) return "never";
  const minute = 60_000;
  const diff = Math.max(0, now - at);
  if (diff < minute) return "just now";
  if (diff < 60 * minute) return `${Math.floor(diff / minute)} min ago`;
  if (diff < 24 * 60 * minute) return `${Math.floor(diff / (60 * minute))} h ago`;
  if (diff < 7 * 24 * 60 * minute) return `${Math.floor(diff / (24 * 60 * minute))} d ago`;
  const date = new Date(at);
  const day = `${date.getDate()} ${MONTHS[date.getMonth()] ?? ""}`;
  return date.getFullYear() === new Date(now).getFullYear() ? day : `${day} ${date.getFullYear()}`;
}

/** The end of a folder path, so a long home directory doesn't crowd the card. */
export function shortenPath(path: string): string {
  const parts = path.split("/").filter(Boolean);
  if (parts.length <= 2) return path;
  return `…/${parts.slice(-2).join("/")}`;
}

/**
 * A file path with its folders shortened before it, so the file name always
 * reads: `graphify-out/cache/ast/6d3db9.json` becomes `…/cache/ast/6d3db9.json`.
 */
export function shortenFilePath(path: string): string {
  const parts = path.split("/").filter(Boolean);
  if (parts.length <= 3) return path;
  return `…/${parts.slice(-3).join("/")}`;
}

export function percentOf(bytes: number, total: number): number {
  if (total <= 0) return 0;
  return Math.round((bytes / total) * 100);
}

export function countLabel(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}
