/**
 * The Documents section: the folder tree, the list of files, and the detail
 * view with a preview, versions, tags and the outside-editor actions.
 *
 * The webview never sees a file path. Import and export use dialogs in Rust,
 * a drop sends only a boolean to say where the files should go, and every byte
 * for a preview comes through a command.
 */
import { memo, useCallback, useEffect, useMemo, useState } from "react";

import { Icon } from "../../components/Icon";
import {
  IpcCallError,
  ipc,
  onDocumentFileGone,
  onDocumentsChanged,
  type DocumentFolder,
  type DocumentItem,
  type DocumentSession,
  type DocumentVersion,
} from "../../lib/ipc";
import { setDocumentTitles } from "../../lib/pageTitles";
import { DocumentPreview } from "./DocumentPreview";
import { MarkdownEditor } from "./MarkdownEditor";
import {
  documentsInFolder,
  documentSubtitle,
  formatSize,
  formatWhen,
  folderPath,
  folderTree,
  kindLabel,
  versionSource,
} from "./documentsModel";

const NOTICE_MS = 6_000;
const SESSION_POLL_MS = 2_000;

interface Props {
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  sidebarOpen: boolean;
  toggleSidebar: () => void;
  onReport: (message: string) => void;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError ? error.message : fallback;
}

/** The trash is a place, not a folder. */
const TRASH = "__trash__";

export const DocumentsScreen = memo(function DocumentsScreen({
  selectedId,
  onSelect,
  sidebarOpen,
  toggleSidebar,
  onReport,
}: Props) {
  const [folders, setFolders] = useState<DocumentFolder[]>([]);
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [trash, setTrash] = useState<DocumentItem[]>([]);
  const [versions, setVersions] = useState<DocumentVersion[]>([]);
  const [sessions, setSessions] = useState<DocumentSession[]>([]);
  const [place, setPlace] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ text: string; id: number } | null>(null);
  const [folderDraft, setFolderDraft] = useState<{
    parent: string | null;
    name: string;
    /** Set when the dialog renames this folder instead of creating one. */
    renameId?: string;
  } | null>(null);
  const [renaming, setRenaming] = useState(false);
  const [nameDraft, setNameDraft] = useState("");
  const [tagDraft, setTagDraft] = useState("");
  const [confirmPurge, setConfirmPurge] = useState<DocumentItem | null>(null);
  const [confirmTrash, setConfirmTrash] = useState<DocumentItem | null>(null);
  /** The document currently open in Horus's own Markdown editor. */
  const [editingId, setEditingId] = useState<string | null>(null);

  const report = useCallback(
    (message: string) => {
      setNotice({ text: message, id: Date.now() });
      onReport(message);
    },
    [onReport],
  );

  const reload = useCallback(async () => {
    try {
      const [nextFolders, nextDocuments, nextTrash] = await Promise.all([
        ipc.documentFolderList(),
        ipc.documentAll(),
        ipc.documentTrashList(),
      ]);
      setFolders(nextFolders);
      setDocuments(nextDocuments);
      setTrash(nextTrash);
      setDocumentTitles(nextDocuments);
    } catch {
      report("Documents couldn't be loaded. Lock and unlock the vault.");
    } finally {
      setLoading(false);
    }
  }, [report]);

  const reloadVersions = useCallback(async (id: string | null) => {
    if (!id) {
      setVersions([]);
      return;
    }
    try {
      setVersions(await ipc.documentVersions(id));
    } catch {
      setVersions([]);
    }
  }, []);

  const reloadSessions = useCallback(async () => {
    try {
      setSessions(await ipc.documentSessions());
    } catch {
      setSessions([]);
    }
  }, []);

  useEffect(() => {
    void reload();
    void reloadSessions();
  }, [reload, reloadSessions]);

  useEffect(() => {
    void reloadVersions(selectedId);
  }, [reloadVersions, selectedId]);

  // A drop belongs to Documents while this screen is open. Only a boolean is
  // sent; Rust holds the paths and imports them.
  useEffect(() => {
    void ipc.documentSetDropTarget(true).catch(() => undefined);
    window.__horusDocumentsDropped = (count) => {
      report(
        count === 0
          ? "Those files couldn't be added."
          : count === 1
            ? "Added 1 document."
            : `Added ${count} documents.`,
      );
      void reload();
    };
    return () => {
      delete window.__horusDocumentsDropped;
      void ipc.documentSetDropTarget(false).catch(() => undefined);
    };
  }, [reload, report]);

  useEffect(() => onDocumentsChanged(() => void reload()), [reload]);

  useEffect(
    () =>
      onDocumentFileGone(() => {
        report("The editor no longer has this file open here.");
        void reloadSessions();
        void reload();
      }),
    [reload, reloadSessions, report],
  );

  // A session's automatic saves become versions; keep the banner and the
  // history in step while an editor is open.
  useEffect(() => {
    if (sessions.length === 0) return;
    const timer = window.setInterval(() => {
      void reloadSessions();
      void reload();
      if (selectedId) void reloadVersions(selectedId);
    }, SESSION_POLL_MS);
    return () => window.clearInterval(timer);
  }, [reload, reloadSessions, reloadVersions, selectedId, sessions.length]);

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), NOTICE_MS);
    return () => window.clearTimeout(timer);
  }, [notice]);

  useEffect(() => {
    if (place === TRASH && selectedId) {
      const still = trash.some((document) => document.id === selectedId);
      if (!still) onSelect(null);
    }
  }, [onSelect, place, selectedId, trash]);

  const tree = useMemo(() => folderTree(folders), [folders]);
  const showingTrash = place === TRASH;
  const selected =
    (showingTrash ? trash : documents).find((document) => document.id === selectedId) ??
    documents.find((document) => document.id === selectedId) ??
    null;
  const list = showingTrash ? trash : documentsInFolder(documents, folders, place);
  const session = selected ? sessions.find((candidate) => candidate.documentId === selected.id) : undefined;

  const openFolder = (id: string | null) => {
    setPlace(id);
    onSelect(null);
  };

  const run = async (work: () => Promise<void>, failure: string) => {
    setBusy(true);
    try {
      await work();
    } catch (error) {
      report(messageOf(error, failure));
    } finally {
      setBusy(false);
    }
  };

  const importFile = () =>
    run(async () => {
      const document = await ipc.documentImport(place === TRASH ? null : place);
      if (!document) return;
      await reload();
      onSelect(document.id);
      report(`${document.name} was added.`);
    }, "That file couldn't be added.");

  const saveFolder = () =>
    run(async () => {
      const draft = folderDraft;
      if (!draft || !draft.name.trim()) return;
      if (draft.renameId) {
        await ipc.documentRenameFolder(draft.renameId, draft.name);
        setFolderDraft(null);
        await reload();
        report("Folder renamed.");
        return;
      }
      const folder = await ipc.documentCreateFolder(draft.name, draft.parent);
      setFolderDraft(null);
      await reload();
      setPlace(folder.id);
      report(`Folder “${folder.name}” created.`);
    }, "That folder couldn't be saved.");

  const deleteFolder = (folder: DocumentFolder) =>
    run(async () => {
      await ipc.documentDeleteFolder(folder.id);
      setPlace(folder.parentId);
      await Promise.all([reload(), reloadSessions()]);
      report("Folder removed. Its documents moved up a level.");
    }, "That folder couldn't be removed.");

  const moveFolder = (folder: DocumentFolder, parentId: string | null) =>
    run(async () => {
      await ipc.documentMoveFolder(folder.id, parentId);
      await reload();
      report("Folder moved.");
    }, "That folder couldn't be moved.");

  const saveRename = () =>
    run(async () => {
      if (!selected) return;
      const next = await ipc.documentRename(selected.id, nameDraft);
      setRenaming(false);
      await reload();
      report(`Renamed to “${next.name}”.`);
    }, "The name couldn't be saved.");

  const openExternal = () =>
    run(async () => {
      if (!selected) return;
      const opened = await ipc.documentOpenExternal(selected.id);
      await reloadSessions();
      report(
        opened.reused
          ? `${opened.fileName} is already open in your editor. Changes are saved here automatically.`
          : `Opened ${opened.fileName} in your default application. Changes are saved here automatically.`,
      );
    }, "That document couldn't be opened in an editor.");

  const editInHorus = () => {
    if (!selected) return;
    setEditingId(selected.id);
  };

  const closeHorusEditor = () => {
    setEditingId(null);
    void reloadVersions(selected?.id ?? "").catch(() => undefined);
    void reload();
  };

  const doneEditing = () =>
    run(async () => {
      if (!selected) return;
      await ipc.documentDoneEditing(selected.id);
      await Promise.all([reloadSessions(), reload(), reloadVersions(selected.id)]);
      report("Editing finished. The temporary copy is deleted.");
    }, "The editing session couldn't be closed.");

  const exportVersion = (number: number | null) =>
    run(async () => {
      if (!selected) return;
      const written = await ipc.documentExport(selected.id, number);
      if (written) report("Exported the original file.");
    }, "The file couldn't be exported.");

  const restoreVersion = (version: DocumentVersion) =>
    run(async () => {
      if (!selected) return;
      await ipc.documentRestoreVersion(selected.id, version.number);
      await Promise.all([reload(), reloadVersions(selected.id)]);
      report(`Version ${version.number} was brought back as a new version.`);
    }, "That version couldn't be restored.");

  const addTag = () =>
    run(async () => {
      if (!selected || !tagDraft.trim()) return;
      await ipc.documentTag(selected.id, tagDraft);
      setTagDraft("");
      await reload();
    }, "The tag couldn't be added.");

  const removeTag = (tag: string) =>
    run(async () => {
      if (!selected) return;
      await ipc.documentUntag(selected.id, tag);
      await reload();
    }, "The tag couldn't be removed.");

  const moveToTrash = () =>
    run(async () => {
      const target = confirmTrash;
      setConfirmTrash(null);
      if (!target) return;
      await ipc.documentTrash(target.id);
      onSelect(null);
      await Promise.all([reload(), reloadSessions()]);
      report("Moved to the trash. It stays for 30 days.");
    }, "That document couldn't be moved to the trash.");

  const restore = (document: DocumentItem) =>
    run(async () => {
      await ipc.documentRestore(document.id);
      await reload();
      setPlace(document.folderId ?? null);
      onSelect(document.id);
      report("Document restored.");
    }, "That document couldn't be restored.");

  const purge = () =>
    run(async () => {
      const target = confirmPurge;
      setConfirmPurge(null);
      if (!target) return;
      await ipc.documentPurge(target.id);
      onSelect(null);
      await reload();
      report("Deleted forever. Its stored bytes are gone.");
    }, "That document couldn't be deleted.");

  const togglePrivate = () =>
    run(async () => {
      if (!selected) return;
      const next = await ipc.documentSetPrivate(selected.id, !selected.private);
      await reload();
      report(next.private ? "Marked Private. No connected app can see it." : "The Private mark was removed.");
    }, "The Private mark couldn't be changed.");

  const moveToFolder = (folderId: string | null) =>
    run(async () => {
      if (!selected) return;
      await ipc.documentMove(selected.id, folderId);
      await reload();
      report(folderId ? "Moved into the folder." : "Moved to the top level.");
    }, "That document couldn't be moved.");

  const currentFolder = selected?.folderId ?? null;

  return (
    <>
      <aside className="sidebar" aria-label="Documents" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Documents</h2>
            <span className="sidebar-count">{documents.length}</span>
          </header>
          <button className="btn btn-primary btn-wide" onClick={() => void importFile()} disabled={busy}>
            <Icon name="plus" />
            Add a document
          </button>
          <ul className="pages documents-tree">
            <li className="pages-item">
              <button
                className="page-row"
                aria-current={place === null && !showingTrash ? "page" : undefined}
                onClick={() => openFolder(null)}
              >
                <span className="page-name">
                  <Icon name="documents" />
                  All documents
                </span>
              </button>
            </li>
            {tree.map(({ folder, depth }) => (
              <li key={folder.id} className="pages-item">
                <div className="documents-folder-row" data-depth={depth}>
                  <button
                    className="page-row"
                    aria-current={place === folder.id && !showingTrash ? "page" : undefined}
                    onClick={() => openFolder(folder.id)}
                  >
                    <span className="page-name">
                      <Icon name="folder" />
                      {folder.name}
                    </span>
                  </button>
                  <button
                    className="row-btn"
                    title={`New folder inside ${folder.name}`}
                    aria-label={`New folder inside ${folder.name}`}
                    onClick={() => setFolderDraft({ parent: folder.id, name: "" })}
                  >
                    <Icon name="plus" />
                  </button>
                </div>
              </li>
            ))}
          </ul>
          <button
            className="foot-btn"
            onClick={() => setFolderDraft({ parent: place && place !== TRASH ? place : null, name: "" })}
          >
            <Icon name="folder" />
            New folder
          </button>
          <div className="sidebar-foot">
            <button className="foot-btn" onClick={() => openFolder(TRASH)}>
              <Icon name="trash" />
              Trash {trash.length > 0 && <span className="keys-row-kind">{trash.length}</span>}
            </button>
          </div>
        </div>
      </aside>

      <main className="stage">
        <header className="topbar">
          <button
            className="icon-btn"
            onClick={toggleSidebar}
            aria-expanded={sidebarOpen}
            title={sidebarOpen ? "Hide documents (Ctrl+\\)" : "Show documents (Ctrl+\\)"}
          >
            <Icon name="sidebar" />
            <span className="sr-only">{sidebarOpen ? "Hide documents" : "Show documents"}</span>
          </button>
          <p className="crumbs">
            <span>documents</span>
            {showingTrash ? (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">trash</span>
              </>
            ) : place ? (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{folderPath(folders, place)}</span>
              </>
            ) : null}
            {selected && !showingTrash && (
              <>
                <span className="crumbs-sep" aria-hidden="true">
                  /
                </span>
                <span className="crumbs-here">{selected.name}</span>
              </>
            )}
          </p>
          <button className="btn btn-quiet" onClick={() => void importFile()} disabled={busy}>
            <Icon name="plus" />
            Add
          </button>
        </header>

        <div className="stage-scroll documents-scroll">
          <div className="documents-layout">
            <section className="documents-list" aria-label={showingTrash ? "Trash" : "Documents"}>
              {place && !showingTrash
                ? (() => {
                    const folder = folders.find((candidate) => candidate.id === place);
                    if (!folder) return null;
                    const blocked = new Set([folder.id, ...folders.filter((candidate) => {
                      let at = candidate.parentId;
                      let depth = 0;
                      while (at) {
                        if (at === folder.id) return true;
                        const parent = folders.find((entry) => entry.id === at);
                        at = parent?.parentId ?? null;
                        if (++depth > folders.length + 1) break;
                      }
                      return false;
                    }).map((candidate) => candidate.id)]);
                    return (
                      <div className="documents-folder-bar">
                        <span className="documents-folder-name">{folderPath(folders, folder.id)}</span>
                        <button
                          className="btn btn-quiet"
                          onClick={() =>
                            setFolderDraft({ parent: folder.parentId, name: folder.name, renameId: folder.id })
                          }
                        >
                          Rename
                        </button>
                        <select
                          className="field-input documents-folder-select"
                          aria-label="Move this folder"
                          value=""
                          onChange={(event) => {
                            if (event.target.value) void moveFolder(folder, event.target.value === "__top" ? null : event.target.value);
                          }}
                        >
                          <option value="">Move into…</option>
                          <option value="__top">Top level</option>
                          {tree
                            .filter((node) => !blocked.has(node.folder.id))
                            .map((node) => (
                              <option key={node.folder.id} value={node.folder.id}>
                                {`${"— ".repeat(node.depth)}${node.folder.name}`}
                              </option>
                            ))}
                        </select>
                        <button
                          className="btn btn-quiet btn-danger"
                          onClick={() => void deleteFolder(folder)}
                          disabled={busy}
                        >
                          Delete folder
                        </button>
                      </div>
                    );
                  })()
                : null}
              {loading ? (
                <p className="doc-preview-note">Loading documents…</p>
              ) : list.length === 0 ? (
                <p className="documents-empty">
                  {showingTrash ? "The trash is empty." : "No documents in this folder."}
                </p>
              ) : (
                <ul className="pages">
                  {list.map((document) => (
                    <li key={document.id} className="pages-item">
                      <button
                        className="page-row documents-row"
                        aria-current={document.id === selectedId ? "page" : undefined}
                        onClick={() => {
                          onSelect(document.id);
                          setRenaming(false);
                        }}
                      >
                        <span className="page-name">
                          <span className="documents-row-icon">
                            <Icon name="documents" />
                          </span>
                          <span className="documents-kind" data-private={document.private}>
                            {kindLabel(document)}
                          </span>
                          <span className="keys-row-text">
                            <span className="keys-row-name">{document.name}</span>
                            <span className="keys-row-sub">{documentSubtitle(document)}</span>
                          </span>
                        </span>
                        {document.private && (
                          <span className="documents-private" title="Private: no connected app can read it">
                            <Icon name="lock" />
                          </span>
                        )}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            <section className="documents-detail" aria-label="Document">
              {!selected ? (
                <div className="key-empty">
                  <Icon name="documents" />
                  {list.length === 0 && !showingTrash ? (
                    <>
                      <h1>Your files, encrypted</h1>
                      <p>
                        Add a PDF, a Word or LibreOffice file, a spreadsheet or a picture. Horus keeps the
                        original encrypted, previews it, and saves every edit as a new version. You can also
                        drop files on this screen.
                      </p>
                      <button className="btn btn-primary" onClick={() => void importFile()} disabled={busy}>
                        <Icon name="plus" />
                        Add a document
                      </button>
                    </>
                  ) : (
                    <>
                      <h1>{showingTrash ? "Deleted documents" : "Choose a document"}</h1>
                      <p>
                        {showingTrash
                          ? "Select one to restore it or delete it for good."
                          : "Select a file on the left to preview it, open it in your editor, or see its versions."}
                      </p>
                    </>
                  )}
                </div>
              ) : showingTrash ? (
                <article className="key-detail">
                  <div className="key-head">
                    <Icon name="documents" />
                    <h1 className="key-title">{selected.name}</h1>
                    <span className="key-badge">In the trash</span>
                  </div>
                  <p className="panel-text">
                    It stays here for 30 days, then its stored bytes are removed for good.
                  </p>
                  <div className="choice-actions">
                    <button className="btn btn-primary" onClick={() => void restore(selected)} disabled={busy}>
                      <Icon name="restore" />
                      Restore
                    </button>
                    <button className="btn btn-quiet btn-danger" onClick={() => setConfirmPurge(selected)}>
                      <Icon name="trash" />
                      Delete forever
                    </button>
                  </div>
                </article>
              ) : (
                <article className="key-detail documents-detail-body">
                  <div className="key-head">
                    <span className="documents-kind documents-kind-large">{kindLabel(selected)}</span>
                    {renaming ? (
                      <input
                        className="field-input documents-name-input"
                        autoFocus
                        value={nameDraft}
                        aria-label="Document name"
                        onChange={(event) => setNameDraft(event.target.value)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") void saveRename();
                          if (event.key === "Escape") setRenaming(false);
                        }}
                      />
                    ) : (
                      <h1 className="key-title">{selected.name}</h1>
                    )}
                    <span className="key-badge">{formatSize(selected.size)}</span>
                    {selected.private && <span className="key-badge documents-private-badge">Private</span>}
                    {renaming ? (
                      <button className="btn btn-quiet" onClick={() => void saveRename()} disabled={busy}>
                        Save
                      </button>
                    ) : (
                      <button
                        className="btn btn-quiet"
                        onClick={() => {
                          setRenaming(true);
                          setNameDraft(selected.name);
                        }}
                      >
                        Rename
                      </button>
                    )}
                  </div>

                  {session && (
                    <div className="documents-session" role="status">
                      <Icon name="lock" />
                      <div>
                        <p className="documents-session-title">
                          Open in your editor as {session.fileName}
                        </p>
                        <p className="panel-text">
                          Changes are saved here automatically, and every real save becomes a version.
                          While it is open, an unencrypted copy exists on disk; external editors may
                          keep their own recovery copies elsewhere. Horus cannot reach those.
                        </p>
                      </div>
                      <button className="btn btn-quiet" onClick={() => void doneEditing()} disabled={busy}>
                        Done editing
                      </button>
                    </div>
                  )}

                  <div className="key-actions documents-actions">
                    {selected.preview === "markdown" && (
                      <button className="btn btn-primary" onClick={editInHorus} disabled={busy}>
                        <Icon name="documents" />
                        Edit in Horus
                      </button>
                    )}
                    <button className="btn btn-primary" onClick={() => void openExternal()} disabled={busy}>
                      <Icon name="documents" />
                      {session ? "Show the editing session" : "Open in your editor"}
                    </button>
                    <button className="btn btn-quiet" onClick={() => void exportVersion(null)} disabled={busy}>
                      <Icon name="move" />
                      Export original
                    </button>
                    <button className="btn btn-quiet" onClick={() => void togglePrivate()} disabled={busy}>
                      <Icon name="lock" />
                      {selected.private ? "Remove Private" : "Mark Private"}
                    </button>
                    <button
                      className="btn btn-quiet btn-danger"
                      onClick={() => setConfirmTrash(selected)}
                      disabled={busy}
                    >
                      <Icon name="trash" />
                      Move to trash
                    </button>
                  </div>

                  <div className="documents-tags">
                    <span className="key-meta-label">Tags</span>
                    <div className="documents-tag-list">
                      {selected.tags.map((tag) => (
                        <button
                          key={tag}
                          className="documents-tag"
                          title={`Remove #${tag}`}
                          onClick={() => void removeTag(tag)}
                        >
                          #{tag}
                          <Icon name="close" />
                        </button>
                      ))}
                      <input
                        className="field-input documents-tag-input"
                        placeholder="Add a tag, then Enter"
                        aria-label="Add a tag"
                        value={tagDraft}
                        spellCheck={false}
                        onChange={(event) => setTagDraft(event.target.value)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") void addTag();
                        }}
                      />
                    </div>
                  </div>

                  <div className="documents-folder-line">
                    <span className="key-meta-label">Folder</span>
                    <select
                      className="field-input documents-folder-select"
                      aria-label="Folder"
                      value={currentFolder ?? ""}
                      onChange={(event) => void moveToFolder(event.target.value || null)}
                    >
                      <option value="">Top level</option>
                      {tree.map(({ folder, depth }) => (
                        <option key={folder.id} value={folder.id}>
                          {`${"— ".repeat(depth)}${folder.name}`}
                        </option>
                      ))}
                    </select>
                    <span className="panel-text">Changed {formatWhen(selected.updatedAt)}</span>
                  </div>

                  <div className="documents-preview">
                    {editingId === selected.id ? (
                      <MarkdownEditor
                        key={selected.id}
                        document={selected}
                        onReport={onReport}
                        onClosed={closeHorusEditor}
                      />
                    ) : (
                      <DocumentPreview key={selected.id} document={selected} onReport={onReport} />
                    )}
                  </div>

                  <section className="documents-versions" aria-label="Versions">
                    <header className="documents-section-head">
                      <h2 className="key-meta-label">Versions</h2>
                      <span className="panel-text">
                        The latest 25 are kept. Restoring makes a new version; nothing is destroyed.
                      </span>
                    </header>
                    <ul className="documents-version-list">
                      {versions.map((version) => (
                        <li key={version.id} className="documents-version">
                          <span className="documents-version-number">v{version.number}</span>
                          <span className="documents-version-meta">
                            {versionSource(version.source)} · {formatSize(version.size)} ·{" "}
                            {formatWhen(version.createdAt)}
                          </span>
                          {version.number !== selected.currentVersion && (
                            <>
                              <button
                                className="btn btn-quiet"
                                onClick={() => void exportVersion(version.number)}
                                disabled={busy}
                              >
                                Export
                              </button>
                              <button
                                className="btn btn-quiet"
                                onClick={() => void restoreVersion(version)}
                                disabled={busy}
                              >
                                Restore
                              </button>
                            </>
                          )}
                          {version.number === selected.currentVersion && (
                            <span className="documents-current">Current</span>
                          )}
                        </li>
                      ))}
                    </ul>
                  </section>
                </article>
              )}
            </section>
          </div>

          {showingTrash && (
            <p className="panel-text">
              Restoring a document brings back every version it had. Deleting forever removes its
              encrypted blobs from the file store.
            </p>
          )}

          {notice && (
            <p key={notice.id} className="key-notice" role="status">
              <Icon name="check" />
              {notice.text}
            </p>
          )}
        </div>
      </main>

      {folderDraft && (
        <div className="overlay" onMouseDown={() => setFolderDraft(null)}>
          <div className="sheet confirm" role="dialog" aria-label="New folder" onMouseDown={(e) => e.stopPropagation()}>
            <h2 className="confirm-title">{folderDraft.renameId ? "Rename folder" : "New folder"}</h2>
            <label className="field">
              <span className="field-label">Name</span>
              <input
                className="field-input"
                autoFocus
                value={folderDraft.name}
                onChange={(event) => setFolderDraft({ ...folderDraft, name: event.target.value })}
                onKeyDown={(event) => {
                  if (event.key === "Enter") void saveFolder();
                }}
              />
            </label>
            <div className="confirm-actions">
              <button className="btn btn-primary" onClick={() => void saveFolder()} disabled={busy}>
                {folderDraft.renameId ? "Save" : "Create"}
              </button>
              <button className="btn btn-quiet" onClick={() => setFolderDraft(null)}>
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}

      {confirmTrash && (
        <div className="overlay" onMouseDown={() => setConfirmTrash(null)}>
          <div className="sheet confirm" role="alertdialog" aria-label="Move to trash" onMouseDown={(e) => e.stopPropagation()}>
            <h2 className="confirm-title">Move “{confirmTrash.name}” to the trash?</h2>
            <p className="panel-text">It can be restored for 30 days.</p>
            <div className="confirm-actions">
              <button className="btn btn-quiet btn-danger" onClick={() => void moveToTrash()}>
                Move to trash
              </button>
              <button className="btn btn-quiet" autoFocus onClick={() => setConfirmTrash(null)}>
                Keep it
              </button>
            </div>
          </div>
        </div>
      )}

      {confirmPurge && (
        <div className="overlay" onMouseDown={() => setConfirmPurge(null)}>
          <div className="sheet confirm" role="alertdialog" aria-label="Delete forever" onMouseDown={(e) => e.stopPropagation()}>
            <h2 className="confirm-title">Delete “{confirmPurge.name}” forever?</h2>
            <p className="panel-text">
              Every version is removed from Horus. This cannot be undone.
            </p>
            <div className="confirm-actions">
              <button className="btn btn-quiet btn-danger" onClick={() => void purge()}>
                Delete forever
              </button>
              <button className="btn btn-quiet" autoFocus onClick={() => setConfirmPurge(null)}>
                Keep it
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
});

