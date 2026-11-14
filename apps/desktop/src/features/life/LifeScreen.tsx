import { lazy, memo, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { InboxScreen } from "../inbox/InboxScreen";
import { ipc, type Page, type TagSummary } from "../../lib/ipc";
import { dropPlan, treeRows, type DropZone } from "../../lib/pageTree";
import { PageIcon } from "./PageIcon";
// The editor (Tiptap, ProseMirror, Yjs) is the heaviest part; load it on demand.
const PageEditor = lazy(() => import("./PageEditor").then((m) => ({ default: m.PageEditor })));

const SHORT_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const DAY_MS = 24 * 60 * 60 * 1000;
const TRASH_DAYS = 30;
/** How often the sidebar count checks for notes written by other apps. */
const INBOX_POLL_MS = 4000;

function EditorSkeleton() {
  return (
    <div className="skeleton" role="status" aria-label="Opening page">
      <span />
      <span />
      <span />
    </div>
  );
}

function daysLeft(page: Page): string {
  const left = TRASH_DAYS - Math.floor((Date.now() - (page.deletedAt ?? Date.now())) / DAY_MS);
  return left <= 1 ? "last day" : `${left} days left`;
}

export const LifeScreen = memo(function LifeScreen({ workspace }: { workspace: Workspace }) {
  const { pages, projects, loaded, selected, sidebarOpen, privateIds } = workspace;
  // Entries live under their collection in the Collections section, not here.
  const treePages = useMemo(() => pages.filter((page) => !page.collectionId), [pages]);
  /** The trash, while its view is open. */
  const [trash, setTrash] = useState<Page[] | null>(null);
  /** Every tag, while the Tags view is open. */
  const [tags, setTags] = useState<TagSummary[] | null>(null);
  /** One tag's pages, while they are being browsed. */
  const [tagOpen, setTagOpen] = useState<{ tag: string; pages: Page[] } | null>(null);
  /** The page being dragged in the sidebar. */
  const [dragged, setDragged] = useState<string | null>(null);
  /** Where a drop would land, for the indicator. */
  const [drop, setDrop] = useState<{ targetId: string; zone: DropZone } | null>(null);
  /** The pinned Inbox page and how many notes wait in it. */
  const [inboxPageId, setInboxPageId] = useState<string | null>(null);
  const [inboxCount, setInboxCount] = useState(0);
  /** Pages written by an app, for the "from <app>" badge. */
  const [origins, setOrigins] = useState<Record<string, string>>({});

  const { reloadPages, openPage } = workspace;
  const pagesRef = useRef(pages);
  useEffect(() => {
    pagesRef.current = pages;
  }, [pages]);

  // The Inbox page is created on first use, so it may not be in the list the
  // shell loaded. Polling also brings in notes written by apps while open.
  useEffect(() => {
    let cancelled = false;
    const tick = async () => {
      try {
        const status = await ipc.inboxStatus();
        if (cancelled) return;
        setInboxPageId(status.pageId);
        setInboxCount(status.count);
        if (!pagesRef.current.some((page) => page.id === status.pageId)) {
          await reloadPages();
        }
      } catch {
        // Locked or transient: the next tick tries again.
      }
    };
    void tick();
    const timer = window.setInterval(tick, INBOX_POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [reloadPages]);

  // The origin badge follows the pages, and changes as notes are filed.
  useEffect(() => {
    let cancelled = false;
    ipc.inboxOrigins().then(
      (map) => {
        if (!cancelled) setOrigins(map);
      },
      () => undefined,
    );
    return () => {
      cancelled = true;
    };
  }, [pages, inboxCount]);

  const onInboxChanged = useCallback(() => {
    void reloadPages();
    ipc.inboxStatus().then(
      (status) => {
        setInboxPageId(status.pageId);
        setInboxCount(status.count);
      },
      () => undefined,
    );
    ipc.inboxOrigins().then(setOrigins, () => undefined);
  }, [reloadPages]);

  const openTrash = async () => {
    try {
      setTags(null);
      setTagOpen(null);
      setTrash(await ipc.pageTrashList());
    } catch {
      workspace.report("The trash couldn't be opened.");
    }
  };

  const openTags = async () => {
    try {
      setTrash(null);
      setTagOpen(null);
      setTags(await ipc.tagList());
    } catch {
      workspace.report("The tags couldn't be read.");
    }
  };

  const openTag = async (tag: string) => {
    try {
      setTagOpen({ tag, pages: await ipc.tagPages(tag) });
    } catch {
      workspace.report("That tag's pages couldn't be read.");
    }
  };

  /** Which third of a row the pointer is over. */
  const zoneAt = (element: HTMLElement, clientY: number): DropZone => {
    const box = element.getBoundingClientRect();
    if (clientY < box.top + box.height * 0.28) return "before";
    if (clientY > box.bottom - box.height * 0.28) return "after";
    return "inside";
  };

  const moveToTrash = async (pageId: string) => {
    await workspace.trashPage(pageId);
    if (trash) await openTrash();
  };

  const restore = async (pageId: string) => {
    try {
      await ipc.pageRestore(pageId);
      await workspace.reloadPages();
      await openTrash();
    } catch {
      workspace.report("The page couldn't be restored.");
    }
  };

  const purge = async (pageId: string) => {
    try {
      await ipc.pagePurge(pageId);
      await openTrash();
    } catch {
      workspace.report("The page couldn't be deleted.");
    }
  };

  // The selection marker is one element that slides to the selected row.
  const listRef = useRef<HTMLUListElement>(null);
  const pillRef = useRef<HTMLSpanElement>(null);
  const pillPlaced = useRef(false);
  // Collapsed pages hide their subpages, except on the way to the open page.
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const ancestors = new Set<string>();
  for (let at = treePages.find((p) => p.id === selected); at?.parentId && !ancestors.has(at.parentId); ) {
    ancestors.add(at.parentId);
    at = treePages.find((p) => p.id === at?.parentId);
  }
  const rows = treeRows(
    // Notes waiting in the Inbox stay out of the page tree; the Inbox row
    // above the list is where they are reviewed.
    inboxPageId
      ? treePages.filter((page) => page.id !== inboxPageId && page.parentId !== inboxPageId)
      : treePages,
    new Set([...collapsed].filter((id) => !ancestors.has(id))),
  );
  const toggle = (pageId: string) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(pageId)) next.add(pageId);
      return next;
    });
  const order = rows.map((row) => row.page.id).join();
  const trashOpen = trash !== null;
  useLayoutEffect(() => {
    const pill = pillRef.current;
    const row = listRef.current?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!pill) return;
    if (!row) {
      pill.style.opacity = "0";
      pillPlaced.current = false;
      return;
    }
    const list = listRef.current;
    if (!list) return;
    // Sum offsetTop up to the list: that is the resting layout position, so
    // the rows' entry animation (a transform) cannot shift the marker.
    let top = 0;
    for (
      let node: HTMLElement | null = row;
      node && node !== list;
      node = node.offsetParent as HTMLElement | null
    ) {
      top += node.offsetTop;
    }
    // First placement appears in place; later ones slide.
    if (!pillPlaced.current) pill.style.transition = "none";
    pill.style.transform = `translateY(${top}px)`;
    pill.style.height = `${row.offsetHeight}px`;
    pill.style.opacity = "1";
    if (!pillPlaced.current) {
      void pill.offsetHeight;
      pill.style.transition = "";
      pillPlaced.current = true;
    }
    // Only a change of selection, of row order, or of the list itself (leaving
    // the trash) moves the marker; a re-render for anything else leaves it be.
  }, [selected, order, trashOpen]);

  const page = treePages.find((candidate) => candidate.id === selected) ?? null;
  const inboxSelected = inboxPageId !== null && selected === inboxPageId;
  const projectName = (id: string | null) => projects.find((project) => project.id === id)?.name;

  return (
    <>
      <aside className="sidebar" aria-label="Pages" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">{trash ? "Trash" : tags ? "Tags" : "Life"}</h2>
            {loaded && (
              <span className="sidebar-count">{trash ? trash.length : tags ? tags.length : pages.length}</span>
            )}
          </header>

          {!tags && !trash && inboxPageId && (
            <button
              className="sidebar-inbox"
              aria-current={selected === inboxPageId ? "page" : undefined}
              onClick={() => openPage(inboxPageId)}
              title="Notes your apps wrote, waiting for your review"
            >
              <Icon name="inbox" />
              <span className="page-name">Inbox</span>
              {inboxCount > 0 && (
                <span className="inbox-count" aria-label={`${inboxCount} waiting`}>
                  {inboxCount}
                </span>
              )}
            </button>
          )}

          {tags ? (
            <>
              <button
                className="btn btn-quiet btn-wide"
                onClick={() => (tagOpen ? setTagOpen(null) : setTags(null))}
              >
                {tagOpen ? "All tags" : "Back to pages"}
              </button>
              {tagOpen ? (
                <>
                  <p className="pages-label">#{tagOpen.tag}</p>
                  <ul className="pages">
                    {tagOpen.pages.map((item) => (
                      <li key={item.id} className="pages-item">
                        <button className="page-row" onClick={() => workspace.openPage(item.id)}>
                          <PageIcon icon={item.icon} />
                          <span className="page-name">{item.title || "Untitled"}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                  {tagOpen.pages.length === 0 && (
                    <p className="sidebar-empty">No live page carries this tag now.</p>
                  )}
                </>
              ) : tags.length === 0 ? (
                <p className="sidebar-empty">No tags yet. Write #topic inside a page.</p>
              ) : (
                <ul className="pages">
                  {tags.map((tag) => (
                    <li key={tag.tag} className="pages-item">
                      <button className="tag-row" onClick={() => void openTag(tag.tag)}>
                        <span className="tag-name">#{tag.tag}</span>
                        <span className="tag-count">{tag.pages}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </>
          ) : trash ? (
            <>
              <button className="btn btn-quiet btn-wide" onClick={() => setTrash(null)}>
                Back to pages
              </button>
              <p className="sidebar-empty">
                {trash.length === 0
                  ? "The trash is empty."
                  : `Pages here are deleted for good after ${TRASH_DAYS} days.`}
              </p>
              <ul className="pages">
                {trash.map((item) => (
                  <li key={item.id} className="pages-item">
                    <div className="page-row page-row-static">
                      <span className="page-name">{item.title || "Untitled"}</span>
                      <span className="page-date">{daysLeft(item)}</span>
                      <span className="row-actions">
                        <button className="row-btn" title="Restore" onClick={() => void restore(item.id)}>
                          <Icon name="restore" />
                          <span className="sr-only">Restore {item.title || "Untitled"}</span>
                        </button>
                        <button
                          className="row-btn row-btn-danger"
                          title="Delete for good"
                          onClick={() => void purge(item.id)}
                        >
                          <Icon name="close" />
                          <span className="sr-only">Delete {item.title || "Untitled"} for good</span>
                        </button>
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <>
              <button className="btn btn-primary btn-wide" onClick={() => void workspace.newPage()}>
                <Icon name="plus" />
                New page
              </button>
              <ul className="pages" ref={listRef}>
                <li className="page-pill" aria-hidden="true">
                  <span ref={pillRef} />
                </li>
                {rows.map(({ page: item, depth, hasChildren }) => (
                  <li key={item.id} className="pages-item" style={{ paddingLeft: `${Math.min(depth, 6) * 0.85}rem` }}>
                    <div
                      className="page-row-wrap"
                      data-tree
                      data-drop={drop?.targetId === item.id ? drop.zone : undefined}
                      onDragOver={(event) => {
                        if (!dragged || dragged === item.id) return;
                        const zone = zoneAt(event.currentTarget, event.clientY);
                        if (!dropPlan(pages, dragged, item.id, zone)) {
                          setDrop(null);
                          return;
                        }
                        event.preventDefault();
                        event.dataTransfer.dropEffect = "move";
                        setDrop({ targetId: item.id, zone });
                      }}
                      onDragLeave={(event) => {
                        const next = event.relatedTarget;
                        if (next instanceof Node && event.currentTarget.contains(next)) return;
                        setDrop((current) => (current?.targetId === item.id ? null : current));
                      }}
                      onDrop={(event) => {
                        event.preventDefault();
                        const zone = zoneAt(event.currentTarget, event.clientY);
                        const plan = dragged ? dropPlan(pages, dragged, item.id, zone) : null;
                        if (plan && dragged) workspace.movePageOrdered(dragged, plan.parentId, plan.beforeId);
                        setDragged(null);
                        setDrop(null);
                      }}
                    >
                      {hasChildren ? (
                        <button
                          className="twisty"
                          aria-expanded={!collapsed.has(item.id) || ancestors.has(item.id)}
                          title={collapsed.has(item.id) ? "Show subpages" : "Hide subpages"}
                          onClick={() => toggle(item.id)}
                        >
                          <Icon name="chevron" />
                          <span className="sr-only">Subpages of {item.title || "Untitled"}</span>
                        </button>
                      ) : (
                        <span className="twisty" aria-hidden="true" />
                      )}
                      <button
                        onClick={() => workspace.openPage(item.id)}
                        aria-current={item.id === selected ? "page" : undefined}
                        data-pinned={item.pinned || undefined}
                        data-private={privateIds.has(item.id) || undefined}
                        className="page-row"
                        draggable
                        title="Drag to reorder or nest this page"
                        onDragStart={(event) => {
                          setDragged(item.id);
                          event.dataTransfer.setData("text/plain", item.id);
                          event.dataTransfer.effectAllowed = "move";
                        }}
                        onDragEnd={() => {
                          setDragged(null);
                          setDrop(null);
                        }}
                      >
                        <PageIcon icon={item.icon} />
                        <span className="page-name">{item.title || "Untitled"}</span>
                        {privateIds.has(item.id) && (
                          <span className="page-private" title={item.private ? "Private: no app can read it" : "Private through a parent page"}>
                            <Icon name="lock" />
                            <span className="sr-only">Private</span>
                          </span>
                        )}
                        {item.projectId ? (
                          <span className="page-tag">{projectName(item.projectId) ?? "project"}</span>
                        ) : (
                          item.updatedAt > 0 && (
                            <span className="page-date">{SHORT_DATE.format(new Date(item.updatedAt))}</span>
                          )
                        )}
                      </button>
                      <span className="row-actions">
                        {/* The two rarer actions ride with the selection, so a
                            narrow row shows only pin and trash on hover. */}
                        {item.id === selected && (
                          <>
                            <button
                              className="row-btn"
                              title="New page inside this one"
                              onClick={() => void workspace.newPage(null, item.id)}
                            >
                              <Icon name="plus" />
                              <span className="sr-only">New page inside {item.title || "Untitled"}</span>
                            </button>
                            <button
                              className="row-btn"
                              title="Move inside another page"
                              onClick={() => workspace.chooseParent(item.id)}
                            >
                              <Icon name="move" />
                              <span className="sr-only">Move {item.title || "Untitled"}</span>
                            </button>
                            <button
                              className="row-btn"
                              title="Export page and subpages as Markdown"
                              onClick={() => workspace.exportPage(item.id)}
                            >
                              <Icon name="folder" />
                              <span className="sr-only">
                                Export {item.title || "Untitled"} and its subpages as Markdown
                              </span>
                            </button>
                          </>
                        )}
                        <button
                          className="row-btn"
                          aria-pressed={item.private}
                          title={item.private ? "Remove the Private mark" : "Mark Private, hidden from every app"}
                          onClick={() => workspace.setPrivate(item.id, !item.private)}
                        >
                          <Icon name="lock" />
                          <span className="sr-only">
                            {item.private ? "Remove the Private mark from" : "Mark Private"} {item.title || "Untitled"}
                          </span>
                        </button>
                        <button
                          className="row-btn"
                          aria-pressed={item.pinned}
                          title={item.pinned ? "Unpin" : "Pin to the top"}
                          onClick={() => workspace.pinPage(item.id, !item.pinned)}
                        >
                          <Icon name="pin" />
                          <span className="sr-only">
                            {item.pinned ? "Unpin" : "Pin"} {item.title || "Untitled"}
                          </span>
                        </button>
                        <button
                          className="row-btn row-btn-danger"
                          title="Move to trash"
                          onClick={() => void moveToTrash(item.id)}
                        >
                          <Icon name="trash" />
                          <span className="sr-only">Move {item.title || "Untitled"} to trash</span>
                        </button>
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
              {loaded && treePages.length === 0 && (
                <p className="sidebar-empty">No pages yet. Start one and give it a name.</p>
              )}
              <div className="sidebar-foot">
                <button className="foot-btn" onClick={() => void openTags()}>
                  <Icon name="search" />
                  Tags
                </button>
                <button className="foot-btn" onClick={() => void openTrash()}>
                  <Icon name="trash" />
                  Trash
                </button>
              </div>
            </>
          )}
        </div>
      </aside>

      <main className="stage">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={workspace.toggleSidebar}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide pages (Ctrl+\\)" : "Show pages (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide pages" : "Show pages"}</span>
          </button>
          <p className="crumbs">
            <span>life</span>
            {page && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                {[...ancestors].reverse().map((id) => (
                  <span key={id} className="crumbs-up">
                    {pages.find((p) => p.id === id)?.title || "Untitled"} /
                  </span>
                ))}
                <span className="crumbs-here">{page.title || "Untitled"}</span>
              </>
            )}
          </p>
        </header>

        <div className="stage-scroll">
          {inboxPageId && inboxSelected ? (
            <InboxScreen
              inboxPageId={inboxPageId}
              pages={pages}
              openPage={workspace.openPage}
              report={workspace.report}
              onChanged={onInboxChanged}
            />
          ) : page ? (
            <Suspense fallback={<EditorSkeleton />}>
              <PageEditor key={page.id} page={page} onRename={workspace.renamePage}
                onReport={workspace.report}
                pageCount={treePages.length}
                originApp={origins[page.id] ?? null}
                onSetPrivate={(isPrivate) => workspace.setPrivate(page.id, isPrivate)}
                onChooseIcon={() => workspace.chooseIcon(page.id)}
                privateInherited={privateIds.has(page.id) && !page.private}
              />
            </Suspense>
          ) : (
            <div className="blank">
              <HorusMark />
              <h1 className="blank-title">
                {treePages.length === 0 ? "Start your first page" : "Pick up where you left off"}
              </h1>
              <p className="blank-text">
                {treePages.length === 0
                  ? "Notes, plans, anything you want to keep. It is encrypted before it touches the disk."
                  : "Choose a page from the list, or start a new one."}
              </p>
              <button className="btn btn-primary" onClick={() => void workspace.newPage()}>
                <Icon name="plus" />
                New page
              </button>
              <p className="blank-keys">
                <span className="keys">
                  <kbd>Ctrl</kbd>
                  <kbd>K</kbd>
                </span>
                find anything
                <span className="keys">
                  <kbd>Ctrl</kbd>
                  <kbd>/</kbd>
                </span>
                all shortcuts
              </p>
            </div>
          )}
        </div>
      </main>
    </>
  );
});
