import type { Editor } from "@tiptap/core";

export interface SlashCommand {
  id: string;
  label: string;
  hint: string;
  /** Extra words the filter matches, besides the label. */
  keywords: string;
  /** What you can type instead of opening the menu. */
  shortcut?: string;
  run: (editor: Editor) => void;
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

/** Commands whose label or keywords contain every word of `query`. */
export function filterCommands(query: string): SlashCommand[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return SLASH_COMMANDS.filter((command) => {
    const haystack = `${command.label} ${command.keywords}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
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
