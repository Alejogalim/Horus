import { expect, test } from "vitest";
import { toMarkdown, type DocNode } from "./markdown";

const text = (value: string, ...marks: string[]): DocNode => ({
  type: "text",
  text: value,
  marks: marks.map((type) => ({ type })),
});
const p = (...content: DocNode[]): DocNode => ({ type: "paragraph", content });
const doc = (...content: DocNode[]): DocNode => ({ type: "doc", content });
const titles = (id: string) => ({ p1: "Chemistry IA" })[id];

test("headings, marks, links and page links", () => {
  const md = toMarkdown(
    "Plan",
    doc(
      { type: "heading", attrs: { level: 2 }, content: [text("Method")] },
      p(
        text("Use a "),
        text("colorimeter ", "bold"),
        text("and"),
        text(" note", "italic", "highlight"),
        text(" x*y_z "),
        text("rm -rf", "code"),
      ),
      p(
        { type: "text", text: "site", marks: [{ type: "link", attrs: { href: "https://example.com" } }] },
        text(" see "),
        { type: "pageLink", attrs: { pageId: "p1", label: "old name" } },
        text(" and "),
        { type: "pageLink", attrs: { pageId: "gone", label: "Deleted one" } },
      ),
    ),
    titles,
  );
  expect(md).toBe(
    [
      "# Plan",
      "",
      "## Method",
      "",
      "Use a **colorimeter** and ==*note*== x\\*y\\_z `rm -rf`",
      "",
      "[site](https://example.com) see [[Chemistry IA]] and [[Deleted one]]",
      "",
    ].join("\n"),
  );
});

test("lists nest, tasks keep their state, numbers continue", () => {
  const item = (content: DocNode[], attrs?: Record<string, unknown>): DocNode => ({ type: "listItem", attrs, content });
  const md = toMarkdown(
    "",
    doc(
      {
        type: "bulletList",
        content: [
          item([p(text("one")), { type: "bulletList", content: [item([p(text("inner"))])] }]),
          item([p(text("two"))]),
        ],
      },
      { type: "taskList", content: [item([p(text("done"))], { checked: true }), item([p(text("todo"))], { checked: false })] },
      { type: "orderedList", attrs: { start: 3 }, content: [item([p(text("third"))]), item([p(text("fourth"))])] },
    ),
    titles,
  );
  expect(md).toBe(
    ["# Untitled", "", "- one", "  - inner", "- two", "", "- [x] done", "- [ ] todo", "", "3. third", "4. fourth", ""].join("\n"),
  );
});

test("quotes, callouts, code, dividers and tables", () => {
  const cell = (type: string, value: string): DocNode => ({ type, content: [p(text(value))] });
  const md = toMarkdown(
    "T",
    doc(
      { type: "blockquote", content: [p(text("a")), p(text("b"))] },
      { type: "callout", attrs: { tone: "warning" }, content: [p(text("Wear goggles"))] },
      { type: "codeBlock", attrs: { language: "rust" }, content: [text("let x = *y;")] },
      { type: "horizontalRule" },
      {
        type: "table",
        content: [
          { type: "tableRow", content: [cell("tableHeader", "Subject"), cell("tableHeader", "Due")] },
          { type: "tableRow", content: [cell("tableCell", "TOK | essay"), cell("tableCell", "1 Dec")] },
        ],
      },
    ),
    titles,
  );
  expect(md).toBe(
    [
      "# T",
      "",
      "> a",
      ">",
      "> b",
      "",
      "> **WARNING**",
      ">",
      "> Wear goggles",
      "",
      "```rust",
      "let x = *y;",
      "```",
      "",
      "---",
      "",
      "| Subject | Due |",
      "| --- | --- |",
      "| TOK \\| essay | 1 Dec |",
      "",
    ].join("\n"),
  );
});

test("an empty page is just its title, and unknown blocks keep their text", () => {
  expect(toMarkdown("Empty", doc(p()), titles)).toBe("# Empty\n");
  expect(toMarkdown("X", doc({ type: "mystery", content: [p(text("still here"))] }), titles)).toBe("# X\n\nstill here\n");
});

test("math keeps its source and is not escaped", () => {
  const md = toMarkdown(
    "Math",
    doc(
      p(text("Inline "), { type: "mathInline", attrs: { latex: "E = mc^2" } }, text(" and a lone $.")),
      { type: "mathBlock", attrs: { latex: "\\frac{a}{b} = c" } },
    ),
    titles,
  );
  expect(md).toBe(
    ["# Math", "", "Inline $E = mc^2$ and a lone \\$.", "", "$$", "\\frac{a}{b} = c", "$$", ""].join("\n"),
  );
});

test("hard breaks use a backslash and no line ends in a space", () => {
  const md = toMarkdown(
    "Break",
    doc(p(text("one"), { type: "hardBreak" }, text("two"), text(" trailing "))),
    titles,
  );
  expect(md).toBe(["# Break", "", "one\\", "two trailing", ""].join("\n"));
  expect(md).not.toMatch(/[ \t]$/m);
});
