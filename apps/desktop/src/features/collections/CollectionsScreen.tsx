import { memo, useCallback, useEffect, useRef, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  type Collection,
  type CollectionEntry,
  type CollectionField,
  type CollectionView,
  type CsvImportSummary,
  type CsvPreview,
  type Filter,
  type SortKey,
} from "../../lib/ipc";
import { CollectionTable } from "./CollectionTable";
import { Confirm } from "./Confirm";
import { CsvImportDialog } from "./CsvImportDialog";
import { EntryPane } from "./EntryPane";
import { FieldEditor } from "./FieldEditor";
import { ViewBar } from "./ViewBar";

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError && error.code === "invalid_input" ? error.message : fallback;
}

function withoutKey(values: Record<string, unknown>, key: string): Record<string, unknown> {
  const next = { ...values };
  delete next[key];
  return next;
}

/**
 * The Collections section: the lists in the sidebar, one collection's table or
 * board in the middle, and an entry as a page when one is opened. Entries are
 * ordinary Life pages, so opening one hands the text to the same editor.
 */
export const CollectionsScreen = memo(function CollectionsScreen({
  workspace,
}: {
  workspace: Workspace;
}) {
  const { pages, selected, sidebarOpen } = workspace;
  const report = workspace.report;

  const [collections, setCollections] = useState<Collection[] | null>(null);
  const [collectionId, setCollectionId] = useState<string | null>(null);
  const [fields, setFields] = useState<CollectionField[]>([]);
  const [views, setViews] = useState<CollectionView[]>([]);
  const [entries, setEntries] = useState<CollectionEntry[]>([]);
  const [linkEntries, setLinkEntries] = useState<CollectionEntry[]>([]);
  const [activeViewId, setActiveViewId] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter | null>(null);
  const [sort, setSort] = useState<SortKey[]>([]);
  const [kind, setKind] = useState<"table" | "board">("table");
  const [groupField, setGroupField] = useState<string | null>(null);
  const [entryId, setEntryId] = useState<string | null>(null);
  const [entry, setEntry] = useState<CollectionEntry | null>(null);
  const [editingFields, setEditingFields] = useState(false);
  const [csv, setCsv] = useState<{ preview: CsvPreview; collectionId: string | null } | null>(null);
  const [showNew, setShowNew] = useState(false);
  const [confirmDeleteCollection, setConfirmDeleteCollection] = useState(false);
  const [newName, setNewName] = useState("");
  const [nameDraft, setNameDraft] = useState("");
  const [reloadKey, setReloadKey] = useState(0);
  const opened = useRef<string | null>(null);

  const refresh = useCallback(() => setReloadKey((key) => key + 1), []);

  const loadCollections = useCallback(async () => {
    try {
      const list = await ipc.collectionList();
      setCollections(list);
      setCollectionId((current) => current ?? list[0]?.id ?? null);
      return list;
    } catch {
      report("Collections couldn't be loaded. Lock and unlock the vault.");
      return [];
    }
  }, [report]);

  useEffect(() => {
    void loadCollections();
  }, [loadCollections, pages.length]);

  const collection = collections?.find((candidate) => candidate.id === collectionId) ?? null;
  useEffect(() => {
    setNameDraft(collection?.name ?? "");
  }, [collection?.id, collection?.name]);

  // Fields and saved views belong to the collection, not to a view.
  useEffect(() => {
    if (!collectionId) {
      setFields([]);
      setViews([]);
      return;
    }
    let cancelled = false;
    Promise.all([ipc.collectionFieldList(collectionId), ipc.collectionViewList(collectionId)]).then(
      ([loadedFields, loadedViews]) => {
        if (cancelled) return;
        setFields(loadedFields);
        setViews(loadedViews);
      },
      () => {
        if (!cancelled) report("That collection's fields couldn't be loaded.");
      },
    );
    return () => {
      cancelled = true;
    };
  }, [collectionId, reloadKey, report]);

  // The entries after the view or filter on screen.
  useEffect(() => {
    if (!collectionId) {
      setEntries([]);
      return;
    }
    let cancelled = false;
    ipc.collectionEntryList(collectionId, activeViewId, filter, sort).then(
      (loaded) => {
        if (!cancelled) setEntries(loaded);
      },
      () => {
        if (!cancelled) report("That collection's entries couldn't be loaded.");
      },
    );
    return () => {
      cancelled = true;
    };
  }, [collectionId, activeViewId, filter, sort, reloadKey, report]);

  // Every entry in the vault, so a link field can point at any of them.
  useEffect(() => {
    if (!collections) return;
    let cancelled = false;
    Promise.all(
      collections.map((candidate) => ipc.collectionEntryList(candidate.id, null, null, [])),
    ).then(
      (lists) => {
        if (!cancelled) setLinkEntries(lists.flat());
      },
      () => undefined,
    );
    return () => {
      cancelled = true;
    };
  }, [collections, reloadKey]);

  // An entry opened from search or the command palette arrives as the global
  // selection; load it if it belongs to a collection.
  useEffect(() => {
    if (!selected || selected === opened.current) return;
    const page = pages.find((candidate) => candidate.id === selected);
    if (!page?.collectionId) return;
    opened.current = selected;
    setCollectionId(page.collectionId);
    ipc.collectionEntryGet(selected).then(
      (loaded) => {
        setEntryId(selected);
        setEntry(loaded);
        setCollectionId(loaded.collectionId);
      },
      () => report("That entry couldn't be opened."),
    );
  }, [pages, report, selected]);

  const selectCollection = (id: string) => {
    setCollectionId(id);
    setEntryId(null);
    setEntry(null);
    opened.current = null;
    setActiveViewId(null);
    setFilter(null);
    setSort([]);
    setKind("table");
    setGroupField(null);
  };

  const openEntry = (loaded: CollectionEntry) => {
    opened.current = loaded.id;
    setEntryId(loaded.id);
    setEntry(loaded);
    setCollectionId(loaded.collectionId);
    workspace.openEntryPage(loaded.id);
  };

  const openEntryById = async (id: string) => {
    try {
      openEntry(await ipc.collectionEntryGet(id));
    } catch {
      report("That entry couldn't be opened.");
    }
  };

  const newEntry = async () => {
    if (!collectionId) return;
    try {
      const created = await ipc.collectionEntryCreate(collectionId, "");
      await workspace.reloadPages();
      refresh();
      openEntry(created);
    } catch (error) {
      report(messageOf(error, "That entry couldn't be created."));
    }
  };

  const deleteEntry = async (id: string) => {
    try {
      await ipc.collectionEntryDelete(id);
      setEntryId(null);
      setEntry(null);
      opened.current = null;
      await workspace.reloadPages();
      refresh();
      report("The entry is in the trash for 30 days.");
    } catch {
      report("That entry couldn't be deleted.");
    }
  };

  const saveValue = async (id: string, fieldId: string, value: unknown) => {
    try {
      await ipc.collectionEntrySetValue(id, fieldId, value);
      const apply = (candidate: CollectionEntry): CollectionEntry => ({
        ...candidate,
        values:
          value === null
            ? withoutKey(candidate.values, fieldId)
            : { ...candidate.values, [fieldId]: value },
      });
      setEntries((current) => current.map((candidate) => (candidate.id === id ? apply(candidate) : candidate)));
      setEntry((current) => (current?.id === id ? apply(current) : current));
    } catch (error) {
      report(messageOf(error, "That value couldn't be saved."));
      refresh();
    }
  };

  const createCollection = async () => {
    if (!newName.trim()) return;
    try {
      const created = await ipc.collectionCreate(newName.trim(), "collections", null, false);
      setNewName("");
      setShowNew(false);
      const list = await loadCollections();
      setCollections(list);
      selectCollection(created.id);
      refresh();
    } catch (error) {
      report(messageOf(error, "That collection couldn't be created."));
    }
  };

  const deleteCollection = async () => {
    if (!collection) return;
    setConfirmDeleteCollection(false);
    try {
      await ipc.collectionDelete(collection.id, true);
      await loadCollections();
      setCollectionId(null);
      refresh();
    } catch {
      report("That collection couldn't be deleted.");
    }
  };

  const togglePrivate = async () => {
    if (!collection) return;
    try {
      await ipc.collectionUpdate(
        collection.id,
        collection.name,
        collection.icon,
        collection.description,
        !collection.private,
      );
      await loadCollections();
    } catch {
      report("The Private mark couldn't be changed.");
    }
  };

  const commitName = async () => {
    if (!collection || nameDraft.trim() === collection.name) return;
    if (!nameDraft.trim()) {
      setNameDraft(collection.name);
      return;
    }
    try {
      await ipc.collectionUpdate(
        collection.id,
        nameDraft.trim(),
        collection.icon,
        collection.description,
        collection.private,
      );
      await loadCollections();
    } catch (error) {
      report(messageOf(error, "The collection's name couldn't be saved."));
    }
  };

  const applyView = (id: string | null) => {
    if (!id) {
      setActiveViewId(null);
      setFilter(null);
      setSort([]);
      setKind("table");
      setGroupField(null);
      return;
    }
    const view = views.find((candidate) => candidate.id === id);
    if (!view) return;
    setActiveViewId(view.id);
    setFilter(view.options.filter ?? null);
    setSort(view.options.sort ?? []);
    setKind(view.options.kind ?? "table");
    setGroupField(view.options.group_field_id ?? null);
  };

  const saveView = async (name: string) => {
    if (!collectionId) return;
    const options = {
      filter: filter ?? null,
      sort,
      kind,
      group_field_id: groupField,
    };
    try {
      const view = activeViewId
        ? await ipc.collectionViewUpdate(activeViewId, name, options)
        : await ipc.collectionViewCreate(collectionId, name, options);
      setViews((current) => {
        const rest = current.filter((candidate) => candidate.id !== view.id);
        return [...rest, view].sort((left, right) => left.position - right.position);
      });
      setActiveViewId(view.id);
      report(`Saved the view “${view.name}”.`);
    } catch (error) {
      report(messageOf(error, "That view couldn't be saved."));
    }
  };

  const deleteView = async (id: string) => {
    try {
      await ipc.collectionViewDelete(id);
      setViews((current) => current.filter((candidate) => candidate.id !== id));
      setActiveViewId(null);
    } catch {
      report("That view couldn't be deleted.");
    }
  };

  const pickCsv = async (target: string | null) => {
    try {
      const preview = await ipc.collectionCsvPick();
      if (preview) setCsv({ preview, collectionId: target });
    } catch (error) {
      report(messageOf(error, "That file couldn't be read."));
    }
  };

  const imported = async (summary: CsvImportSummary) => {
    setCsv(null);
    await loadCollections();
    selectCollection(summary.collectionId);
    refresh();
    report(
      `Imported ${summary.entriesCreated} ${summary.entriesCreated === 1 ? "entry" : "entries"} into ${summary.collectionName}` +
        (summary.fieldsCreated > 0 ? `, with ${summary.fieldsCreated} new fields.` : "."),
    );
  };

  const page = entryId ? pages.find((candidate) => candidate.id === entryId) ?? null : null;

  return (
    <>
      <aside className="sidebar" aria-label="Collections" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Collections</h2>
            {collections && <span className="sidebar-count">{collections.length}</span>}
          </header>
          {showNew ? (
            <form
              className="collection-new-form"
              onSubmit={(event) => {
                event.preventDefault();
                void createCollection();
              }}
            >
              <input
                className="field-input"
                value={newName}
                placeholder="Books, Recipes, Anything"
                aria-label="New collection name"
                autoFocus
                onChange={(event) => setNewName(event.target.value)}
              />
              <div className="choice-actions">
                <button className="btn btn-primary" type="submit" disabled={!newName.trim()}>
                  Create
                </button>
                <button className="btn btn-quiet" type="button" onClick={() => setShowNew(false)}>
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <button className="btn btn-primary btn-wide" onClick={() => setShowNew(true)}>
              <Icon name="plus" />
              New collection
            </button>
          )}
          <ul className="pages collections-list">
            {collections?.map((candidate) => (
              <li key={candidate.id} className="pages-item">
                <button
                  className="page-row"
                  aria-current={candidate.id === collectionId ? "page" : undefined}
                  onClick={() => selectCollection(candidate.id)}
                >
                  <span className="page-name">
                    <Icon name="collections" />
                    {candidate.name}
                  </span>
                  {candidate.private && (
                    <span className="page-private" title="Private: no app can read it">
                      <Icon name="lock" />
                      <span className="sr-only">Private</span>
                    </span>
                  )}
                  <span className="collection-count">{candidate.entryCount}</span>
                </button>
              </li>
            ))}
          </ul>
          {collections?.length === 0 && (
            <p className="sidebar-empty">No collections yet. Make one, or import a CSV.</p>
          )}
          <div className="sidebar-foot">
            <button className="foot-btn" onClick={() => void pickCsv(null)}>
              <Icon name="plus" />
              Import CSV
            </button>
          </div>
        </div>
      </aside>

      <main className="stage">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={workspace.toggleSidebar}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide collections (Ctrl+\\)" : "Show collections (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide collections" : "Show collections"}</span>
          </button>
          <p className="crumbs">
            <span>collections</span>
            {collection && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{entry?.title || collection.name}</span>
              </>
            )}
          </p>
        </header>

        <div className="stage-scroll collections-scroll">
          {entry && page ? (
            <EntryPane
              page={{ ...page, title: entry.title || page.title }}
              entry={entry}
              fields={fields}
              linkChoices={linkEntries.filter((candidate) => candidate.id !== entry.id)}
              pageCount={pages.length}
              onBack={() => {
                setEntryId(null);
                setEntry(null);
                opened.current = null;
              }}
              onRename={(pageId, title) => {
                workspace.renamePage(pageId, title);
                setEntries((current) =>
                  current.map((candidate) => (candidate.id === pageId ? { ...candidate, title } : candidate)),
                );
                setEntry((current) => (current?.id === pageId ? { ...current, title } : current));
              }}
              onSaveValue={(id, fieldId, value) => void saveValue(id, fieldId, value)}
              onDelete={(id) => void deleteEntry(id)}
              onOpenEntry={(id) => void openEntryById(id)}
              onReport={report}
            />
          ) : collection ? (
            <>
              <div className="collection-head">
                <div className="collection-title-row">
                  <Icon name="collections" />
                  <input
                    className="collection-title-input"
                    value={nameDraft}
                    aria-label="Collection name"
                    maxLength={200}
                    onChange={(event) => setNameDraft(event.target.value)}
                    onBlur={() => void commitName()}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") event.currentTarget.blur();
                      if (event.key === "Escape") setNameDraft(collection.name);
                    }}
                  />
                  <button
                    className="doc-private"
                    aria-pressed={collection.private}
                    title={
                      collection.private
                        ? "Private: no app can read this collection or its entries"
                        : "Make this collection Private"
                    }
                    onClick={() => void togglePrivate()}
                  >
                    <Icon name="lock" />
                    {collection.private ? "Private" : "Make Private"}
                  </button>
                </div>
                {collection.description && (
                  <p className="collection-description">{collection.description}</p>
                )}
                <div className="collection-actions">
                  <button className="btn btn-quiet" onClick={newEntry}>
                    <Icon name="plus" />
                    New entry
                  </button>
                  <button className="btn btn-quiet" onClick={() => setEditingFields(true)}>
                    <Icon name="organizer" />
                    Fields
                  </button>
                  <button className="btn btn-quiet" onClick={() => void pickCsv(collection.id)}>
                    Import CSV
                  </button>
                  <button
                    className="btn btn-quiet btn-danger"
                    onClick={() => setConfirmDeleteCollection(true)}
                  >
                    <Icon name="trash" />
                    Delete
                  </button>
                </div>
              </div>

              <ViewBar
                fields={fields}
                views={views}
                activeViewId={activeViewId}
                filter={filter}
                sort={sort}
                kind={kind}
                groupFieldId={groupField}
                linkChoices={linkEntries}
                onApplyView={applyView}
                onFilter={(next) => {
                  setFilter(next);
                  setActiveViewId(null);
                }}
                onSort={(next) => {
                  setSort(next);
                  setActiveViewId(null);
                }}
                onKind={(next) => {
                  setKind(next);
                  setActiveViewId(null);
                  if (next === "board" && !groupField) {
                    const first = fields.find((candidate) => candidate.type === "select");
                    if (first) setGroupField(first.id);
                  }
                }}
                onGroup={(id) => {
                  setGroupField(id);
                  setActiveViewId(null);
                }}
                onSaveView={(name) => void saveView(name)}
                onDeleteView={(id) => void deleteView(id)}
              />

              <CollectionTable
                fields={fields}
                entries={entries}
                kind={kind}
                groupFieldId={groupField}
                linkChoices={linkEntries}
                onOpenEntry={(id) => void openEntryById(id)}
                onNewEntry={() => void newEntry()}
                onSaveValue={(id, fieldId, value) => void saveValue(id, fieldId, value)}
              />
            </>
          ) : (
            <div className="blank">
              <HorusMark />
              <h1 className="blank-title">Structured lists, readable by your apps</h1>
              <p className="blank-text">
                Tasks, books, people, expenses, a journal: a table now, a schema other apps can
                rely on. Entries are ordinary pages, with their fields above the text.
              </p>
              <button className="btn btn-primary" onClick={() => setShowNew(true)}>
                <Icon name="plus" />
                New collection
              </button>
              <p className="blank-keys">Your built-in collections are ready in the sidebar.</p>
            </div>
          )}
        </div>
      </main>

      {editingFields && collection && (
        <FieldEditor
          collection={collection}
          fields={fields}
          collections={collections ?? []}
          onClose={() => setEditingFields(false)}
          onChanged={() => {
            refresh();
            void loadCollections();
          }}
          onReport={report}
        />
      )}

      {confirmDeleteCollection && collection && (
        <Confirm
          title={`Delete “${collection.name}”?`}
          text={
            collection.builtIn
              ? "This is a built-in collection. It and its entries go to the trash; a built-in is made again when the vault opens, empty."
              : "The collection is removed and its entries go to the trash for 30 days."
          }
          confirmLabel="Delete collection"
          onConfirm={() => void deleteCollection()}
          onCancel={() => setConfirmDeleteCollection(false)}
        />
      )}

      {csv && (
        <CsvImportDialog
          preview={csv.preview}
          collectionId={csv.collectionId}
          collectionName={collection?.name ?? null}
          fields={csv.collectionId ? fields : []}
          onClose={() => setCsv(null)}
          onImported={(summary) => void imported(summary)}
          onReport={report}
        />
      )}
    </>
  );
});
