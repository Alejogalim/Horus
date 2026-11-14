import { describe, expect, it } from "vitest";
import { indexPercent, shortSnippet, sizeLabel } from "./semantic";

describe("indexPercent", () => {
  it("is complete for an empty vault and never exceeds 100", () => {
    expect(indexPercent(0, 0)).toBe(100);
    expect(indexPercent(3, 3)).toBe(100);
    expect(indexPercent(4, 3)).toBe(100);
  });

  it("rounds the part that is done", () => {
    expect(indexPercent(1, 3)).toBe(33);
    expect(indexPercent(2, 3)).toBe(67);
    expect(indexPercent(0, 10)).toBe(0);
  });
});

describe("shortSnippet", () => {
  it("collapses whitespace and keeps a short chunk whole", () => {
    expect(shortSnippet("  a   cat\non the mat ")).toBe("a cat on the mat");
  });

  it("cuts at a word and marks the cut", () => {
    const text = "word ".repeat(60);
    const short = shortSnippet(text, 40);
    expect(short.endsWith("…")).toBe(true);
    expect(short.length).toBeLessThanOrEqual(41);
    expect(short).not.toContain("  ");
  });
});

describe("sizeLabel", () => {
  it("shows kilobytes, megabytes and gigabytes", () => {
    expect(sizeLabel(800)).toBe("1 KB");
    expect(sizeLabel(1024 * 1024)).toBe("1 MB");
    expect(sizeLabel(133_093_490)).toBe("127 MB");
    expect(sizeLabel(2 * 1024 * 1024 * 1024)).toBe("2.0 GB");
  });
});
