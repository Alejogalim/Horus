import type { Editor } from "@tiptap/core";
import { TEMPLATE_EVENT } from "../../lib/pageTitles";

export interface SlashCommand {
  id: string;
  label: string;
  hint: string;
  /** Extra words the filter matches, besides the label. */
  keywords: string;
  /** What you can type instead of opening the menu. */
  shortcut?: string;
  run: (editor: Editor) => void;
  /** Only offered while the cursor is inside a table. */
  inTable?: boolean;
}

const DATE = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
const TIME = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });

export const SLASH_COMMANDS: SlashCommand[] = [
  {
    id: "text",
    label: "Text",
    hint: "Plain paragraph",
    keywords: "paragraph plain",
    run: (editor) => editor.chain().focus().setParagraph().run(),
  },
  {
    id: "h1",
    label: "Heading 1",
    hint: "Section title",
    keywords: "title big",
    shortcut: "#",
    run: (editor) => editor.chain().focus().setHeading({ level: 1 }).run(),
  },
  {
    id: "h2",
    label: "Heading 2",
    hint: "Subsection",
    keywords: "title medium",
    shortcut: "##",
    run: (editor) => editor.chain().focus().setHeading({ level: 2 }).run(),
  },
  {
    id: "h3",
    label: "Heading 3",
    hint: "Small heading",
    keywords: "title small",
    shortcut: "###",
    run: (editor) => editor.chain().focus().setHeading({ level: 3 }).run(),
  },
  {
    id: "todo",
    label: "To-do list",
    hint: "Boxes you can tick",
    keywords: "todo task check checkbox",
    shortcut: "[]",
    run: (editor) => editor.chain().focus().toggleTaskList().run(),
  },
  {
    id: "bullets",
    label: "Bullet list",
    hint: "Simple list",
    keywords: "unordered points",
    shortcut: "-",
    run: (editor) => editor.chain().focus().toggleBulletList().run(),
  },
  {
    id: "numbers",
    label: "Numbered list",
    hint: "Steps in order",
    keywords: "ordered steps",
    shortcut: "1.",
    run: (editor) => editor.chain().focus().toggleOrderedList().run(),
  },
  {
    id: "quote",
    label: "Quote",
    hint: "Someone else's words",
    keywords: "blockquote cite",
    shortcut: ">",
    run: (editor) => editor.chain().focus().toggleBlockquote().run(),
  },
  {
    id: "code",
    label: "Code block",
    hint: "Monospaced, no formatting",
    keywords: "snippet pre",
    shortcut: "```",
    run: (editor) => editor.chain().focus().toggleCodeBlock().run(),
  },
  {
    id: "note",
    label: "Note",
    hint: "Boxed aside",
    keywords: "callout info box",
    run: (editor) => editor.chain().focus().toggleCallout("note").run(),
  },
  {
    id: "idea",
    label: "Idea",
    hint: "Boxed, marked as an idea",
    keywords: "callout tip box",
    run: (editor) => editor.chain().focus().toggleCallout("idea").run(),
  },
  {
    id: "warning",
    label: "Warning",
    hint: "Boxed, in red",
    keywords: "callout danger important box",
    run: (editor) => editor.chain().focus().toggleCallout("warning").run(),
  },
  {
    id: "image",
    label: "Image",
    hint: "A picture from this computer",
    keywords: "picture photo screenshot",
    // The editor listens for this and opens the file chooser.
    run: (editor) => editor.view.dom.dispatchEvent(new CustomEvent("horus:pick-image", { bubbles: true })),
  },
  {
    id: "link",
    label: "Link to a page",
    hint: "Or type [[",
    keywords: "reference mention backlink",
    shortcut: "[[",
    run: (editor) => editor.chain().focus().insertContent("[[").run(),
  },
  {
    id: "template",
    label: "New page from template",
    hint: "Meeting notes, a lesson, a review, or your own",
    keywords: "template new page create",
    // The shell owns the picker and the page list.
    run: () => window.dispatchEvent(new Event(TEMPLATE_EVENT)),
  },
  {
    id: "math",
    label: "Equation",
    hint: "Inline math, written in LaTeX",
    keywords: "math formula latex katex",
    shortcut: "$",
    run: (editor) =>
      editor.chain().focus().insertContent({ type: "mathInline", attrs: { latex: "x^2" } }).run(),
  },
  {
    id: "math-block",
    label: "Display equation",
    hint: "Math on a line of its own",
    keywords: "math formula latex block katex",
    shortcut: "$$",
    run: (editor) =>
      editor.chain().focus().insertContent({ type: "mathBlock", attrs: { latex: "x^2" } }).run(),
  },
  {
    id: "table",
    label: "Table",
    hint: "3 by 3, with a header row",
    keywords: "grid rows columns",
    run: (editor) => editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run(),
  },
  {
    id: "row",
    label: "Add row",
    hint: "Below this one",
    keywords: "table insert",
    inTable: true,
    run: (editor) => editor.chain().focus().addRowAfter().run(),
  },
  {
    id: "column",
    label: "Add column",
    hint: "To the right",
    keywords: "table insert",
    inTable: true,
    run: (editor) => editor.chain().focus().addColumnAfter().run(),
  },
  {
    id: "delete-row",
    label: "Delete row",
    hint: "The row the cursor is in",
    keywords: "table remove",
    inTable: true,
    run: (editor) => editor.chain().focus().deleteRow().run(),
  },
  {
    id: "delete-column",
    label: "Delete column",
    hint: "The column the cursor is in",
    keywords: "table remove",
    inTable: true,
    run: (editor) => editor.chain().focus().deleteColumn().run(),
  },
  {
    id: "delete-table",
    label: "Delete table",
    hint: "The whole table",
    keywords: "remove",
    inTable: true,
    run: (editor) => editor.chain().focus().deleteTable().run(),
  },
  {
    id: "divider",
    label: "Divider",
    hint: "Line across the page",
    keywords: "rule separator hr",
    shortcut: "---",
    run: (editor) => editor.chain().focus().setHorizontalRule().run(),
  },
  {
    id: "today",
    label: "Today's date",
    hint: "Inserted as text",
    keywords: "date day",
    run: (editor) => editor.chain().focus().insertContent(DATE.format(new Date())).run(),
  },
  {
    id: "now",
    label: "Current time",
    hint: "Inserted as text",
    keywords: "time clock hour",
    run: (editor) => editor.chain().focus().insertContent(TIME.format(new Date())).run(),
  },
];

/**
 * Commands whose label or keywords contain every word of `query`. Inside a
 * table the table commands come first; outside one they are left out.
 */
export function filterCommands(query: string, inTable = false): SlashCommand[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const matching = SLASH_COMMANDS.filter((command) => {
    if (command.inTable && !inTable) return false;
    if (command.id === "table" && inTable) return false;
    const haystack = `${command.label} ${command.keywords}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
  return [...matching.filter((command) => command.inTable), ...matching.filter((command) => !command.inTable)];
}

/** The "/query" being typed right before the cursor, if any. */
export function slashQuery(textBeforeCursor: string): string | null {
  const match = /(?:^|\s)\/([a-z0-9 ]{0,24})$/i.exec(textBeforeCursor);
  if (!match) return null;
  const query = match[1] ?? "";
  // "/ " or two spaces in a row: the person moved on to ordinary text.
  if (query.startsWith(" ") || query.includes("  ")) return null;
  return query;
}
