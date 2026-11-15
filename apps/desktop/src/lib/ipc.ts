/**
 * The only module that talks to the Tauri backend. It wraps the generated
 * bindings (bindings.ts, produced by tauri-specta), turns rejections into
 * `IpcCallError`s with a stable `code`, and converts base64 to bytes.
 */
import {
  commands,
  type ConnectorInfoDto,
  type ConnectorStatusDto_Serialize,
  type SignInStatusDto_Serialize,
  type ErrorCode,
  type EventDto_Serialize,
  type InboxStatusDto_Serialize,
  type InboxSyncDto,
  type IpcError,
  type MessageDto_Serialize,
  type NotificationDto_Serialize,
  type PageDto_Serialize,
  type SourceDto_Serialize,
  type SyncDto,
  type VaultStatus,
} from "./bindings";
import { listen } from "@tauri-apps/api/event";
import { base64ToBytes, bytesToBase64 } from "./base64";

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

export interface PageState {
  page: Page;
  /** Full Yjs state as a v1 update. */
  state: Uint8Array;
}

export interface OrganizerSource {
  id: string;
  name: string;
  status: "idle" | "syncing" | "ready" | "error" | "needs_auth" | string;
  statusMessage: string | null;
  lastSyncAt: number | null;
  lastOkAt: number | null;
}

export interface OrganizerEvent {
  id: string;
  title: string;
  allDay: boolean;
  /** RFC 3339 for timed events, `YYYY-MM-DD` for all-day events. */
  start: string;
  end: string | null;
  startDate: string;
  kind: "class" | "exam" | "deadline" | "other" | string;
  cancelled: boolean;
  location: string | null;
  description: string | null;
  url: string | null;
}

export interface ConnectorStatus {
  available: boolean;
  configured: boolean;
  hasSession: boolean;
  running: boolean;
  message: string | null;
}

export interface ConnectorInfo {
  id: string;
  name: string;
  available: boolean;
}

export interface SignInStatus {
  state: "idle" | "launching" | "waiting" | "ready" | "finishing" | "closed" | "failed" | string;
  gmail: boolean;
  classroom: boolean;
  message: string | null;
}

export interface SyncResult {
  events: number;
  coveredFrom: string;
  coveredTo: string;
  syncedAt: number;
}

export interface InboxStatus {
  status: "idle" | "syncing" | "ready" | "error" | "needs_auth" | string;
  statusMessage: string | null;
  lastSyncAt: number | null;
  lastOkAt: number | null;
  unreadNotifications: number;
  unreadMessages: number;
}

export interface InboxNotification {
  id: string;
  sourceId: string;
  sourceName: string;
  title: string;
  body: string | null;
  url: string | null;
  postedAt: string;
  seen: boolean;
}

export interface InboxMessage {
  id: string;
  sourceId: string;
  sourceName: string;
  threadId: string;
  sender: string | null;
  subject: string | null;
  body: string | null;
  sentAt: string;
  url: string | null;
  unread: boolean;
  hasAttachments: boolean;
}

export interface InboxSyncResult {
  notifications: number;
  messages: number;
  syncedAt: number;
}

export interface InboxNewEvent {
  source: string;
  count: number;
}

/** Subscribe to backend inbox changes. Returns the unsubscribe function. */
export function onInboxChanged(handler: () => void): Promise<() => void> {
  return listen("inbox://changed", handler);
}

/** New unread mail reported by a source. Returns the unsubscribe function. */
export function onInboxNew(handler: (event: InboxNewEvent) => void): Promise<() => void> {
  return listen<InboxNewEvent>("inbox://new", (event) => handler(event.payload));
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
  };
}

function toSource(dto: SourceDto_Serialize): OrganizerSource {
  return {
    id: dto.id,
    name: dto.name,
    status: dto.status,
    statusMessage: dto.status_message,
    lastSyncAt: dto.last_sync_at,
    lastOkAt: dto.last_ok_at,
  };
}

function toEvent(dto: EventDto_Serialize): OrganizerEvent {
  return {
    id: dto.id,
    title: dto.title,
    allDay: dto.all_day,
    start: dto.start,
    end: dto.end,
    startDate: dto.start_date,
    kind: dto.kind,
    cancelled: dto.cancelled,
    location: dto.location,
    description: dto.description,
    url: dto.url,
  };
}

function toConnectorStatus(dto: ConnectorStatusDto_Serialize): ConnectorStatus {
  return {
    available: dto.available,
    configured: dto.configured,
    hasSession: dto.has_session,
    running: dto.running,
    message: dto.message,
  };
}

function toConnectorInfo(dto: ConnectorInfoDto): ConnectorInfo {
  return { id: dto.id, name: dto.name, available: dto.available };
}

function toSignInStatus(dto: SignInStatusDto_Serialize): SignInStatus {
  return {
    state: dto.state,
    gmail: dto.gmail,
    classroom: dto.classroom,
    message: dto.message,
  };
}

function toSync(dto: SyncDto): SyncResult {
  return {
    events: dto.events ?? 0,
    coveredFrom: dto.covered_from,
    coveredTo: dto.covered_to,
    syncedAt: dto.synced_at ?? 0,
  };
}

function toInboxStatus(dto: InboxStatusDto_Serialize): InboxStatus {
  return {
    status: dto.status,
    statusMessage: dto.status_message,
    lastSyncAt: dto.last_sync_at,
    lastOkAt: dto.last_ok_at,
    unreadNotifications: dto.unread_notifications ?? 0,
    unreadMessages: dto.unread_messages ?? 0,
  };
}

function toNotification(dto: NotificationDto_Serialize): InboxNotification {
  return {
    id: dto.id,
    sourceId: dto.source_id,
    sourceName: dto.source_name,
    title: dto.title,
    body: dto.body,
    url: dto.url,
    postedAt: dto.posted_at,
    seen: dto.seen,
  };
}

function toMessage(dto: MessageDto_Serialize): InboxMessage {
  return {
    id: dto.id,
    sourceId: dto.source_id,
    sourceName: dto.source_name,
    threadId: dto.thread_id,
    sender: dto.sender,
    subject: dto.subject,
    body: dto.body,
    sentAt: dto.sent_at,
    url: dto.url,
    unread: dto.unread,
    hasAttachments: dto.has_attachments,
  };
}

function toInboxSync(dto: InboxSyncDto): InboxSyncResult {
  return {
    notifications: dto.notifications ?? 0,
    messages: dto.messages ?? 0,
    syncedAt: dto.synced_at ?? 0,
  };
}

function toBackup(dto: { name: string; created_at: number | null; size_bytes: number | null }): Backup {
  return { name: dto.name, createdAt: dto.created_at ?? 0, sizeBytes: dto.size_bytes ?? 0 };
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
  pageCreate: async (title: string, projectId: string | null = null): Promise<Page> =>
    toPage(await call(commands.pageCreate(title, projectId))),
  pageRename: (pageId: string, title: string): Promise<void> =>
    call(commands.pageRename(pageId, title)).then(done),
  pageSetPinned: (pageId: string, pinned: boolean): Promise<void> =>
    call(commands.pageSetPinned(pageId, pinned)).then(done),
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
  organizerSource: async (): Promise<OrganizerSource | null> => {
    const dto = await call(commands.organizerSource());
    return dto ? toSource(dto) : null;
  },
  organizerEvents: async (from: string, to: string): Promise<OrganizerEvent[]> =>
    (await call(commands.organizerEvents(from, to))).map(toEvent),
  organizerSyncNow: async (): Promise<SyncResult> => toSync(await call(commands.organizerSyncNow())),
  organizerOpenUrl: (url: string): Promise<void> =>
    call(commands.organizerOpenUrl(url)).then(done),
  connectorsList: async (): Promise<ConnectorInfo[]> =>
    (await call(commands.connectorsList())).map(toConnectorInfo),
  connectorStatus: async (connectorId: string): Promise<ConnectorStatus> =>
    toConnectorStatus(await call(commands.connectorStatus(connectorId))),
  connectorSignInStart: async (connectorId: string): Promise<SignInStatus> =>
    toSignInStatus(await call(commands.connectorSignInStart(connectorId))),
  connectorSignInStatus: async (connectorId: string): Promise<SignInStatus> =>
    toSignInStatus(await call(commands.connectorSignInStatus(connectorId))),
  connectorSignInFinish: async (connectorId: string): Promise<SignInStatus> =>
    toSignInStatus(await call(commands.connectorSignInFinish(connectorId))),
  connectorSignInCancel: async (connectorId: string): Promise<SignInStatus> =>
    toSignInStatus(await call(commands.connectorSignInCancel(connectorId))),
  vklassStatus: async (): Promise<ConnectorStatus> =>
    toConnectorStatus(await call(commands.vklassStatus())),
  vklassSetCredentials: async (username: string, password: string): Promise<ConnectorStatus> =>
    toConnectorStatus(await call(commands.vklassSetCredentials(username, password))),
  vklassSignOut: async (removeCredentials: boolean): Promise<ConnectorStatus> =>
    toConnectorStatus(await call(commands.vklassSignOut(removeCredentials))),
  inboxStatus: async (sourceId: string | null = null): Promise<InboxStatus> =>
    toInboxStatus(await call(commands.inboxStatus(sourceId))),
  inboxUnreadTotal: async (): Promise<number> =>
    (await call(commands.inboxUnreadTotal())) ?? 0,
  inboxNotifications: async (sourceId: string | null = null): Promise<InboxNotification[]> =>
    (await call(commands.inboxNotifications(sourceId))).map(toNotification),
  inboxMessages: async (sourceId: string | null = null): Promise<InboxMessage[]> =>
    (await call(commands.inboxMessages(sourceId))).map(toMessage),
  inboxSyncSource: async (sourceId: string): Promise<InboxSyncResult> =>
    toInboxSync(await call(commands.inboxSyncSource(sourceId))),
  inboxSyncNow: async (): Promise<InboxSyncResult> =>
    toInboxSync(await call(commands.inboxSyncNow())),
  inboxMarkNotificationSeen: (id: string): Promise<void> =>
    call(commands.inboxMarkNotificationSeen(id)).then(done),
  inboxMarkMessageSeen: (id: string): Promise<void> =>
    call(commands.inboxMarkMessageSeen(id)).then(done),
  inboxMarkAllSeen: (): Promise<void> => call(commands.inboxMarkAllSeen()).then(done),
  connectorCall: (connectorId: string, tool: string, args: string): Promise<string> =>
    call(commands.connectorCall(connectorId, tool, args)),
};
