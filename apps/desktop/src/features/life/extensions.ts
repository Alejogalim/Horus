/**
 * Editor pieces Horus adds on top of Tiptap's starter kit: highlight, callout
 * blocks, moving and duplicating blocks from the keyboard, and a few typing
 * shortcuts. Nothing here writes inline styles (the CSP forbids them).
 */
import { Extension, Mark, Node, markInputRule, mergeAttributes, textInputRule } from "@tiptap/core";
import { TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";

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
