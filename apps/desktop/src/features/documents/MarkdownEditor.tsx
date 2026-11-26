/**
 * The in-Horus Markdown editor. A Markdown document loads as Yjs state the
 * Rust side converts (the same conversion an imported page goes through), is
 * edited with the same Tiptap set the Life editor uses, and saving converts
 * the document back to Markdown without a title heading — the file's own
 * headings are content. A save is explicit: the document is a versioned
 * artifact, not a page with a debounce.
 */
import type { Editor as TiptapEditor } from "@tiptap/core";
import Collaboration from "@tiptap/extension-collaboration";
import { TaskItem, TaskList } from "@tiptap/extension-list";
import { TableKit } from "@tiptap/extension-table";
import StarterKit from "@tiptap/starter-kit";
import { Placeholder } from "@tiptap/extensions";
import { EditorContent, useEditor } from "@tiptap/react";
import { useCallback, useEffect, useState } from "react";
import * as Y from "yjs";

import { IpcCallError, ipc, type DocumentItem } from "../../lib/ipc";
import { markdownBody, type DocNode } from "../../lib/markdown";
import type { SaveState } from "../../lib/saveIndicator";
import { pageTitle } from "../../lib/pageTitles";
import {
  Callout,
  Highlight,
  MathBlock,
  MathInline,
  PageLink,
  SmartText,
} from "../life/extensions";
import { SaveIndicator } from "../life/SaveIndicator";
import { Icon } from "../../components/Icon";

/** Applied first, so the editor starts from the file's own content. */
const FROM_DOCUMENT = "from-document";

interface Props {
  document: DocumentItem;
  /** Shows a short message to the person. */
  onReport: (message: string) => void;
  /** Left with the editor's Markdown when the owner leaves the view. */
  onClosed: () => void;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError ? error.message : fallback;
}

/** A ready Tiptap editor, as `useEditor` hands it over. */
type ReadyEditor = TiptapEditor;

interface EditorProps {
  editor: ReadyEditor;
  item: DocumentItem;
  version: number | null;
  save: { state: SaveState; at: number };
  setSaveState: (state: SaveState) => void;
  onReport: (message: string) => void;
  onClosed: () => void;
}

export function MarkdownEditor(props: Props) {
  const item = props.document;
  // One Y.Doc per mount; the parent keys this component by document id, so a
  // new document remounts it and this starts empty. The effect only loads
  // data: every setState inside it runs in a callback, not its body.
  const [doc] = useState(() => new Y.Doc());
  const [error, setError] = useState<string | null>(null);
  const [version, setVersion] = useState<number | null>(null);
  const [ready, setReady] = useState(false);
  const [save, setSave] = useState<{ state: SaveState; at: number }>({
    state: "idle",
    at: 0,
  });
  const setSaveState = useCallback(
    (state: SaveState) =>
      setSave((previous) => ({
        state,
        at: Math.max(performance.now(), previous.at + 0.001),
      })),
    [],
  );

  // Load once per document; the Yjs state comes in through the editor.
  useEffect(() => {
    let cancelled = false;
    ipc
      .documentEditLoad(item.id)
      .then((edit) => {
        if (cancelled) return;
        setVersion(edit.version);
        try {
          Y.applyUpdate(doc, edit.state, FROM_DOCUMENT);
          setReady(true);
        } catch {
          setError("This document couldn't be opened for editing.");
        }
      })
      .catch((loadError: unknown) => {
        if (cancelled) return;
        setError(messageOf(loadError, "This document couldn't be opened for editing."));
      });
    return () => {
      cancelled = true;
      doc.destroy();
      void ipc.documentEditClose(item.id).catch(() => undefined);
    };
  }, [item.id, doc]);

  // An editor per document: created only once the document is ready, and the
  // options are an object rather than a factory (the factory form is for SSR).
  const editor = useEditor(
    {
      extensions: [
        StarterKit.configure({ undoRedo: false, link: { openOnClick: false, defaultProtocol: "https" } }),
        Collaboration.configure({ document: doc }),
        TaskList,
        TaskItem.configure({ nested: true }),
        Placeholder.configure({ placeholder: "" }),
        Highlight,
        Callout,
        SmartText,
        PageLink,
        MathInline,
        MathBlock,
        TableKit.configure({ table: { resizable: false } }),
      ],
      injectCSS: false,
      editable: ready,
      immediatelyRender: false,
    },
    [ready],
  );

  if (error) {
    return (
      <article className="doc">
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      </article>
    );
  }
  if (!editor) {
    return (
      <div className="doc-preview-empty">
        <p className="panel-text">Opening the editor…</p>
      </div>
    );
  }
  return (
    <EditorSurface
      editor={editor}
      item={item}
      version={version}
      save={save}
      setSaveState={setSaveState}
      onReport={props.onReport}
      onClosed={props.onClosed}
    />
  );
}

function EditorSurface({
  editor,
  item,
  version,
  save,
  setSaveState,
  onReport,
  onClosed,
}: EditorProps) {
  const saveNow = useCallback(async () => {
    setSaveState("saving");
    const markdown = markdownBody(editor.getJSON() as DocNode, pageTitle);
    try {
      const changed = await ipc.documentEditSave(item.id, markdown);
      setSaveState("saved");
      if (changed) {
        onReport("Saved as a new version.");
      }
    } catch (error) {
      setSaveState("error");
      onReport(messageOf(error, "The document couldn't be saved."));
    }
  }, [editor, item.id, onReport, setSaveState]);

  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key === "s") {
        event.preventDefault();
        void saveNow();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [saveNow]);

  return (
    <div className="doc">
      <header className="doc-head">
        <p className="doc-meta">
          <span>{item.name}</span>
          {version !== null && <span>v{version}</span>}
          <SaveIndicator state={save.state} at={save.at} />
          <button className="btn btn-quiet" onClick={() => void saveNow()}>
            Save
          </button>
          <button
            className="btn btn-quiet"
            onClick={() => {
              void ipc.documentEditClose(item.id).catch(() => undefined);
              onClosed();
            }}
          >
            Close editor
          </button>
        </p>
      </header>
      <EditorContent editor={editor} className="doc-body" />
    </div>
  );
}
