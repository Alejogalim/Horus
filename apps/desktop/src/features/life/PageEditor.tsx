import { useEffect, useState } from "react";
import * as Y from "yjs";
import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import Collaboration from "@tiptap/extension-collaboration";
import { Icon } from "../../components/Icon";
import { ipc, type Page } from "../../lib/ipc";
import { registerSaver } from "../../lib/saveRegistry";
import { createUpdateBatcher } from "../../lib/updateBatcher";

const SAVE_DELAY_MS = 400;
/** Transaction origin for state that came from Rust, so it is not echoed back. */
const FROM_BACKEND = Symbol("backend");

export type SaveState = "idle" | "pending" | "saving" | "saved" | "error";

interface Props {
  page: Page;
  hue: number;
  /** Must be a stable function (a state setter), as it is an effect dependency. */
  onSaveState: (state: SaveState) => void;
}

const DATE_FORMAT = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "long",
  year: "numeric",
});

export function PageEditor({ page, hue, onSaveState }: Props) {
  const pageId = page.id;
  const [loaded, setLoaded] = useState<Y.Doc | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let unregister: (() => void) | null = null;
    const doc = new Y.Doc();
    const batcher = createUpdateBatcher({
      delayMs: SAVE_DELAY_MS,
      send: async (update) => {
        if (!cancelled) onSaveState("saving");
        await ipc.pageAppendUpdate(pageId, update);
        if (!cancelled) {
          setError(null);
          onSaveState("saved");
        }
      },
      onError: () => {
        if (cancelled) return;
        setError("Your last change isn't saved yet. Keep this page open; Horus will try again.");
        onSaveState("error");
      },
    });
    // Save pending edits, then let Rust fold them into the compacted state.
    // Rejects if saving fails, so callers (lock, window close) can stop.
    const save = async () => {
      await batcher.flush();
      await ipc.pageClose(pageId);
    };
    const onUpdate = (update: Uint8Array, origin: unknown) => {
      if (origin === FROM_BACKEND) return;
      batcher.push(update);
      onSaveState("pending");
    };

    ipc
      .pageLoad(pageId)
      .then(({ state }) => {
        if (cancelled) return;
        Y.applyUpdate(doc, state, FROM_BACKEND);
        doc.on("update", onUpdate);
        unregister = registerSaver(save);
        setLoaded(doc);
      })
      .catch(() => {
        if (!cancelled) setError("This page couldn't be opened. Pick it again from the list.");
      });

    return () => {
      cancelled = true;
      doc.off("update", onUpdate);
      if (!unregister) {
        doc.destroy();
        return;
      }
      // Page closed or switched: save and compact. If that fails the saver
      // stays registered, so locking or closing the window still retries it
      // and refuses to discard the edits.
      const release = unregister;
      void save().then(
        () => {
          release();
          batcher.dispose();
          doc.destroy();
        },
        () => undefined,
      );
    };
  }, [pageId, onSaveState]);

  if (error && !loaded) {
    return (
      <article className="doc">
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      </article>
    );
  }

  return (
    <article className="doc">
      <header className="doc-head">
        <span className="gem gem-large" data-hue={hue} />
        <h1 className="doc-title">{page.title || "Untitled"}</h1>
        {page.createdAt > 0 && (
          <p className="doc-meta">Created {DATE_FORMAT.format(new Date(page.createdAt))}</p>
        )}
      </header>
      {error && (
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      )}
      {loaded ? (
        <Surface doc={loaded} />
      ) : (
        <div className="skeleton" role="status" aria-label="Opening page">
          <span />
          <span />
          <span />
        </div>
      )}
    </article>
  );
}

function Surface({ doc }: { doc: Y.Doc }) {
  const editor = useEditor({
    extensions: [
      // Collaboration brings its own undo manager.
      StarterKit.configure({ undoRedo: false }),
      Collaboration.configure({ document: doc }),
    ],
    // The production CSP forbids inline styles; editor CSS lives in index.css.
    injectCSS: false,
  });
  return <EditorContent editor={editor} className="editor" aria-label="Page content" />;
}
