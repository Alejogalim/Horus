/** A line-by-line difference between a page's current Markdown and a proposal. */
export type DiffKind = "same" | "added" | "removed";

export interface DiffLine {
  kind: DiffKind;
  text: string;
}

/**
 * Above this many table cells the exact difference is skipped and the whole
 * changed middle is shown as removed then added. A suggestion is capped at
 * 256 KB, so this only guards against a pathological pair of long pages.
 */
const MAX_CELLS = 2_000_000;

/**
 * Diff two Markdown documents by line. Unchanged lines at the start and end
 * are kept as context; the middle is aligned with a longest-common-subsequence
 * table, so an inserted line does not mark every line after it as changed.
 */
export function lineDiff(before: string, after: string): DiffLine[] {
  const a = before.replace(/\r\n/g, "\n").split("\n");
  const b = after.replace(/\r\n/g, "\n").split("\n");

  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start += 1;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA -= 1;
    endB -= 1;
  }

  const lines: DiffLine[] = a.slice(0, start).map((text) => ({ kind: "same", text }));
  const midA = a.slice(start, endA);
  const midB = b.slice(start, endB);

  if (midA.length * midB.length > MAX_CELLS) {
    for (const text of midA) lines.push({ kind: "removed", text });
    for (const text of midB) lines.push({ kind: "added", text });
  } else {
    const rows = midA.length;
    const columns = midB.length;
    const width = columns + 1;
    // dp[i][j] = length of the LCS of midA[i..] and midB[j..], stored flat.
    const dp = new Uint32Array((rows + 1) * width);
    const at = (i: number, j: number) => dp[i * width + j] ?? 0;
    for (let i = rows - 1; i >= 0; i -= 1) {
      for (let j = columns - 1; j >= 0; j -= 1) {
        dp[i * width + j] =
          midA[i] === midB[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
      }
    }
    let i = 0;
    let j = 0;
    while (i < rows && j < columns) {
      if (midA[i] === midB[j]) {
        lines.push({ kind: "same", text: midA[i] ?? "" });
        i += 1;
        j += 1;
      } else if (at(i + 1, j) >= at(i, j + 1)) {
        lines.push({ kind: "removed", text: midA[i] ?? "" });
        i += 1;
      } else {
        lines.push({ kind: "added", text: midB[j] ?? "" });
        j += 1;
      }
    }
    while (i < rows) {
      lines.push({ kind: "removed", text: midA[i] ?? "" });
      i += 1;
    }
    while (j < columns) {
      lines.push({ kind: "added", text: midB[j] ?? "" });
      j += 1;
    }
  }

  for (const text of a.slice(endA)) lines.push({ kind: "same", text });
  return lines;
}
