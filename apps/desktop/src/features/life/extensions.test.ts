import { expect, test } from "vitest";
import { normalizeUrl, pageLinkQuery } from "./extensions";

test("[[ starts a page link, and stops at a closing bracket or new line", () => {
  expect(pageLinkQuery("see [[")).toBe("");
  expect(pageLinkQuery("see [[Chem")).toBe("Chem");
  expect(pageLinkQuery("[[TOK essay")).toBe("TOK essay");
  expect(pageLinkQuery("[[done]] and more")).toBeNull();
  expect(pageLinkQuery("a [single bracket")).toBeNull();
  expect(pageLinkQuery("[[line\nbreak")).toBeNull();
});

test("typed link targets become addresses, and unsafe ones are refused", () => {
  expect(normalizeUrl("example.com/path")).toBe("https://example.com/path");
  expect(normalizeUrl(" https://example.com ")).toBe("https://example.com");
  expect(normalizeUrl("teacher@school.se")).toBe("mailto:teacher@school.se");
  expect(normalizeUrl("mailto:a@b.se")).toBe("mailto:a@b.se");
  for (const bad of ["", "   ", "javascript:alert(1)", "file:///etc/passwd", "two words.com", "nodots"]) {
    expect(normalizeUrl(bad)).toBeNull();
  }
});
