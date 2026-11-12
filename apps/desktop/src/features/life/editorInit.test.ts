// @vitest-environment happy-dom
import Collaboration from "@tiptap/extension-collaboration";
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

const FROM_BACKEND = Symbol("backend");

/** Opens an editor exactly like PageEditor does and records outgoing updates. */
async function openPage(state?: Uint8Array) {
  const doc = new Y.Doc();
  if (state) Y.applyUpdate(doc, state, FROM_BACKEND);
  const sent: Uint8Array[] = [];
  doc.on("update", (update: Uint8Array, origin: unknown) => {
    if (origin !== FROM_BACKEND) sent.push(update);
  });
  const editor = new Editor({
    element: document.createElement("div"),
    extensions: [StarterKit.configure({ undoRedo: false }), Collaboration.configure({ document: doc })],
    injectCSS: false,
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
  const state_ = Y.encodeStateAsUpdate(doc);
  editor.destroy();
  doc.destroy();
  return { sent, state: state_ };
}

describe("opening a page in the editor", () => {
  it("sends no update when an unedited page is opened, on any open", async () => {
    const first = await openPage();
    // Measured: y-prosemirror renders the empty fragment as a paragraph in
    // ProseMirror only and writes nothing to the Y.Doc until the user types.
    expect(first.sent).toHaveLength(0);

    // The real flow persists whatever was sent, then reopens the same page.
    const persisted = first.sent.length > 0 ? Y.mergeUpdates(first.sent) : first.state;
    const second = await openPage(persisted);
    const third = await openPage(persisted);
    expect(second.sent).toHaveLength(0);
    expect(third.sent).toHaveLength(0);
  });
});
