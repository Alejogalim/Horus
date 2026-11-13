import { memo, useCallback, useEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import * as Y from "yjs";
import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import Collaboration from "@tiptap/extension-collaboration";
import { TaskItem, TaskList } from "@tiptap/extension-list";
import { Placeholder } from "@tiptap/extensions";
import { Icon } from "../../components/Icon";
import { ipc, type Page } from "../../lib/ipc";
import { registerSaver } from "../../lib/saveRegistry";
import { createUpdateBatcher } from "../../lib/updateBatcher";
import { BlockKeys, Callout, Highlight, SmartText } from "./extensions";
import { filterCommands, slashQuery, type SlashCommand } from "./slashCommands";

const SAVE_DELAY_MS = 400;
/** Transaction origin for state that came from Rust, so it is not echoed back. */
const FROM_BACKEND = Symbol("backend");

export type SaveState = "idle" | "pending" | "saving" | "saved" | "error";

interface Props {
  page: Page;
  /** Must be a stable function (a state setter), as it is an effect dependency. */
  onSaveState: (state: SaveState) => void;
  /** Called with the new title when the person renames the page. */
  onRename: (pageId: string, title: string) => void;
}

const TITLE_MAX = 200;
const WORDS_PER_MINUTE = 220;

function readingTime(words: number): string {
  if (words === 0) return "empty";
  const minutes = Math.max(1, Math.round(words / WORDS_PER_MINUTE));
  return `${words} ${words === 1 ? "word" : "words"} · ${minutes} min read`;
}

const DATE_FORMAT = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "long",
  year: "numeric",
});

export const PageEditor = memo(function PageEditor({ page, onSaveState, onRename }: Props) {
  const pageId = page.id;
  const [loaded, setLoaded] = useState<Y.Doc | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [words, setWords] = useState<number | null>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const editorRef = useRef<Editor | null>(null);

  // A page without a name opens with the cursor in its title.
  useEffect(() => {
    if (page.title === "") titleRef.current?.focus();
    // Only when the page opens, not on every rename.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pageId]);

  const commitTitle = () => {
    const element = titleRef.current;
    if (!element) return;
    const title = (element.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, TITLE_MAX);
    element.textContent = title;
    if (title !== page.title) onRename(pageId, title);
  };

  const onTitleKey = (event: KeyboardEvent<HTMLHeadingElement>) => {
    if (event.key === "Enter" || event.key === "ArrowDown") {
      event.preventDefault();
      editorRef.current?.commands.focus("start");
    } else if (event.key === "Escape") {
      event.currentTarget.textContent = page.title;
      event.currentTarget.blur();
    }
  };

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
        <p className="doc-meta">
          {page.createdAt > 0 && <span>Created {DATE_FORMAT.format(new Date(page.createdAt))}</span>}
          {words !== null && <span>{readingTime(words)}</span>}
        </p>
        <h1
          ref={titleRef}
          className="doc-title"
          contentEditable="plaintext-only"
          suppressContentEditableWarning
          spellCheck={false}
          role="textbox"
          aria-label="Page title"
          data-placeholder="Untitled"
          onBlur={commitTitle}
          onKeyDown={onTitleKey}
        >
          {page.title}
        </h1>
      </header>
      {error && (
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      )}
      {loaded ? (
        <Surface doc={loaded} editorRef={editorRef} onWords={setWords} />
      ) : (
        <div className="skeleton" role="status" aria-label="Opening page">
          <span />
          <span />
          <span />
        </div>
      )}
    </article>
  );
});

interface Floating {
  left: number;
  top: number;
}

interface SlashState extends Floating {
  /** Document position of the "/" character. */
  from: number;
  query: string;
  /** Open upwards when there is no room below the line. */
  above: boolean;
}

const MARKS = [
  { name: "bold", label: "B", title: "Bold (Ctrl+B)" },
  { name: "italic", label: "I", title: "Italic (Ctrl+I)" },
  { name: "underline", label: "U", title: "Underline (Ctrl+U)" },
  { name: "strike", label: "S", title: "Strikethrough (Ctrl+Shift+S)" },
  { name: "code", label: "<>", title: "Code (Ctrl+E)" },
  { name: "highlight", label: "H", title: "Highlight (Ctrl+Shift+H)" },
] as const;

const SLASH_MENU_HEIGHT = 300;

function countWords(editor: Editor): number {
  const text = editor.state.doc.textBetween(0, editor.state.doc.content.size, " ", " ");
  return text.split(/\s+/).filter(Boolean).length;
}

function Surface({
  doc,
  editorRef,
  onWords,
}: {
  doc: Y.Doc;
  editorRef: RefObject<Editor | null>;
  onWords: (words: number) => void;
}) {
  const [slash, setSlash] = useState<SlashState | null>(null);
  const [slashIndex, setSlashIndex] = useState(0);
  const [bubble, setBubble] = useState<Floating | null>(null);
  /** Position of a "/" whose menu was closed with Escape. */
  const dismissed = useRef<number | null>(null);

  const items = slash ? filterCommands(slash.query) : [];
  const active = Math.min(slashIndex, Math.max(items.length - 1, 0));

  // Works out, from the cursor, whether the slash menu or the selection bar
  // should be showing and where.
  const refresh = useCallback((editor: Editor) => {
    const { state, view } = editor;
    const { selection } = state;
    const { $from, from, to, empty } = selection;

    let next: SlashState | null = null;
    if (empty && $from.parent.isTextblock && $from.parent.type.name !== "codeBlock") {
      const before = $from.parent.textBetween(0, $from.parentOffset, undefined, "\ufffc");
      const query = slashQuery(before);
      if (query !== null) {
        const start = from - query.length - 1;
        if (dismissed.current !== start) {
          const box = view.coordsAtPos(start);
          const above = box.bottom + SLASH_MENU_HEIGHT > window.innerHeight;
          next = { from: start, query, left: box.left, top: above ? box.top : box.bottom, above };
        }
      } else {
        dismissed.current = null;
      }
    }
    setSlash((previous) => {
      if (previous?.query !== next?.query) setSlashIndex(0);
      return next;
    });

    if (!empty && selection instanceof TextSelection && view.hasFocus()) {
      const start = view.coordsAtPos(from);
      const end = view.coordsAtPos(to);
      setBubble({ left: (start.left + end.right) / 2, top: Math.min(start.top, end.top) });
    } else {
      setBubble(null);
    }
  }, []);

  const choose = (editor: Editor, command: SlashCommand, state: SlashState) => {
    editor.chain().focus().deleteRange({ from: state.from, to: editor.state.selection.from }).run();
    command.run(editor);
    setSlash(null);
  };

  // The key handler is created once by Tiptap, so it reads the latest menu
  // state through a ref.
  const menuKeys = useRef<(event: globalThis.KeyboardEvent) => boolean>(() => false);

  const editor = useEditor({
    extensions: [
      // Collaboration brings its own undo manager. Links are never followed
      // inside the app window: a click must not navigate the webview away.
      StarterKit.configure({ undoRedo: false, link: { openOnClick: false } }),
      Collaboration.configure({ document: doc }),
      TaskList,
      TaskItem.configure({ nested: true }),
      Placeholder.configure({
        placeholder: ({ node }) =>
          node.type.name === "heading" ? "Heading" : "Write, or press / for commands",
      }),
      Highlight,
      Callout,
      BlockKeys,
      SmartText,
    ],
    // The production CSP forbids inline styles; editor CSS lives in index.css.
    injectCSS: false,
    editorProps: { handleKeyDown: (_view, event) => menuKeys.current(event) },
    onCreate: ({ editor }) => onWords(countWords(editor)),
    onUpdate: ({ editor }) => {
      onWords(countWords(editor));
      refresh(editor);
    },
    onSelectionUpdate: ({ editor }) => refresh(editor),
    onBlur: () => {
      setBubble(null);
      setSlash(null);
    },
  });

  useEffect(() => {
    menuKeys.current = (event) => {
      if (!slash || !editor) return false;
      if (event.key === "Escape") {
        dismissed.current = slash.from;
        setSlash(null);
        return true;
      }
      if (items.length === 0) return false;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const step = event.key === "ArrowDown" ? 1 : -1;
        setSlashIndex((active + step + items.length) % items.length);
        return true;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        const command = items[active];
        if (command) choose(editor, command, slash);
        return true;
      }
      return false;
    };
  });

  useEffect(() => {
    editorRef.current = editor;
    return () => {
      editorRef.current = null;
    };
  }, [editor, editorRef]);

  // Floating pieces are placed in window coordinates, so follow scrolling.
  useEffect(() => {
    if (!editor) return;
    const onScroll = () => refresh(editor);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onScroll);
    return () => {
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onScroll);
    };
  }, [editor, refresh]);

  return (
    <>
      <EditorContent editor={editor} className="editor" aria-label="Page content" />
      {editor && bubble && !slash && (
        <div
          className="bubble"
          role="toolbar"
          aria-label="Text style"
          style={{ left: bubble.left, top: bubble.top }}
          // Keep the selection: a button press must not move focus.
          onMouseDown={(event) => event.preventDefault()}
        >
          {MARKS.map((mark) => (
            <button
              key={mark.name}
              className="bubble-btn"
              data-mark={mark.name}
              title={mark.title}
              aria-pressed={editor.isActive(mark.name)}
              onClick={() => {
                editor.chain().focus().toggleMark(mark.name).run();
                refresh(editor);
              }}
            >
              {mark.label}
            </button>
          ))}
        </div>
      )}
      {editor && slash && (
        <div
          className="slash"
          role="listbox"
          aria-label="Insert"
          data-above={slash.above || undefined}
          style={{ left: slash.left, top: slash.top }}
          onMouseDown={(event) => event.preventDefault()}
        >
          {items.length === 0 && <p className="slash-empty">Nothing matches “{slash.query}”</p>}
          {items.map((command, index) => (
            <button
              key={command.id}
              role="option"
              aria-selected={index === active}
              className="slash-item"
              ref={index === active ? (element) => element?.scrollIntoView({ block: "nearest" }) : undefined}
              onMouseEnter={() => setSlashIndex(index)}
              onClick={() => choose(editor, command, slash)}
            >
              <span className="slash-label">{command.label}</span>
              <span className="slash-hint">{command.hint}</span>
              {command.shortcut && <kbd className="slash-key">{command.shortcut}</kbd>}
            </button>
          ))}
        </div>
      )}
    </>
  );
}
