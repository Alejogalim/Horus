/**
 * Editor pieces Horus adds on top of Tiptap's starter kit: highlight, callout
 * blocks, moving and duplicating blocks from the keyboard, and a few typing
 * shortcuts. Nothing here writes inline styles (the CSP forbids them).
 */
import { Extension, Mark, Node, markInputRule, mergeAttributes, textInputRule } from "@tiptap/core";
import { TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { onPageTitles, pageTitle, requestOpenPage } from "../../lib/pageTitles";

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
      "Mod-d": run(duplicateBlock),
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
      label: {
        default: "",
        parseHTML: (element) => element.textContent ?? "",
        renderHTML: () => ({}),
      },
    };
  },
  parseHTML: () => [{ tag: "a[data-page-id]" }],
  renderHTML: ({ node, HTMLAttributes }) => [
    "a",
    mergeAttributes(HTMLAttributes, { class: "page-link" }),
    String(node.attrs.label),
  ],
  renderText: ({ node }) => `[[${String(node.attrs.label)}]]`,
  addNodeView() {
    return ({ node }) => {
      const pageId = String(node.attrs.pageId);
      const dom = document.createElement("a");
      dom.className = "page-link";
      const paint = () => {
        const title = pageTitle(pageId);
        dom.textContent = title ?? (String(node.attrs.label) || "Untitled");
        dom.toggleAttribute("data-missing", title === undefined);
        dom.title = title === undefined ? "This page no longer exists" : "Open page";
      };
      paint();
      const stop = onPageTitles(paint);
      dom.addEventListener("click", (event) => {
        event.preventDefault();
        if (pageTitle(pageId) !== undefined) requestOpenPage(pageId);
      });
      return { dom, destroy: stop };
    };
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
