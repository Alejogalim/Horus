/** Small, testable helpers for the search-by-meaning UI. */

/** How much of the vault is embedded, as 0–100. An empty vault is complete. */
export function indexPercent(indexed: number, total: number): number {
  if (total <= 0) return 100;
  return Math.min(100, Math.max(0, Math.round((indexed / total) * 100)));
}

/**
 * One line of a chunk for the palette: whitespace collapsed, cut at a word,
 * with an ellipsis when there was more.
 */
export function shortSnippet(text: string, max = 140): string {
  const clean = text.replace(/\s+/g, " ").trim();
  if (clean.length <= max) return clean;
  const cut = clean.slice(0, max);
  const at = cut.lastIndexOf(" ");
  const kept = at > max * 0.6 ? cut.slice(0, at) : cut;
  return `${kept.trimEnd()}…`;
}

/** Bytes in the units the vault panel uses. */
export function sizeLabel(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${Math.round(bytes / 1024 / 1024)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}
