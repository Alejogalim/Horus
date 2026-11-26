/**
 * Turns a page (the editor's JSON document) into Markdown. Covers every block
 * and mark Horus has; anything unknown is exported as its plain text, so an
 * export never silently drops words.
 */
export interface DocNode {
  type?: string;
  text?: string;
  attrs?: Record<string, unknown>;
  marks?: { type: string; attrs?: Record<string, unknown> }[];
  content?: DocNode[];
}

type TitleLookup = (pageId: string) => string | undefined;

const MARK_WRAP: Record<string, [string, string]> = {
  bold: ["**", "**"],
  italic: ["*", "*"],
  strike: ["~~", "~~"],
  highlight: ["==", "=="],
  underline: ["<u>", "</u>"],
};

function inline(
  nodes: DocNode[] | undefined,
  titles: TitleLookup,
  documents?: TitleLookup,
  events?: TitleLookup,
): string {
  let out = "";
  for (const node of nodes ?? []) {
    if (node.type === "hardBreak") {
      // A backslash break, so no exported line ends in a space.
      out += "\\\n";
    } else if (node.type === "pageLink") {
      const documentId = String(node.attrs?.documentId ?? "");
      if (documentId) {
        const name = documents?.(documentId) ?? String(node.attrs?.label ?? "Untitled");
        out += `[[${name}]]`;
        continue;
      }
      const eventId = String(node.attrs?.eventId ?? "");
      if (eventId) {
        out += `[[${events?.(eventId) ?? String(node.attrs?.label ?? "Untitled")}]]`;
        continue;
      }
      const id = String(node.attrs?.pageId ?? "");
      out += `[[${titles(id) ?? String(node.attrs?.label ?? "Untitled")}]]`;
    } else if (node.type === "image") {
      out += `![${escapeAlt(String(node.attrs?.name ?? "image"))}]()`;
    } else if (node.type === "mathInline") {
      // LaTeX is written exactly as typed, never escaped.
      out += `$${String(node.attrs?.latex ?? "")}$`;
    } else if (node.type === "text") {
      const marks = node.marks ?? [];
      let text = node.text ?? "";
      if (marks.some((mark) => mark.type === "code")) {
        text = `\`${text}\``;
      } else {
        // Escape what would otherwise turn into formatting, including a lone
        // dollar that would otherwise re-import as an equation.
        text = text.replace(/([\\`*_[\]$])/g, "\\$1");
        // Markers go inside the surrounding spaces, or Markdown ignores them.
        const [, lead = "", core = "", trail = ""] = /^(\s*)(.*?)(\s*)$/s.exec(text) ?? [];
        let wrapped = core;
        for (const mark of marks) {
          const wrap = MARK_WRAP[mark.type];
          if (wrap && wrapped) wrapped = `${wrap[0]}${wrapped}${wrap[1]}`;
        }
        text = `${lead}${wrapped}${trail}`;
      }
      const link = marks.find((mark) => mark.type === "link");
      out += link ? `[${text}](${String(link.attrs?.href ?? "")})` : text;
    } else {
      out += inline(node.content, titles, documents, events);
    }
  }
  return out;
}

/** Prefixes every line; blank lines get `blank` (nothing, or a bare ">"). */
function indent(text: string, prefix: string, firstPrefix = prefix, blank = ""): string {
  return text
    .split("\n")
    .map((line, index) => (index === 0 ? firstPrefix : line ? prefix : blank) + line)
    .join("\n");
}

const quote = (text: string) => indent(text, "> ", "> ", ">");

function list(node: DocNode, titles: TitleLookup, documents?: TitleLookup, events?: TitleLookup): string {
  const start = Number(node.attrs?.start ?? 1);
  return (node.content ?? [])
    .map((item, index) => {
      const marker =
        node.type === "orderedList"
          ? `${start + index}. `
          : node.type === "taskList"
            ? `- [${item.attrs?.checked ? "x" : " "}] `
            : "- ";
      // Blocks inside one item are separated by a single newline for the
      // first nested list, a blank line otherwise.
      const body = blocks(item.content, titles, documents, events, "\n");
      return indent(body, " ".repeat(marker.length), marker);
    })
    .join("\n");
}

function cellText(cell: DocNode, titles: TitleLookup, documents?: TitleLookup, events?: TitleLookup): string {
  return blocks(cell.content, titles, documents, events, " ").replace(/\n/g, " ").replace(/\|/g, "\\|").trim();
}

function table(node: DocNode, titles: TitleLookup, documents?: TitleLookup, events?: TitleLookup): string {
  const rows = (node.content ?? []).map((row) => (row.content ?? []).map((cell) => cellText(cell, titles, documents, events)));
  const width = Math.max(0, ...rows.map((row) => row.length));
  if (width === 0) return "";
  const line = (cells: string[]) => `| ${Array.from({ length: width }, (_, i) => cells[i] ?? "").join(" | ")} |`;
  const [head = [], ...body] = rows;
  return [line(head), line(Array.from({ length: width }, () => "---")), ...body.map(line)].join("\n");
}

function block(node: DocNode, titles: TitleLookup, documents?: TitleLookup, events?: TitleLookup): string {
  switch (node.type) {
    case "paragraph":
      return inline(node.content, titles, documents, events);
    case "heading":
      return `${"#".repeat(Math.min(6, Math.max(1, Number(node.attrs?.level ?? 1))))} ${inline(node.content, titles, documents, events)}`;
    case "bulletList":
    case "orderedList":
    case "taskList":
      return list(node, titles, documents, events);
    case "blockquote":
      return quote(blocks(node.content, titles, documents, events, undefined));
    case "callout": {
      const tone = String(node.attrs?.tone ?? "note").toUpperCase();
      return quote(`**${tone}**\n\n${blocks(node.content, titles, documents, events)}`);
    }
    case "codeBlock": {
      const code = (node.content ?? []).map((child) => child.text ?? "").join("");
      return `\`\`\`${String(node.attrs?.language ?? "")}\n${code}\n\`\`\``;
    }
    case "horizontalRule":
      return "---";
    case "table":
      return table(node, titles, documents, events);
    case "image":
      return `![${escapeAlt(String(node.attrs?.name ?? "image"))}]()`;
    case "mathBlock":
      return `$$\n${String(node.attrs?.latex ?? "")}\n$$`;
    default:
      return node.content ? blocks(node.content, titles, documents, events) : inline([node], titles, documents, events);
  }
}

function blocks(
  nodes: DocNode[] | undefined,
  titles: TitleLookup,
  documents?: TitleLookup,
  events?: TitleLookup,
  separator = "\n\n",
): string {
  return (nodes ?? [])
    .map((node) => block(node, titles, documents, events))
    .filter((text) => text !== "")
    .join(separator);
}

/** The whole page: its title as a top heading, then its content. */
export function toMarkdown(
  title: string,
  doc: DocNode,
  titles: TitleLookup,
  documents?: TitleLookup,
  events?: TitleLookup,
): string {
  const body = blocks(doc.content, titles, documents, events);
  const page = `# ${title || "Untitled"}\n${body ? `\n${body}\n` : ""}`;
  // No line ends in a space: a hard break is a backslash, not two spaces.
  return page.replace(/[ \t]+$/gm, "");
}

/** Body only, no title heading: what a Markdown document saves back as. */
export function markdownBody(
  doc: DocNode,
  titles: TitleLookup,
  documents?: TitleLookup,
  events?: TitleLookup,
): string {
  const body = blocks(doc.content, titles, documents, events);
  return (body ? `${body}\n` : "").replace(/[ \t]+$/gm, "");
}

/** Escape what would end a picture's alt text early; same as the Rust converter. */
function escapeAlt(text: string): string {
  return text.replace(/[\\[\]]/g, "\\$&");
}
