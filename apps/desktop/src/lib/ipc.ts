/**
 * The only module that talks to the Tauri backend. It wraps the generated
 * bindings (bindings.ts, produced by tauri-specta), turns rejections into
 * `IpcCallError`s with a stable `code`, and converts base64 to bytes.
 */
import {
  commands,
  type ErrorCode,
  type IpcError,
  type PageDto_Serialize,
  type AppDto_Serialize,
  type ProjectSummaryDto_Serialize,
  type GitInfoDto_Serialize,
  type ProjectFileDto_Serialize,
  type TextPreviewDto,
  type InboxNoteDto_Serialize,
  type VaultStatus,
  type ScopeInput,
  type ExportSummaryDto,
  type ImportSummaryDto,
} from "./bindings";
import { base64ToBytes, bytesToBase64 } from "./base64";

export type { ScopeInput };

export type { ErrorCode, VaultStatus };

export interface Page {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  pinned: boolean;
  /** Set when the page is a note of a project. */
  projectId: string | null;
  /** Set while the page is in the trash. */
  deletedAt: number | null;
  /** The page this one sits inside, if any. */
  parentId: string | null;
  /** Whether this page itself carries the Private mark. */
  private: boolean;
}

/** A paired app, as the Connected apps screen shows it. */
export interface ConnectedApp {
  id: string;
  name: string;
  /** The first characters of the token, so two apps can be told apart. */
  tokenHint: string;
  scopes: { sections: string[]; tags: string[]; subtrees: string[] };
  cloudAllowed: boolean;
  createdAt: number;
  lastUsedAt: number | null;
  revoked: boolean;
}

/** A newly paired app: the token comes back once and cannot be shown again. */
export interface PairedApp {
  app: ConnectedApp;
  token: string;
  mcpCommand: string;
}

/** One recorded request. Never holds page content. */
export interface AccessLogEntry {
  id: string;
  appName: string;
  at: number;
  kind: string;
  name: string;
  itemCount: number;
  resultCode: string;
}

/** Whether the door is listening, and where. */
export interface DoorStatus {
  listening: boolean;
  socketPath: string | null;
  httpPort: number | null;
}

export interface SearchHit {
  page: Page;
  /** Text around the match, split into plain and matched pieces. */
  snippet: { text: string; match: boolean }[];
}

export interface PageGraph {
  links: { source: string; target: string }[];
  tags: { pageId: string; tag: string }[];
}

export interface Project {
  id: string;
  name: string;
  /** The folder on this device, if one is linked. */
  path: string | null;
  /** Whether that folder exists right now. */
  available: boolean;
}

export interface Backup {
  /** Identifies the backup when restoring it. */
  name: string;
  createdAt: number;
  sizeBytes: number;
}

export interface FileEntry {
  name: string;
  /** Relative to the project folder, `/` separated. */
  relPath: string;
  isDir: boolean;
}

export interface ExportSummary {
  pages: number;
  pictures: number;
  skipped: number;
}

export interface ImportSummary {
  rootPageId: string;
  pages: number;
  linksResolved: number;
  linksUnresolved: number;
  pictures: number;
  skipped: number;
}

export interface PageState {
  page: Page;
  /** Full Yjs state as a v1 update. */
  state: Uint8Array;
}

export interface InboxStatus {
  /** The pinned Inbox page, created on first use. */
  pageId: string;
  /** Notes plus suggested edits waiting for review. */
  count: number;
}

export interface InboxNote {
  page: Page;
  /** The app that wrote the note, e.g. "Claude Code". */
  originApp: string;
}

export interface InboxSuggestion {
  id: string;
  targetPageId: string;
  targetTitle: string;
  /** The app that proposed the edit. */
  originApp: string;
  /** The Markdown the page would become. */
  proposal: string;
  /** The page's Markdown right now. */
  base: string;
  createdAt: number;
  /** True when the target changed since the suggestion was made. */
  pageChanged: boolean;
}

export class IpcCallError extends Error {
  readonly code: ErrorCode;
  constructor(code: ErrorCode, message: string) {
    super(message);
    this.name = "IpcCallError";
    this.code = code;
  }
}

function isIpcError(value: unknown): value is IpcError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as IpcError).code === "string" &&
    typeof (value as IpcError).message === "string"
  );
}

async function call<T>(promise: Promise<T>): Promise<T> {
  try {
    return await promise;
  } catch (error) {
    if (isIpcError(error)) throw new IpcCallError(error.code, error.message);
    throw new IpcCallError("internal", "unexpected error");
  }
}

function toPage(dto: PageDto_Serialize): Page {
  return {
    id: dto.id,
    title: dto.title,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    pinned: dto.pinned,
    projectId: dto.project_id,
    deletedAt: dto.deleted_at,
    parentId: dto.parent_id,
    private: dto.private,
  };
}

function toApp(dto: AppDto_Serialize): ConnectedApp {
  return {
    id: dto.id,
    name: dto.name,
    tokenHint: dto.token_hint,
    scopes: dto.scopes,
    cloudAllowed: dto.cloud_allowed,
    createdAt: dto.created_at ?? 0,
    lastUsedAt: dto.last_used_at ?? null,
    revoked: dto.revoked,
  };
}

function toLogEntry(dto: {
  id: string;
  app_name: string;
  at: number | null;
  kind: string;
  name: string;
  item_count: number | null;
  result_code: string;
}): AccessLogEntry {
  return {
    id: dto.id,
    appName: dto.app_name,
    at: dto.at ?? 0,
    kind: dto.kind,
    name: dto.name,
    itemCount: dto.item_count ?? 0,
    resultCode: dto.result_code,
  };
}

function toBackup(dto: { name: string; created_at: number | null; size_bytes: number | null }): Backup {
  return { name: dto.name, createdAt: dto.created_at ?? 0, sizeBytes: dto.size_bytes ?? 0 };
}

/** The backend marks matched words with U+0002 … U+0003. */
function toSnippet(raw: string): SearchHit["snippet"] {
  const START = String.fromCharCode(2);
  const END = String.fromCharCode(3);
  const pieces: SearchHit["snippet"] = [];
  const plain = (text: string) => {
    if (text) pieces.push({ text: text.replace(/\s+/g, " "), match: false });
  };
  raw.split(START).forEach((part, index) => {
    if (index === 0) return plain(part);
    const [match = "", rest = ""] = part.split(END);
    if (match) pieces.push({ text: match, match: true });
    plain(rest);
  });
  return pieces;
}

function toExportSummary(dto: ExportSummaryDto): ExportSummary {
  return { pages: dto.pages, pictures: dto.pictures, skipped: dto.skipped };
}

function toImportSummary(dto: ImportSummaryDto): ImportSummary {
  return {
    rootPageId: dto.root_page_id,
    pages: dto.pages,
    linksResolved: dto.links_resolved,
    linksUnresolved: dto.links_unresolved,
    pictures: dto.pictures,
    skipped: dto.skipped,
  };
}

const done = (): undefined => undefined;

export const ipc = {
  vaultStatus: (): Promise<VaultStatus> => call(commands.vaultStatus()),
  /** Resolves to the new vault's recovery key, to show once. */
  vaultCreate: (passphrase: string): Promise<string> => call(commands.vaultCreate(passphrase)),
  vaultRecover: (recoveryKey: string, newPassphrase: string): Promise<void> =>
    call(commands.vaultRecover(recoveryKey, newPassphrase)).then(done),
  vaultChangePassphrase: (current: string, next: string): Promise<void> =>
    call(commands.vaultChangePassphrase(current, next)).then(done),
  /** Resolves to a new recovery key; the previous one stops working. */
  vaultNewRecoveryKey: (passphrase: string): Promise<string> =>
    call(commands.vaultNewRecoveryKey(passphrase)),
  vaultHasRecoveryKey: (): Promise<boolean> => call(commands.vaultHasRecoveryKey()),
  backupList: async (): Promise<Backup[]> => (await call(commands.backupList())).map(toBackup),
  backupNow: async (): Promise<Backup> => toBackup(await call(commands.backupNow())),
  backupRestore: (name: string): Promise<void> => call(commands.backupRestore(name)).then(done),
  vaultUnlock: (passphrase: string): Promise<void> =>
    call(commands.vaultUnlock(passphrase)).then(() => undefined),
  vaultLock: (): Promise<void> => call(commands.vaultLock()).then(() => undefined),
  pageList: async (): Promise<Page[]> => (await call(commands.pageList())).map(toPage),
  vaultLocation: (): Promise<string> => call(commands.vaultLocation()),
  pageCreate: async (
    title: string,
    projectId: string | null = null,
    parentId: string | null = null,
  ): Promise<Page> => toPage(await call(commands.pageCreate(title, projectId, parentId))),
  /** Puts a page inside another one, or at the top level with null. */
  pageMove: (pageId: string, parentId: string | null): Promise<void> =>
    call(commands.pageMove(pageId, parentId)).then(done),
  search: async (query: string): Promise<SearchHit[]> =>
    (await call(commands.search(query))).map((hit) => ({
      page: toPage(hit.page),
      snippet: toSnippet(hit.snippet),
    })),
  pageBacklinks: async (pageId: string): Promise<Page[]> =>
    (await call(commands.pageBacklinks(pageId))).map(toPage),
  pageGraph: async (): Promise<PageGraph> => {
    const graph = await call(commands.pageGraph());
    return {
      links: graph.links,
      tags: graph.tags.map((entry) => ({ pageId: entry.page_id, tag: entry.tag })),
    };
  },
  /** Opens a web or mail link in the system browser. */
  openExternal: (url: string): Promise<void> => call(commands.openExternal(url)).then(done),
  /** Resolves to "opened_folder" when no program could open the file itself. */
  projectOpen: (projectId: string, relPath: string): Promise<"opened" | "opened_folder"> =>
    call(commands.projectOpen(projectId, relPath)),
  projectRename: (projectId: string, name: string): Promise<void> =>
    call(commands.projectRename(projectId, name)).then(done),
  /** Opens the system folder dialog. Resolves to false if it was cancelled. */
  projectRelink: (projectId: string): Promise<boolean> => call(commands.projectRelink(projectId)),
  /** Opens the system save dialog. Resolves to false if it was cancelled. */
  exportMarkdown: (suggestedName: string, markdown: string): Promise<boolean> =>
    call(commands.exportMarkdown(suggestedName, markdown)),
  /**
   * Writes a page tree (with `pageId`) or every page (with null) as a folder
   * of Markdown files. Resolves to null if the folder dialog was cancelled.
   */
  exportPagesMarkdown: async (
    pageId: string | null,
    folderName: string,
  ): Promise<ExportSummary | null> => {
    const summary = await call(commands.exportPagesMarkdown(pageId, folderName));
    return summary && toExportSummary(summary);
  },
  /** Imports a folder of Markdown. Resolves to null if the dialog was cancelled. */
  importMarkdownFolder: async (): Promise<ImportSummary | null> => {
    const summary = await call(commands.importMarkdownFolder());
    return summary && toImportSummary(summary);
  },
  pageRename: (pageId: string, title: string): Promise<void> =>
    call(commands.pageRename(pageId, title)).then(done),
  pageSetPinned: (pageId: string, pinned: boolean): Promise<void> =>
    call(commands.pageSetPinned(pageId, pinned)).then(done),
  /** Mark a page, or clear the mark, as Private. */
  pageSetPrivate: (pageId: string, isPrivate: boolean): Promise<void> =>
    call(commands.pageSetPrivate(pageId, isPrivate)).then(done),
  /** The apps paired with this vault, revoked ones included. */
  doorPairedApps: async (): Promise<ConnectedApp[]> =>
    (await call(commands.doorPairedApps())).map(toApp),
  /** Pair a new app. The token is shown once and kept nowhere. */
  doorPairApp: async (
    name: string,
    scopes: ScopeInput,
    cloudAllowed: boolean,
  ): Promise<PairedApp> => {
    const paired = await call(commands.doorPairApp(name, scopes, cloudAllowed));
    return { app: toApp(paired.app), token: paired.token, mcpCommand: paired.mcp_command };
  },
  doorUpdateApp: async (
    appId: string,
    name: string,
    scopes: ScopeInput,
    cloudAllowed: boolean,
  ): Promise<ConnectedApp> =>
    toApp(await call(commands.doorUpdateApp(appId, name, scopes, cloudAllowed))),
  doorRevokeApp: (appId: string): Promise<void> =>
    call(commands.doorRevokeApp(appId)).then(done),
  doorAppLog: async (appId: string): Promise<AccessLogEntry[]> =>
    (await call(commands.doorAppLog(appId))).map(toLogEntry),
  doorStatus: async (): Promise<DoorStatus> => {
    const status = await call(commands.doorStatus());
    return {
      listening: status.listening,
      socketPath: status.socket_path,
      httpPort: status.http_port,
    };
  },
  pageTrash: (pageId: string): Promise<void> => call(commands.pageTrash(pageId)).then(done),
  pageRestore: (pageId: string): Promise<void> => call(commands.pageRestore(pageId)).then(done),
  pagePurge: (pageId: string): Promise<void> => call(commands.pagePurge(pageId)).then(done),
  pageTrashList: async (): Promise<Page[]> => (await call(commands.pageTrashList())).map(toPage),
  projectList: (): Promise<Project[]> => call(commands.projectList()),
  /** Opens the system folder dialog. Resolves to null if it was cancelled. */
  projectAdd: (): Promise<Project | null> => call(commands.projectAdd()),
  projectRemove: (projectId: string): Promise<void> =>
    call(commands.projectRemove(projectId)).then(done),
  projectEntries: async (projectId: string, relDir: string): Promise<FileEntry[]> =>
    (await call(commands.projectEntries(projectId, relDir))).map((entry) => ({
      name: entry.name,
      relPath: entry.rel_path,
      isDir: entry.is_dir,
    })),
  /** One walk of the project folder; snake_case fields, mapped by `projectInfo`. */
  projectSummary: (projectId: string): Promise<ProjectSummaryDto_Serialize> =>
    call(commands.projectSummary(projectId)),
  /** Read-only git facts; null when the folder is not a repository. */
  projectGit: (projectId: string): Promise<GitInfoDto_Serialize | null> =>
    call(commands.projectGit(projectId)),
  /** Every file of the project, from the same walk as the summary. */
  projectFiles: (projectId: string): Promise<ProjectFileDto_Serialize[]> =>
    call(commands.projectFiles(projectId)),
  /** A text file of the project for the preview pane, at most 256 KB. */
  projectReadText: (projectId: string, relPath: string): Promise<TextPreviewDto> =>
    call(commands.projectReadText(projectId, relPath)),
  /** A picture of the project as a `data:` URL. */
  projectReadImage: (projectId: string, relPath: string): Promise<string> =>
    call(commands.projectReadImage(projectId, relPath)),
  pageLoad: async (pageId: string): Promise<PageState> => {
    const loaded = await call(commands.pageLoad(pageId));
    return { page: toPage(loaded.page), state: base64ToBytes(loaded.state) };
  },
  pageClose: (pageId: string): Promise<void> =>
    call(commands.pageClose(pageId)).then(() => undefined),
  appCloseReady: (saved: boolean): Promise<void> =>
    call(commands.appCloseReady(saved)).then(() => undefined),
  pageAppendUpdate: (pageId: string, update: Uint8Array): Promise<void> =>
    call(commands.pageAppendUpdate(pageId, bytesToBase64(update))).then(() => undefined),
  /** The Inbox page, created on first use, and its waiting count. */
  inboxStatus: async (): Promise<InboxStatus> => {
    const status = await call(commands.inboxStatus());
    return { pageId: status.page_id, count: status.count ?? 0 };
  },
  /** Notes waiting in the Inbox, oldest first. */
  inboxList: async (): Promise<InboxNote[]> =>
    (await call(commands.inboxList())).map((note: InboxNoteDto_Serialize) => ({
      page: toPage(note.page),
      originApp: note.origin_app,
    })),
  /** File a note under a page, or at the top level with null. */
  inboxKeep: (pageId: string, parentId: string | null): Promise<void> =>
    call(commands.inboxKeep(pageId, parentId)).then(done),
  /** Send a waiting note to the trash. */
  inboxDiscard: (pageId: string): Promise<void> =>
    call(commands.inboxDiscard(pageId)).then(done),
  /** Pages written by an app, keyed by page id, for the "from <app>" badge. */
  inboxOrigins: async (): Promise<Record<string, string>> => {
    const origins = await call(commands.inboxOrigins());
    return Object.fromEntries(origins.map((origin) => [origin.page_id, origin.app]));
  },
  /** Suggested edits waiting for review, with the page's current Markdown. */
  inboxSuggestions: async (): Promise<InboxSuggestion[]> =>
    (await call(commands.inboxSuggestions())).map((suggestion) => ({
      id: suggestion.id,
      targetPageId: suggestion.target_page_id,
      targetTitle: suggestion.target_title,
      originApp: suggestion.origin_app,
      proposal: suggestion.proposal,
      base: suggestion.base,
      createdAt: suggestion.created_at ?? 0,
      pageChanged: suggestion.page_changed,
    })),
  /** Apply a proposal; with `force` it wins over a page that changed. */
  inboxAcceptSuggestion: async (
    suggestionId: string,
    force: boolean,
  ): Promise<{ applied: boolean; pageChanged: boolean }> => {
    const outcome = await call(commands.inboxAcceptSuggestion(suggestionId, force));
    return { applied: outcome.applied, pageChanged: outcome.page_changed };
  },
  /** Drop a proposal without touching the page. */
  inboxRejectSuggestion: (suggestionId: string): Promise<void> =>
    call(commands.inboxRejectSuggestion(suggestionId)).then(done),
};
