/**
 * The TypeScript half of the converters' comparison test.
 *
 * `fixtures/markdown/` holds a Tiptap document and the Markdown it must become.
 * This file converts each document with `lib/markdown.ts`; a Rust test
 * converts the same fixtures through the real Yjs encoding and its own
 * converter. Both compare against the same committed `.md` files, so the two
 * implementations cannot drift apart unnoticed.
 *
 * To change the expected output on purpose, edit the `.md` file.
 */
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";
import { toMarkdown, type DocNode } from "./markdown";

interface Fixture {
  title: string;
  /** Page id to current title, for `[[links]]`. */
  pages: Record<string, string>;
  /** Document id to current name, for `[[document]]` links. */
  documents?: Record<string, string>;
  /** Event id to current title, for `[[event]]` links. */
  events?: Record<string, string>;
  doc: DocNode;
}

const DIR = fileURLToPath(new URL("../../../../fixtures/markdown/", import.meta.url));

function names(): string[] {
  return readdirSync(DIR)
    .filter((name) => name.endsWith(".json"))
    .map((name) => name.slice(0, -".json".length))
    .sort();
}

function read(name: string): Fixture {
  return JSON.parse(readFileSync(join(DIR, `${name}.json`), "utf8")) as Fixture;
}

describe("the shared Markdown fixtures", () => {
  test("there are fixtures to compare", () => {
    expect(names()).toContain("marks");
    expect(names().length).toBeGreaterThanOrEqual(5);
  });

  for (const name of names()) {
    test(`${name} exports the committed Markdown`, () => {
      const fixture = read(name);
      const expected = readFileSync(join(DIR, `${name}.md`), "utf8");
      const markdown = toMarkdown(
        fixture.title,
        fixture.doc,
        (id) => fixture.pages[id],
        (id) => fixture.documents?.[id],
        (id) => fixture.events?.[id],
      );
      expect(markdown).toBe(expected);
    });
  }
});
