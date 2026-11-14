import { describe, expect, it } from "vitest";
import { lineDiff } from "./diff";

const kinds = (before: string, after: string) =>
  lineDiff(before, after).map((line) => `${line.kind}:${line.text}`);

describe("lineDiff", () => {
  it("marks a changed line as removed then added", () => {
    expect(kinds("one\ntwo", "one\nthree")).toEqual([
      "same:one",
      "removed:two",
      "added:three",
    ]);
  });

  it("keeps an inserted line from marking the rest changed", () => {
    expect(kinds("a\nc", "a\nb\nc")).toEqual(["same:a", "added:b", "same:c"]);
  });

  it("shows a deletion without adding anything", () => {
    expect(kinds("a\nb\nc", "a\nc")).toEqual(["same:a", "removed:b", "same:c"]);
  });

  it("handles an empty page and an empty proposal", () => {
    expect(kinds("", "# Notes")).toEqual(["removed:", "added:# Notes"]);
    expect(kinds("# Notes", "")).toEqual(["removed:# Notes", "added:"]);
  });

  it("treats Windows line endings as normal lines", () => {
    expect(kinds("a\r\nb", "a\nb")).toEqual(["same:a", "same:b"]);
  });

  it("keeps unchanged lines at both ends as context", () => {
    expect(kinds("head\nold\ntail", "head\nnew\ntail")).toEqual([
      "same:head",
      "removed:old",
      "added:new",
      "same:tail",
    ]);
  });
});
