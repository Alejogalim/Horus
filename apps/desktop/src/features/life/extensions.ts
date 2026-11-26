/**
 * Editor pieces Horus adds on top of Tiptap's starter kit: highlight, callout
 * blocks, moving and duplicating blocks from the keyboard, and a few typing
 * shortcuts. Nothing here writes inline styles (the CSP forbids them).
 */
import {
  Extension,
  InputRule,
  Mark,
  Node,
  markInputRule,
  mergeAttributes,
  nodeInputRule,
  textInputRule,
  type NodeViewRendererProps,
} from "@tiptap/core";
import { TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import katex from "katex";
import {
  documentTitle,
  onPageTitles,
  pageIcon,
  pageTitle,
  requestOpenDocument,
  requestOpenOrganizer,
  requestOpenPage,
} from "../../lib/pageTitles";
import { pageIconGlyph } from "./PageIcon";

export type CalloutTone = "note" | "idea" | "warning";

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    highlight: { toggleHighlight: () => ReturnType };
    callout: { toggleCallout: (tone: CalloutTone) => ReturnType };
  }
}

/** ==text== or Ctrl+Shift+H. */
export const Highlight = Mark.create({
  name: "highlight",
  parseHTML: () => [{ tag: "mark" }],
  renderHTML: ({ HTMLAttributes }) => ["mark", HTMLAttributes, 0],
  addCommands() {
    return { toggleHighlight: () => ({ commands }) => commands.toggleMark(this.name) };
  },
  addKeyboardShortcuts() {
    return { "Mod-Shift-h": () => this.editor.commands.toggleHighlight() };
  },
  addInputRules() {
    return [markInputRule({ find: /(?:^|\s)(==(?!\s+==)([^=]+)==)$/, type: this.type })];
  },
});

/** A boxed aside: a note, an idea or a warning. Holds any blocks. */
export const Callout = Node.create({
  name: "callout",
  group: "block",
  content: "block+",
  defining: true,
  addAttributes() {
    return {
      tone: {
        default: "note",
        parseHTML: (element) => element.getAttribute("data-tone") ?? "note",
        renderHTML: (attributes) => ({ "data-tone": attributes.tone as string }),
      },
    };
  },
  parseHTML: () => [{ tag: "div.callout" }],
  renderHTML: ({ HTMLAttributes }) => ["div", mergeAttributes(HTMLAttributes, { class: "callout" }), 0],
  addCommands() {
    return {
      toggleCallout:
        (tone) =>
        ({ commands }) =>
          commands.toggleWrap(this.name, { tone }),
    };
  },
});

/** Position and node of the top-level block that holds the cursor. */
function currentBlock(state: EditorState) {
  const { $from } = state.selection;
  if ($from.depth === 0) return null;
  const index = $from.index(0);
  return { index, pos: $from.before(1), node: state.doc.child(index), offset: $from.pos - $from.before(1) };
}

/** Moves the block under the cursor one place up or down, cursor included. */
export function moveBlock(state: EditorState, direction: -1 | 1): Transaction | null {
  const block = currentBlock(state);
  if (!block) return null;
  const targetIndex = block.index + direction;
  if (targetIndex < 0 || targetIndex >= state.doc.childCount) return null;
  const neighbour = state.doc.child(targetIndex);
  const target = direction === -1 ? block.pos - neighbour.nodeSize : block.pos + neighbour.nodeSize;
  const tr = state.tr.delete(block.pos, block.pos + block.node.nodeSize).insert(target, block.node);
  return tr.setSelection(TextSelection.near(tr.doc.resolve(target + block.offset))).scrollIntoView();
}

export function duplicateBlock(state: EditorState): Transaction | null {
  const block = currentBlock(state);
  if (!block) return null;
  const after = block.pos + block.node.nodeSize;
  const tr = state.tr.insert(after, block.node);
  return tr.setSelection(TextSelection.near(tr.doc.resolve(after + block.offset))).scrollIntoView();
}

export const BlockKeys = Extension.create({
  name: "blockKeys",
  addKeyboardShortcuts() {
    const run = (make: (state: EditorState) => Transaction | null) => () => {
      const tr = make(this.editor.state);
      if (!tr) return false;
      this.editor.view.dispatch(tr);
      return true;
    };
    return {
      "Alt-ArrowUp": run((state) => moveBlock(state, -1)),
      "Alt-ArrowDown": run((state) => moveBlock(state, 1)),
      // Ctrl+D belongs to the daily note; duplicating a block keeps a shifted
      // variant so both remain reachable.
      "Mod-Shift-d": run(duplicateBlock),
    };
  },
});

/** -> becomes an arrow, and so on. */
export const SmartText = Extension.create({
  name: "smartText",
  addInputRules() {
    return [
      textInputRule({ find: /->$/, replace: "→" }),
      textInputRule({ find: /<-$/, replace: "←" }),
      textInputRule({ find: /=>$/, replace: "⇒" }),
      textInputRule({ find: /\.\.\.$/, replace: "…" }),
    ];
  },
});

/**
 * A link to another page, written by typing `[[`. It stores the page's id, so
 * renaming the target does not break it; the text shown is always the target's
 * current title. `label` is the title at the time of linking, kept for search
 * and for when the target is gone.
 */
export const PageLink = Node.create({
  name: "pageLink",
  group: "inline",
  inline: true,
  atom: true,
  addAttributes() {
    return {
      pageId: {
        default: "",
        parseHTML: (element) => element.getAttribute("data-page-id") ?? "",
        renderHTML: (attributes) => ({ "data-page-id": attributes.pageId as string }),
      },
      documentId: {
        default: "",
        parseHTML: (element) => element.getAttribute("data-document-id") ?? "",
        renderHTML: (attributes) => ({ "data-document-id": attributes.documentId as string }),
      },
      eventId: {
        default: "",
        parseHTML: (element) => element.getAttribute("data-event-id") ?? "",
        renderHTML: (attributes) => ({ "data-event-id": attributes.eventId as string }),
      },
      label: {
        default: "",
        parseHTML: (element) => element.textContent ?? "",
        renderHTML: () => ({}),
      },
    };
  },
  parseHTML: () => [{ tag: "a[data-page-id], a[data-document-id], a[data-event-id]" }],
  renderHTML: ({ node, HTMLAttributes }) => [
    "a",
    mergeAttributes(HTMLAttributes, { class: "page-link" }),
    String(node.attrs.label),
  ],
  renderText: ({ node }) => `[[${String(node.attrs.label)}]]`,
  addNodeView() {
    return ({ node }) => {
      const pageId = String(node.attrs.pageId);
      const documentId = String(node.attrs.documentId ?? "");
      const eventId = String(node.attrs.eventId ?? "");
      const dom = document.createElement("a");
      dom.className = "page-link";
      const paint = () => {
        if (eventId) {
          // The event's title is read from the page's own text, so it is
          // honest even when the schedule is not in the vault's sync window.
          const title = String(node.attrs.label) || "Event";
          dom.textContent = `\u{1F5D3} ${title}`;
          dom.title = "Open in the Organizer";
          return;
        }
        if (documentId) {
          const name = documentTitle(documentId);
          dom.textContent = `\u{1F4C4} ${name ?? (String(node.attrs.label) || "Untitled")}`;
          dom.toggleAttribute("data-missing", name === undefined);
          dom.title = name === undefined ? "This document no longer exists" : "Open document";
          return;
        }
        const title = pageTitle(pageId);
        const icon = pageIconGlyph(pageIcon(pageId));
        dom.textContent = `${icon ? `${icon} ` : ""}${title ?? (String(node.attrs.label) || "Untitled")}`;
        dom.toggleAttribute("data-missing", title === undefined);
        dom.title = title === undefined ? "This page no longer exists" : "Open page";
      };
      paint();
      const stop = onPageTitles(paint);
      dom.addEventListener("click", (event) => {
        event.preventDefault();
        if (eventId) {
          requestOpenOrganizer(eventId);
        } else if (documentId) {
          if (documentTitle(documentId) !== undefined) requestOpenDocument(documentId);
        } else if (pageTitle(pageId) !== undefined) {
          requestOpenPage(pageId);
        }
      });
      return { dom, destroy: stop };
    };
  },
});

/**
 * Math, rendered by KaTeX with its MathML output. MathML uses no inline
 * styles, so the app's strict `style-src 'self'` policy stays as it is and no
 * stylesheet has to be relaxed for equations.
 */
function renderMath(latex: string, display: boolean): HTMLElement {
  const holder = document.createElement("span");
  holder.className = "math-render";
  try {
    // KaTeX builds this string itself from `latex`; `trust: false` keeps
    // commands such as \href out of the result.
    holder.innerHTML = katex.renderToString(latex || "\\square", {
      displayMode: display,
      output: "mathml",
      throwOnError: false,
      strict: "ignore",
      trust: false,
    });
  } catch {
    holder.textContent = latex;
  }
  return holder;
}

/** A math node that shows the equation and becomes an input when clicked. */
function mathNodeView(display: boolean) {
  return ({ node, editor, getPos }: NodeViewRendererProps) => {
    const dom = document.createElement(display ? "div" : "span");
    dom.className = display ? "math math-block" : "math math-inline";
    dom.contentEditable = "false";
    dom.setAttribute("role", "button");
    let latex = String(node.attrs.latex ?? "");

    const paint = () => {
      dom.replaceChildren(renderMath(latex, display));
      dom.title = latex ? "Click to edit the equation" : "Click to write an equation";
      dom.setAttribute("aria-label", latex ? `Equation: ${latex}` : "Equation");
    };
    const commit = (value: string) => {
      latex = value;
      const at = typeof getPos === "function" ? getPos() : undefined;
      if (typeof at === "number") {
        editor.view.dispatch(editor.state.tr.setNodeMarkup(at, undefined, { latex }));
      }
      paint();
    };
    const edit = () => {
      const input = document.createElement(display ? "textarea" : "input");
      input.className = "math-input";
      input.value = latex;
      input.spellcheck = false;
      input.setAttribute("aria-label", "Equation");
      if (display) (input as HTMLTextAreaElement).rows = 2;
      let finished = false;
      const done = (save: boolean) => {
        if (finished) return;
        finished = true;
        input.blur();
        if (save) commit(input.value.trim());
        else paint();
      };
      input.addEventListener("keydown", (event: Event) => {
        const key = (event as KeyboardEvent).key;
        if (key === "Enter" && !(event as KeyboardEvent).shiftKey) {
          event.preventDefault();
          done(true);
        } else if (key === "Escape") {
          event.preventDefault();
          done(false);
        }
      });
      input.addEventListener("blur", () => {
        // Leaving the field keeps what was typed, like any other edit.
        if (dom.contains(input)) done(true);
      });
      dom.replaceChildren(input);
      input.focus();
      input.select();
    };
    dom.addEventListener("click", (event) => {
      if (dom.querySelector(".math-input")) return;
      event.preventDefault();
      edit();
    });
    paint();

    return {
      dom,
      // Swapping the equation for an input is our own change, not a document
      // edit ProseMirror should redraw.
      ignoreMutation: () => true,
      // The editing field keeps its keys: Enter saves, Escape cancels.
      stopEvent: (event: Event) =>
        event.target instanceof HTMLElement && !!event.target.closest(".math-input"),
      update: (updated: NodeViewRendererProps["node"]) => {
        if (updated.type.name !== node.type.name) return false;
        latex = String(updated.attrs.latex ?? "");
        paint();
        return true;
      },
    };
  };
}

function mathAttributes() {
  return {
    latex: {
      default: "",
      parseHTML: (element: HTMLElement) => element.getAttribute("data-latex") ?? "",
      renderHTML: (attributes: Record<string, unknown>) => ({ "data-latex": String(attributes.latex ?? "") }),
    },
  };
}

/** `$x$`, typed or inserted from the slash menu. */
export const MathInline = Node.create({
  name: "mathInline",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addAttributes: mathAttributes,
  parseHTML: () => [{ tag: "span[data-math='inline']" }],
  renderHTML: ({ node }) => [
    "span",
    { "data-math": "inline", "data-latex": String(node.attrs.latex ?? "") },
    `$${String(node.attrs.latex ?? "")}$`,
  ],
  renderText: ({ node }) => `$${String(node.attrs.latex ?? "")}$`,
  addInputRules() {
    return [
      nodeInputRule({
        // The character before the opening dollar keeps ordinary text intact.
        find: /(?<=[^$])\$([^$\n]+)\$$/,
        type: this.type,
        getAttributes: (match) => ({ latex: match[1] ?? "" }),
      }),
      nodeInputRule({
        // The same at the very start of a line, where there is no character
        // before the dollar.
        find: /^\$([^$\n]+)\$$/,
        type: this.type,
        getAttributes: (match) => ({ latex: match[1] ?? "" }),
      }),
    ];
  },
  addNodeView() {
    return mathNodeView(false);
  },
});

/** `$$…$$`, a displayed equation on its own block. */
export const MathBlock = Node.create({
  name: "mathBlock",
  group: "block",
  atom: true,
  selectable: true,
  addAttributes: mathAttributes,
  parseHTML: () => [{ tag: "div[data-math='block']" }],
  renderHTML: ({ node }) => [
    "div",
    { "data-math": "block", "data-latex": String(node.attrs.latex ?? "") },
    `$$${String(node.attrs.latex ?? "")}$$`,
  ],
  renderText: ({ node }) => `$$${String(node.attrs.latex ?? "")}$$`,
  addInputRules() {
    const type = this.type;
    return [
      new InputRule({
        // A paragraph that is only `$$…$$` becomes a displayed equation.
        find: /^\$\$([^$]+)\$\$$/,
        handler: ({ state, range, match }) => {
          const latex = match[1] ?? "";
          const { tr } = state;
          const $from = state.selection.$from;
          // Replace the whole paragraph, so the block lands where it belongs.
          if ($from.depth > 0) {
            const start = $from.before($from.depth);
            const end = $from.after($from.depth);
            tr.replaceWith(start, end, type.create({ latex }));
          } else {
            tr.replaceWith(range.from, range.to, type.create({ latex }));
          }
        },
      }),
    ];
  },
  addNodeView() {
    return mathNodeView(true);
  },
});

/** The "[[query" being typed right before the cursor, if any. */
export function pageLinkQuery(textBeforeCursor: string): string | null {
  const match = /\[\[([^[\]\n]{0,40})$/.exec(textBeforeCursor);
  return match ? (match[1] ?? "") : null;
}

/** What the person typed as a link target, as an address the system can open. */
export function normalizeUrl(input: string): string | null {
  const text = input.trim();
  if (!text || /\s/.test(text)) return null;
  if (/^(https?:\/\/|mailto:)/i.test(text)) return text;
  if (/^[a-z][a-z0-9+.-]*:/i.test(text)) return null; // some other scheme
  if (/^[^@/]+@[^@/]+\.[^@/]+$/.test(text)) return `mailto:${text}`;
  return text.includes(".") ? `https://${text}` : null;
}

const MAX_IMAGE_BYTES = 1_500_000;
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    image: { insertImage: (src: string, name: string) => ReturnType };
  }
}

/**
 * A picture stored inside the page itself (as a data URL), so it is encrypted
 * and synced with the page and never loaded from the network.
 */
export const Image = Node.create({
  name: "image",
  group: "block",
  atom: true,
  draggable: true,
  addAttributes() {
    return {
      src: { default: "" },
      name: { default: "image", parseHTML: (element) => element.getAttribute("alt") ?? "image" },
    };
  },
  parseHTML: () => [{ tag: "img[src^='data:image/']" }],
  renderHTML: ({ node }) => {
    const src = String(node.attrs.src);
    // Only embedded pictures: a remote address is never rendered.
    return ["img", { src: src.startsWith("data:image/") ? src : "", alt: String(node.attrs.name), class: "doc-image" }];
  },
  addCommands() {
    return {
      insertImage:
        (src, name) =>
        ({ commands }) =>
          commands.insertContent({ type: this.name, attrs: { src, name } }),
    };
  },
});

/** Reads a picture file as a data URL. Rejects with a message for the person. */
export function readImage(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!IMAGE_TYPES.includes(file.type)) {
      reject(new Error("Only PNG, JPEG, GIF and WebP pictures can be added."));
      return;
    }
    if (file.size > MAX_IMAGE_BYTES) {
      reject(new Error("That picture is larger than 1.5 MB. Make it smaller and try again."));
      return;
    }
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error("The picture couldn't be read."));
    reader.readAsDataURL(file);
  });
}
