import { expect, test } from "vitest";
import type { Project } from "../../lib/ipc";
import {
  countLabel,
  formatBytes,
  isPinned,
  orderProjects,
  percentOf,
  relativeTime,
  shortenFilePath,
  shortenPath,
  togglePinned,
  type ProjectPrefs,
} from "./dashboard";

const project = (id: string, name: string): Project => ({ id, name, path: `/tmp/${id}`, available: true });

test("sizes read in the largest unit that fits", () => {
  expect(formatBytes(0)).toBe("0 B");
  expect(formatBytes(512)).toBe("512 B");
  expect(formatBytes(1024)).toBe("1.0 KB");
  expect(formatBytes(1536)).toBe("1.5 KB");
  expect(formatBytes(20 * 1024)).toBe("20 KB");
  expect(formatBytes(1_258_291)).toBe("1.2 MB");
});

test("times read relative to now, then as a date", () => {
  const now = new Date(2026, 10, 14, 12, 0, 0).getTime();
  expect(relativeTime(null, now)).toBe("never");
  expect(relativeTime(now - 20_000, now)).toBe("just now");
  expect(relativeTime(now - 4 * 60_000, now)).toBe("4 min ago");
  expect(relativeTime(now - 2 * 3_600_000, now)).toBe("2 h ago");
  expect(relativeTime(now - 3 * 86_400_000, now)).toBe("3 d ago");
  expect(relativeTime(new Date(2026, 2, 2, 10, 0, 0).getTime(), now)).toBe("2 Mar");
  expect(relativeTime(new Date(2025, 2, 2, 10, 0, 0).getTime(), now)).toBe("2 Mar 2025");
});

test("a long path keeps its last two folders", () => {
  expect(shortenPath("/home/me/code/thesis")).toBe("…/code/thesis");
  expect(shortenPath("/home/me")).toBe("/home/me");
  expect(shortenPath("/code")).toBe("/code");
});

test("a recent file keeps its name and the last two folders", () => {
  expect(shortenFilePath("graphify-out/cache/ast/6d3db9.json")).toBe("…/cache/ast/6d3db9.json");
  expect(shortenFilePath("src/features/projects/ProjectsScreen.tsx")).toBe(
    "…/features/projects/ProjectsScreen.tsx",
  );
  expect(shortenFilePath("src/main.rs")).toBe("src/main.rs");
  expect(shortenFilePath("README.md")).toBe("README.md");
});

test("pinning toggles one id and leaves the rest", () => {
  const prefs: ProjectPrefs = { pinned: ["a"], sort: "recent" };
  expect(isPinned(prefs, "a")).toBe(true);
  expect(togglePinned(prefs, "a").pinned).toEqual([]);
  expect(togglePinned(prefs, "b").pinned).toEqual(["a", "b"]);
});

test("pinned projects stay on top in both sorts", () => {
  const projects = [project("a", "Alpha"), project("b", "Bravo"), project("c", "Charlie")];
  const modified = (p: Project) => ({ a: 100, b: 900, c: 400 })[p.id] ?? 0;

  const recent = orderProjects(projects, { pinned: ["c"], sort: "recent" }, modified);
  expect(recent.map((p) => p.id)).toEqual(["c", "b", "a"]);

  const byName = orderProjects(projects, { pinned: [], sort: "name" }, modified);
  expect(byName.map((p) => p.id)).toEqual(["a", "b", "c"]);

  const unknown = orderProjects(projects, { pinned: [], sort: "recent" }, () => 0);
  expect(unknown.map((p) => p.id)).toEqual(["a", "b", "c"]);
});

test("a share of the whole, and counts that read", () => {
  expect(percentOf(50, 200)).toBe(25);
  expect(percentOf(0, 0)).toBe(0);
  expect(countLabel(0, "file", "files")).toBe("0 files");
  expect(countLabel(1, "file", "files")).toBe("1 file");
  expect(countLabel(2, "note", "notes")).toBe("2 notes");
});
