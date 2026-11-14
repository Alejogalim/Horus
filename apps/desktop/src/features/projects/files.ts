/**
 * Pure helpers for the file tree and preview: which files are pictures, which
 * language the highlighter should use, and the newest files of a project.
 */
import type { ProjectFile } from "../../lib/projectInfo";

/** The picture types the backend can return (SVG is refused on purpose). */
const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp"]);

/** The extension of a path, lower-cased, or "". A dotfile such as `.env` has none. */
export function extensionOf(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function isImagePath(path: string): boolean {
  return IMAGE_EXTENSIONS.has(extensionOf(path));
}

/**
 * The highlight.js language of a path, or null when it is shown as plain text.
 * Ten languages, matching the ones registered in `highlight.ts`.
 */
const BY_EXTENSION: Record<string, string> = {
  ts: "typescript",
  tsx: "typescript",
  mts: "typescript",
  cts: "typescript",
  js: "javascript",
  jsx: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  rs: "rust",
  py: "python",
  json: "json",
  toml: "ini",
  ini: "ini",
  cfg: "ini",
  css: "css",
  scss: "css",
  html: "xml",
  htm: "xml",
  xml: "xml",
  svg: "xml",
  vue: "xml",
  md: "markdown",
  markdown: "markdown",
  mdx: "markdown",
  sh: "bash",
  bash: "bash",
  zsh: "bash",
};

export function languageFor(path: string): string | null {
  return BY_EXTENSION[extensionOf(path)] ?? null;
}

/** A rough group for the tree's file icon colour. */
export function fileKind(path: string): "code" | "data" | "doc" | "image" | "other" {
  if (isImagePath(path)) return "image";
  const language = languageFor(path);
  if (language === "json" || language === "ini") return "data";
  if (language === "markdown") return "doc";
  if (language) return "code";
  return "other";
}

/** The newest files by modification time; files without a time come last. */
export function recentFiles(files: ProjectFile[], limit = 10): ProjectFile[] {
  return [...files]
    .sort((a, b) => (b.modifiedAt ?? 0) - (a.modifiedAt ?? 0) || (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
    .slice(0, limit);
}
