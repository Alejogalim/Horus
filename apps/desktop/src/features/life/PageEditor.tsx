import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from "react";
import * as Y from "yjs";
import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import Collaboration from "@tiptap/extension-collaboration";
import { TaskItem, TaskList } from "@tiptap/extension-list";
import { TableKit } from "@tiptap/extension-table";
import { Placeholder } from "@tiptap/extensions";
import { Icon } from "../../components/Icon";
import { ipc, type Page } from "../../lib/ipc";
import { registerSaver } from "../../lib/saveRegistry";
import type { SaveState } from "../../lib/saveIndicator";
import { createUpdateBatcher } from "../../lib/updateBatcher";
import { toMarkdown, type DocNode } from "../../lib/markdown";
import {
  allDocumentTitles,
  allEventTitles,
  allPageTitles,
  documentTitle,
  eventTitle,
  EXPORT_PAGE,
  pageTitle,
  requestOpenPage,
} from "../../lib/pageTitles";
import {
  BlockKeys,
  Callout,
  Highlight,
  Image,
  MathBlock,
  MathInline,
  normalizeUrl,
  PageLink,
  pageLinkQuery,
  readImage,
  SmartText,
} from "./extensions";
import { PageIcon } from "./PageIcon";
import { filterCommands, slashQuery, type SlashCommand } from "./slashCommands";
import { SaveIndicator } from "./SaveIndicator";

const SAVE_DELAY_MS = 400;
/** Transaction origin for state that came from Rust, so it is not echoed back. */
const FROM_BACKEND = Symbol("backend");

interface Props {
  page: Page;
  /** Called with the new title when the person renames the page. */
  onRename: (pageId: string, title: string) => void;
  /** Shows a short message to the person. Must be stable too. */
  onReport: (message: string) => void;
  /** Changes when pages are added or removed, so "Linked from" is re-read. */
  pageCount: number;
  /** The app that wrote this page, shown as "from <app>" while it stays true. */
  originApp?: string | null;
  /** Mark this page Private, or clear it, from the page's own menu. */
  onSetPrivate?: (isPrivate: boolean) => void;
  /** Opens the icon picker beside the title. */
  onChooseIcon?: () => void;
  /** True when a parent page carries the mark, so this page is hidden too. */
  privateInherited?: boolean;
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

export const PageEditor = memo(function PageEditor({
  page,
  onRename,
  onReport,
  pageCount,
  originApp,
  onSetPrivate,
  onChooseIcon,
  privateInherited,
}: Props) {
  const pageId = page.id;
  const [loaded, setLoaded] = useState<Y.Doc | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Kept here, beside the word count, so typing never re-renders the page list.
  const [save, setSave] = useState<{ state: SaveState; at: number }>({ state: "idle", at: 0 });
  // Each update gets its own, strictly later time, so two updates in one clock
  // tick (the clock can be coarse) are never mistaken for the same one.
  const setSaveState = (state: SaveState) =>
    setSave((previous) => ({ state, at: Math.max(performance.now(), previous.at + 0.001) }));
  const [words, setWords] = useState<number | null>(null);
  const [backlinks, setBacklinks] = useState<Page[]>([]);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const editorRef = useRef<Editor | null>(null);

  // A page without a name opens with the cursor in its title.
  useEffect(() => {
    if (page.title === "") titleRef.current?.focus();
    // Only when the page opens, not on every rename.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pageId]);

  useEffect(() => {
    let cancelled = false;
    ipc.pageBacklinks(pageId).then(
      (pages) => {
        if (!cancelled) setBacklinks(pages);
      },
      () => undefined,
    );
    return () => {
      cancelled = true;
    };
  }, [pageId, pageCount]);

  // "Export as Markdown" from the command palette or its shortcut.
  const titleNow = page.title;
  useEffect(() => {
    const onExport = () => {
      const editor = editorRef.current;
      if (!editor) return;
      const markdown = toMarkdown(titleNow, editor.getJSON() as DocNode, pageTitle, documentTitle, eventTitle);
      ipc.exportMarkdown(titleNow || "Untitled", markdown).then(
        (saved) => {
          if (saved) onReport("Exported. The file is a plain, unencrypted copy of this page.");
        },
        () => onReport("The page couldn't be exported there."),
      );
    };
    window.addEventListener(EXPORT_PAGE, onExport);
    return () => window.removeEventListener(EXPORT_PAGE, onExport);
  }, [titleNow, onReport]);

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
        if (!cancelled) setSaveState("saving");
        await ipc.pageAppendUpdate(pageId, update);
        if (!cancelled) {
          setError(null);
          setSaveState("saved");
        }
      },
      onError: () => {
        if (cancelled) return;
        setError("Your last change isn't saved yet. Keep this page open; Horus will try again.");
        setSaveState("error");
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
      setSaveState("pending");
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
  }, [pageId]);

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
          {originApp && <span className="origin-badge">from {originApp}</span>}
          {page.createdAt > 0 && <span>Created {DATE_FORMAT.format(new Date(page.createdAt))}</span>}
          {words !== null && <span>{readingTime(words)}</span>}
          <SaveIndicator state={save.state} at={save.at} />
          {onSetPrivate && (
            <button
              className="doc-private"
              aria-pressed={page.private}
              data-inherited={privateInherited || undefined}
              title={
                privateInherited
                  ? "Private through a parent page. No app can read it."
                  : page.private
                    ? "Remove the Private mark"
                    : "Mark Private: no app can read this page or its subpages"
              }
              onClick={() => onSetPrivate(!page.private)}
            >
              <Icon name="lock" />
              {privateInherited ? "Private through a parent" : page.private ? "Private" : "Make Private"}
            </button>
          )}
        </p>
        <div className="doc-title-row">
          <button
            className="doc-icon"
            data-empty={!page.icon || undefined}
            onClick={onChooseIcon}
            title={page.icon ? "Change the page icon" : "Add a page icon"}
          >
            {page.icon ? <PageIcon icon={page.icon} /> : <Icon name="plus" />}
            <span className="sr-only">{page.icon ? "Change the page icon" : "Add a page icon"}</span>
          </button>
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
        </div>
      </header>
      {error && (
        <p role="alert" className="notice">
          <Icon name="alert" />
          {error}
        </p>
      )}
      {loaded ? (
        <Surface doc={loaded} pageId={pageId} editorRef={editorRef} onWords={setWords} onReport={onReport} />
      ) : (
        <div className="skeleton" role="status" aria-label="Opening page">
          <span />
          <span />
          <span />
        </div>
      )}
      {backlinks.length > 0 && (
        <footer className="backlinks">
          <p className="backlinks-label">Linked from</p>
          <ul>
            {backlinks.map((source) => (
              <li key={source.id}>
                <button className="page-link" onClick={() => requestOpenPage(source.id)}>
                  {source.title || "Untitled"}
                </button>
              </li>
            ))}
          </ul>
        </footer>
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
/** A floating menu never comes closer than this to a window edge. */
const EDGE = 8;

/** Nudges a floating menu back inside the window; they sit at the cursor. */
function fit(element: HTMLElement) {
  const box = element.getBoundingClientRect();
  let dx = 0;
  let dy = 0;
  if (box.left < EDGE) dx = EDGE - box.left;
  else if (box.right > window.innerWidth - EDGE) dx = window.innerWidth - EDGE - box.right;
  if (box.top < EDGE) dy = EDGE - box.top;
  else if (box.bottom > window.innerHeight - EDGE) dy = window.innerHeight - EDGE - box.bottom;
  if (dx === 0 && dy === 0) return;
  element.style.left = `${(Number.parseFloat(element.style.left) || 0) + dx}px`;
  element.style.top = `${(Number.parseFloat(element.style.top) || 0) + dy}px`;
}

function countWords(editor: Editor): number {
  const text = editor.state.doc.textBetween(0, editor.state.doc.content.size, " ", " ");
  return text.split(/\s+/).filter(Boolean).length;
}

const MAX_LINK_CHOICES = 8;
const MAX_IMAGES_PER_PASTE_BYTES = 3_000_000;

function Surface({
  doc,
  pageId,
  editorRef,
  onWords,
  onReport,
}: {
  doc: Y.Doc;
  pageId: string;
  editorRef: RefObject<Editor | null>;
  onWords: (words: number) => void;
  onReport: (message: string) => void;
}) {
  /** The "[[" menu: same shape as the slash menu, `from` is the first bracket. */
  const [linkMenu, setLinkMenu] = useState<SlashState | null>(null);
  const [inTable, setInTable] = useState(false);
  /** The address being typed in the selection bar, while adding a web link. */
  const [linkDraft, setLinkDraft] = useState<string | null>(null);
  const linkEditing = useRef(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const [slash, setSlash] = useState<SlashState | null>(null);
  const [slashIndex, setSlashIndex] = useState(0);
  const [bubble, setBubble] = useState<Floating | null>(null);
  /** Position of a "/" whose menu was closed with Escape. */
  const dismissed = useRef<number | null>(null);
  /** The floating pieces, held on to so they can be kept inside the window. */
  const bubbleRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const items = slash ? filterCommands(slash.query, inTable) : [];
  /** Pages, then documents, then upcoming events; all use the same node. */
  const pageChoices = linkMenu
    ? [
        ...allPageTitles()
          .filter((candidate) => candidate.id !== pageId)
          .map((candidate) => ({ ...candidate, document: false, event: false })),
        ...allDocumentTitles().map((candidate) => ({ ...candidate, document: true, event: false })),
        ...allEventTitles().map((candidate) => ({ ...candidate, document: false, event: true })),
      ]
        .filter((candidate) => candidate.title.toLowerCase().includes(linkMenu.query.toLowerCase()))
        .slice(0, MAX_LINK_CHOICES)
    : [];
  const menuLength = slash ? items.length : pageChoices.length;
  const active = Math.min(slashIndex, Math.max(menuLength - 1, 0));

  // Works out, from the cursor, whether the slash menu or the selection bar
  // should be showing and where.
  const refresh = useCallback((editor: Editor) => {
    const { state, view } = editor;
    const { selection } = state;
    const { $from, from, to, empty } = selection;

    let next: SlashState | null = null;
    let nextLink: SlashState | null = null;
    setInTable(editor.isActive("table"));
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
        const linkQuery = pageLinkQuery(before);
        if (linkQuery !== null) {
          const start = from - linkQuery.length - 2;
          if (dismissed.current !== start) {
            const box = view.coordsAtPos(start);
            const above = box.bottom + SLASH_MENU_HEIGHT > window.innerHeight;
            nextLink = { from: start, query: linkQuery, left: box.left, top: above ? box.top : box.bottom, above };
          }
        } else {
          dismissed.current = null;
        }
      }
    }
    setSlash((previous) => {
      if (previous?.query !== next?.query) setSlashIndex(0);
      return next;
    });
    setLinkMenu((previous) => {
      if (previous?.query !== nextLink?.query) setSlashIndex(0);
      return nextLink;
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

  const choosePage = (
    editor: Editor,
    target: { id: string; title: string; document: boolean; event: boolean },
    state: SlashState,
  ) => {
    editor
      .chain()
      .focus()
      .deleteRange({ from: state.from, to: editor.state.selection.from })
      .insertContent([
        {
          type: "pageLink",
          attrs: target.event
            ? { pageId: "", documentId: "", eventId: target.id, label: target.title }
            : target.document
              ? { pageId: "", documentId: target.id, label: target.title }
              : { pageId: target.id, documentId: "", label: target.title },
        },
        { type: "text", text: " " },
      ])
      .run();
    setLinkMenu(null);
  };

  const addImages = (editor: Editor, files: File[]) => {
    // Pictures are stored as text, about a third larger than the file. Keep one
    // paste well under the 8 MB that a single saved change may be.
    const total = files.reduce((sum, file) => sum + file.size, 0);
    if (total > MAX_IMAGES_PER_PASTE_BYTES) {
      onReport("Those pictures are too large together. Add them a few at a time.");
      return;
    }
    for (const file of files) {
      readImage(file).then(
        (src) => editor.chain().focus().insertImage(src, file.name).run(),
        (error: Error) => onReport(error.message),
      );
    }
  };

  // The key handler is created once by Tiptap, so it reads the latest menu
  // state through a ref.
  const menuKeys = useRef<(event: globalThis.KeyboardEvent) => boolean>(() => false);

  const editor = useEditor({
    extensions: [
      // Collaboration brings its own undo manager. Links are never followed
      // inside the app window: a click must not navigate the webview away.
      StarterKit.configure({ undoRedo: false, link: { openOnClick: false, defaultProtocol: "https" } }),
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
      PageLink,
      Image,
      MathInline,
      MathBlock,
      TableKit.configure({ table: { resizable: false } }),
    ],
    // The production CSP forbids inline styles; editor CSS lives in index.css.
    injectCSS: false,
    editorProps: {
      handleKeyDown: (_view, event) => menuKeys.current(event),
      // A click on a web link opens it in the system browser, never in this window.
      handleClick: (_view, _pos, event) => {
        const anchor = (event.target as HTMLElement | null)?.closest("a[href]");
        const href = anchor?.getAttribute("href");
        if (!href) return false;
        event.preventDefault();
        ipc.openExternal(href).catch(() => onReport("That link couldn't be opened. Only web and mail links work."));
        return true;
      },
      handlePaste: (_view, event) => {
        const files = [...(event.clipboardData?.files ?? [])].filter((file) => file.type.startsWith("image/"));
        if (files.length === 0 || !editorRef.current) return false;
        addImages(editorRef.current, files);
        return true;
      },
    },
    onCreate: ({ editor }) => onWords(countWords(editor)),
    onUpdate: ({ editor }) => {
      onWords(countWords(editor));
      refresh(editor);
    },
    onSelectionUpdate: ({ editor }) => refresh(editor),
    onBlur: () => {
      // Typing a link address moves focus to the selection bar on purpose.
      if (linkEditing.current) return;
      setBubble(null);
      setSlash(null);
      setLinkMenu(null);
    },
  });

  useEffect(() => {
    menuKeys.current = (event) => {
      const menu = slash ?? linkMenu;
      if (!menu || !editor) return false;
      if (event.key === "Escape") {
        dismissed.current = menu.from;
        setSlash(null);
        setLinkMenu(null);
        return true;
      }
      if (menuLength === 0) return false;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const step = event.key === "ArrowDown" ? 1 : -1;
        setSlashIndex((active + step + menuLength) % menuLength);
        return true;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        if (slash) {
          const command = items[active];
          if (command) choose(editor, command, slash);
        } else if (linkMenu) {
          const target = pageChoices[active];
          if (target) choosePage(editor, target, linkMenu);
        }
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

  // A picture dropped on the window is read by Rust and handed over as a data
  // URL; insert it where the drop landed in the page. The handler falls back to
  // the shell's message when no editor is open, so it is restored on unmount.
  useEffect(() => {
    if (!editor) return;
    const previous = window.__horusDropImage;
    window.__horusDropImage = ({ src, name, x, y }) => {
      const at = editor.view.posAtCoords({ left: x, top: y });
      const chain = editor.chain().focus();
      if (at) chain.setTextSelection(at.pos);
      chain.insertImage(src, name).run();
    };
    return () => {
      if (previous) window.__horusDropImage = previous;
      else delete window.__horusDropImage;
    };
  }, [editor]);

  // The "Image" command asks for the file chooser through a DOM event.
  useEffect(() => {
    if (!editor) return;
    const dom = editor.view.dom;
    const pick = () => fileInput.current?.click();
    dom.addEventListener("horus:pick-image", pick);
    return () => dom.removeEventListener("horus:pick-image", pick);
  }, [editor]);

  const closeLinkDraft = () => {
    linkEditing.current = false;
    setLinkDraft(null);
  };

  const applyLink = (editor: Editor) => {
    const href = normalizeUrl(linkDraft ?? "");
    closeLinkDraft();
    if (!href) {
      onReport("That doesn't look like a web address.");
      editor.commands.focus();
      return;
    }
    editor.chain().focus().setLink({ href }).run();
  };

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

  // A menu opens at the cursor, which can be near an edge: pull it back in.
  useLayoutEffect(() => {
    if (bubbleRef.current) fit(bubbleRef.current);
    if (menuRef.current) fit(menuRef.current);
  });

  return (
    <>
      <EditorContent editor={editor} className="editor" aria-label="Page content" />
      <input
        ref={fileInput}
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp"
        hidden
        onChange={(event) => {
          if (editor) addImages(editor, [...(event.target.files ?? [])]);
          event.target.value = "";
        }}
      />
      {editor && linkMenu && (
        <div
          ref={menuRef}
          className="slash"
          role="listbox"
          aria-label="Link to a page, document or event"
          data-above={linkMenu.above || undefined}
          style={{ left: linkMenu.left, top: linkMenu.top }}
          onMouseDown={(event) => event.preventDefault()}
        >
          {pageChoices.length === 0 && (
            <p className="slash-empty">
              {linkMenu.query
                ? `No page, document or event called “${linkMenu.query}”`
                : "No other pages, documents or events to link to yet"}
            </p>
          )}
          {pageChoices.map((target, index) => (
            <button
              key={target.id}
              role="option"
              aria-selected={index === active}
              className="slash-item"
              onMouseEnter={() => setSlashIndex(index)}
              onClick={() => choosePage(editor, target, linkMenu)}
            >
              <span className="slash-label">
                {target.event
                  ? `\u{1F5D3} ${target.title}`
                  : target.document
                    ? `\u{1F4C4} ${target.title}`
                    : target.title}
              </span>
            </button>
          ))}
        </div>
      )}
      {editor && bubble && !slash && !linkMenu && linkDraft !== null && (
        <div ref={bubbleRef} className="bubble" style={{ left: bubble.left, top: bubble.top }}>
          <input
            className="bubble-input"
            autoFocus
            value={linkDraft}
            placeholder="Paste or type a web address"
            aria-label="Web address"
            spellCheck={false}
            onChange={(event) => setLinkDraft(event.target.value)}
            onBlur={closeLinkDraft}
            onKeyDown={(event) => {
              if (event.key === "Enter") applyLink(editor);
              if (event.key === "Escape") {
                closeLinkDraft();
                editor.commands.focus();
              }
            }}
          />
        </div>
      )}
      {editor && bubble && !slash && !linkMenu && linkDraft === null && (
        <div
          ref={bubbleRef}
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
          <button
            className="bubble-btn"
            title={editor.isActive("link") ? "Remove link" : "Add a web link"}
            aria-pressed={editor.isActive("link")}
            onClick={() => {
              if (editor.isActive("link")) {
                editor.chain().focus().unsetLink().run();
                refresh(editor);
              } else {
                linkEditing.current = true;
                setLinkDraft("");
              }
            }}
          >
            link
          </button>
        </div>
      )}
      {editor && slash && (
        <div
          ref={menuRef}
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
