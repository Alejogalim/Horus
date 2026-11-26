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
  type CollectionDto_Serialize,
  type FieldDto_Serialize,
  type EntryDto,
  type CollectionViewDto,
  type RelationDto,
  type CsvPreviewDto,
  type CsvImportSummaryDto,
  type FieldOptionsDto_Serialize,
  type SemanticHitDto_Serialize,
  type SemanticStatusDto,
  type ProjectNoteDto_Serialize,
  type TourStepDto_Serialize,
  type TourDto_Serialize,
  type PendingTourDto_Serialize,
  type ProjectContentDto_Serialize,
  type ActivityDto,
  type AppSummaryDto,
  type KeyDto_Serialize,
  type KeyDraftDto_Deserialize,
  type BreachResultDto,
  type DocumentDto_Serialize,
  type DocumentFolderDto_Serialize,
  type DocumentVersionDto,
  type DocumentHitDto_Serialize,
  type DocumentSemanticHitDto_Serialize,
  type SessionDto,
  type HardeningStatusDto_Serialize,
  type BackupStatusDto_Serialize,
  type PassphraseStrengthDto_Serialize,
} from "./bindings";
import type {
  ChangeDto_Serialize,
  ConnectorInfoDto,
  ConnectorRequirementsDto_Serialize,
  ConnectorStatusDto_Serialize,
  EventDto_Serialize,
  MailStatusDto_Serialize,
  MailSyncDto,
  MessageDto_Serialize,
  NotificationDto_Serialize,
  SignInStatusDto_Serialize,
  SourceDto_Serialize,
  SyncDto,
  VisibleEventDto_Serialize,
} from "./bindings";
import { listen } from "@tauri-apps/api/event";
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
  /** An emoji, or `icon:<name>` for one of the app's icons. */
  icon: string | null;
  /** Fractional index among the page's siblings. */
  position: string;
  /** Set when the page is an entry of a collection. */
  collectionId: string | null;
}

/** One `#tag` and how many pages carry it. */
export interface TagSummary {
  tag: string;
  pages: number;
}

/** A built-in template or one saved in this vault. */
export interface TemplateSummary {
  id: string;
  name: string;
  builtin: boolean;
  /** How many pages one copy makes. */
  pages: number;
}

/** The types a collection field can hold. */
export type FieldType =
  | "text"
  | "number"
  | "date"
  | "checkbox"
  | "select"
  | "multi_select"
  | "link"
  | "url";

export interface Choice {
  id: string;
  name: string;
  color: string;
}

export interface FieldOptions {
  choices: Choice[];
  include_time: boolean;
}

export interface Collection {
  id: string;
  name: string;
  icon: string | null;
  description: string | null;
  builtIn: string | null;
  private: boolean;
  createdAt: number;
  updatedAt: number;
  fieldCount: number;
  entryCount: number;
}

export interface CollectionField {
  id: string;
  collectionId: string;
  name: string;
  type: FieldType;
  position: number;
  options: FieldOptions;
  linkCollectionId: string | null;
}

export interface Relation {
  fieldId: string;
  fieldName: string;
  collectionId: string;
  entryId: string;
  title: string;
}

export interface CollectionEntry {
  id: string;
  collectionId: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  /** Typed values keyed by field id. */
  values: Record<string, unknown>;
  linkedFrom: Relation[];
}

/** A filter condition, in the same JSON shape the door documents. */
export interface FilterCondition {
  field_id?: string | null;
  op: string;
  value?: unknown;
}

export interface Filter {
  match: "and" | "or";
  conditions: FilterCondition[];
}

export interface SortKey {
  field_id?: string | null;
  direction: "asc" | "desc";
}

export interface ViewOptions {
  filter?: Filter | null;
  sort: SortKey[];
  kind: "table" | "board";
  group_field_id?: string | null;
}

export interface CollectionView {
  id: string;
  collectionId: string;
  name: string;
  position: number;
  options: ViewOptions;
}

export interface CsvPreview {
  token: string;
  fileName: string;
  delimiter: string;
  hasHeader: boolean;
  headers: string[];
  rows: string[][];
  totalRows: number;
  errors: string[];
  suggestedName: string;
}

/** One CSV column's destination. `new` creates a field with a guessed type. */
export interface CsvColumnMapping {
  column: number;
  target: "skip" | "title" | "existing" | "new";
  field_id?: string;
  name?: string;
  field_type?: string;
}

export interface CsvImportSummary {
  collectionId: string;
  collectionName: string;
  entriesCreated: number;
  fieldsCreated: number;
  skippedCells: number;
}

/** A key without its secret. The list, the detail and search return only this. */
export interface KeyItem {
  id: string;
  name: string;
  kind: KeyKind;
  username: string | null;
  url: string | null;
  notes: string | null;
  /** The future "used by <source>" marker. */
  usedBy: string | null;
  createdAt: number;
  updatedAt: number;
  /** Set while the key is in the Keys trash. */
  deletedAt: number | null;
  /** The last breach answer, if the owner ever asked for one. */
  breachCount: number | null;
  breachCheckedAt: number | null;
}

export type KeyKind = "password" | "api_key" | "note";

/** The editable fields of a key. The secret travels separately. */
export interface KeyDraft {
  name: string;
  kind: KeyKind;
  username: string | null;
  url: string | null;
  notes: string | null;
  usedBy: string | null;
}

/** What the leak check found. A count and a time; never a hash. */
export interface BreachResult {
  count: number;
  checkedAt: number;
}

/** One file stored encrypted in Documents. Never carries a path. */
export interface DocumentItem {
  id: string;
  name: string;
  /** pdf, docx, odt, xlsx, ods, pptx, odp, image or other. */
  kind: string;
  mime: string;
  size: number;
  currentVersion: number;
  folderId: string | null;
  private: boolean;
  createdAt: number;
  updatedAt: number;
  deletedAt: number | null;
  tags: string[];
  /** pdf, html, table, image, markdown or none. */
  preview: "pdf" | "html" | "table" | "image" | "markdown" | "none";
  opensExternally: boolean;
}

export interface DocumentFolder {
  id: string;
  name: string;
  parentId: string | null;
  position: string;
  createdAt: number;
  updatedAt: number;
}

export interface DocumentVersion {
  id: string;
  number: number;
  size: number;
  sha256: string;
  createdAt: number;
  source: "import" | "external_edit" | "restore";
}

export interface DocumentHit {
  document: DocumentItem;
  /** Matched words sit between U+0002 and U+0003. */
  snippet: string;
}

export interface DocumentSemanticHit {
  document: DocumentItem;
  snippet: string;
  score: number;
}

export interface DocumentPreviewBytes {
  mime: string;
  /** Base64 of the decrypted bytes. */
  data: string;
}

export interface DocumentTableSheet {
  name: string;
  rows: string[][];
  totalRows: number;
  totalColumns: number;
  truncated: boolean;
}

export interface DocumentTablePreview {
  sheets: DocumentTableSheet[];
  note: string | null;
}

/** A decrypted copy open in an outside editor. */
export interface DocumentSession {
  documentId: string;
  fileName: string;
  startedAt: number;
  lastSyncedAt: number;
  /** True when the document was already being edited. */
  reused: boolean;
}

/** A paired app, as the Connected apps screen shows it. */
export interface ConnectedApp {
  id: string;
  name: string;
  /** The first characters of the token, so two apps can be told apart. */
  tokenHint: string;
  scopes: {
    sections: string[];
    tags: string[];
    subtrees: string[];
    collections: string[];
    document_folders?: string[];
  };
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

/** A page found by meaning, with its closest chunk and similarity. */
export interface SemanticHit {
  page: Page;
  snippet: string;
  /** Cosine similarity, best first. */
  score: number;
}

/** The local model and how much of the vault is embedded. */
export interface SemanticStatus {
  model: string;
  /** Size of the download, shown before it is fetched. */
  modelBytes: number;
  downloaded: boolean;
  ready: boolean;
  /** Bytes the model has on disk right now; rises while it downloads. */
  diskBytes: number;
  totalPages: number;
  indexedPages: number;
  pendingPages: number;
  chunks: number;
  /** Bytes the vectors take inside the encrypted vault. */
  vectorBytes: number;
}

export interface SemanticBatch {
  /** Pages embedded by this call; zero means the index is up to date. */
  indexed: number;
  status: SemanticStatus;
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

/** A plain project note, written by the owner or an agent. */
export interface ProjectNote {
  id: string;
  projectId: string;
  title: string;
  markdown: string;
  /** The app that wrote it, when an agent did. */
  originApp: string | null;
  createdAt: number;
  updatedAt: number;
}

/** A tag on a project node: project, folder, file, note or tour. */
export interface ProjectTag {
  target: string;
  tag: string;
  originApp: string | null;
  createdAt: number;
}

/** A hand-made link between two project nodes. */
export interface ProjectLink {
  id: string;
  source: string;
  target: string;
  originApp: string | null;
  createdAt: number;
}

export interface ProjectTourStep {
  position: number;
  path: string;
  note: string;
  originApp: string | null;
  createdAt: number;
}

/** A guided tour stored as data. */
export interface ProjectTour {
  id: string;
  projectId: string;
  title: string;
  originApp: string | null;
  createdAt: number;
  updatedAt: number;
  steps: ProjectTourStep[];
}

/** A tour an agent drafted, waiting for review. */
export interface PendingTour {
  id: string;
  projectId: string;
  projectName: string;
  title: string;
  originApp: string;
  createdAt: number;
  steps: ProjectTourStep[];
}

/** What an app added or changed in a project. */
export interface ProjectActivity {
  id: string;
  projectId: string;
  appId: string;
  appName: string;
  kind: string;
  /** The graph node the app touched. */
  target: string;
  /** A short readable label: a note title, "#rust", a path. */
  label: string;
  at: number;
}

export interface ProjectAppSummary {
  appName: string;
  notes: number;
  tags: number;
  links: number;
  tourSteps: number;
}

/** Everything the Projects screens show about one project's plain data. */
export interface ProjectContent {
  notes: ProjectNote[];
  tags: ProjectTag[];
  links: ProjectLink[];
  tours: ProjectTour[];
  pendingTours: PendingTour[];
  activity: ProjectActivity[];
  apps: ProjectAppSummary[];
}

/** One graph of every project, joined by shared tags and Life mentions. */
export interface CrossGraph {
  nodes: { id: string; label: string; kind: string; open: boolean; faded: boolean; agent: boolean }[];
  edges: { source: string; target: string; kind: string }[];
}

export interface Backup {
  /** Identifies the backup when restoring it. */
  name: string;
  createdAt: number;
  sizeBytes: number;
  /** The data folder, or the chosen second folder. */
  source: "local" | "second";
}

/** One backup and whether its check has run. */
export interface BackupStatus {
  name: string;
  createdAt: number;
  sizeBytes: number;
  /** `null` while the check is still running. */
  verified: boolean | null;
  failure: string | null;
  secondFolderError: string | null;
}

/** The hardened vault's choices and the newest backup's state. */
export interface HardeningStatus {
  autoLockMinutes: number;
  lockOnSleep: boolean;
  systemLockSupported: boolean;
  systemLockAvailable: boolean;
  secondFolder: string | null;
  secondFolderError: string | null;
  newestBackup: BackupStatus | null;
  /** Whether closing the window hides it to the tray instead. Off by default. */
  closeToTray: boolean;
}

/** What the passphrase meter shows. Advice only; the minimum length is the rule. */
export interface PassphraseStrength {
  /** 1 (very weak) to 4 (strong). */
  level: number;
  label: string;
  hint: string;
  warning: string | null;
  suggestions: string[];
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
  collections: number;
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
    icon: dto.icon ?? null,
    position: dto.position,
    collectionId: dto.collection_id,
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

function toProjectNote(dto: ProjectNoteDto_Serialize): ProjectNote {
  return {
    id: dto.id,
    projectId: dto.project_id,
    title: dto.title,
    markdown: dto.markdown,
    originApp: dto.origin_app,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
  };
}

function toKey(dto: KeyDto_Serialize): KeyItem {
  return {
    id: dto.id,
    name: dto.name,
    kind: dto.kind as KeyKind,
    username: dto.username,
    url: dto.url,
    notes: dto.notes,
    usedBy: dto.used_by,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    deletedAt: dto.deleted_at,
    breachCount: dto.breach_count,
    breachCheckedAt: dto.breach_checked_at,
  };
}

function toDraftDto(draft: KeyDraft, secret: string | null): KeyDraftDto_Deserialize {
  return {
    name: draft.name,
    kind: draft.kind,
    username: draft.username,
    url: draft.url,
    secret,
    notes: draft.notes,
    used_by: draft.usedBy,
  };
}

function toDocument(dto: DocumentDto_Serialize): DocumentItem {
  return {
    id: dto.id,
    name: dto.name,
    kind: dto.kind,
    mime: dto.mime,
    size: dto.size ?? 0,
    currentVersion: dto.current_version ?? 0,
    folderId: dto.folder_id,
    private: dto.private,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    deletedAt: dto.deleted_at,
    tags: dto.tags,
    preview: dto.preview as DocumentItem["preview"],
    opensExternally: dto.opens_externally,
  };
}

function toDocumentFolder(dto: DocumentFolderDto_Serialize): DocumentFolder {
  return {
    id: dto.id,
    name: dto.name,
    parentId: dto.parent_id,
    position: dto.position,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
  };
}

function toDocumentVersion(dto: DocumentVersionDto): DocumentVersion {
  return {
    id: dto.id,
    number: dto.number ?? 0,
    size: dto.size ?? 0,
    sha256: dto.sha256,
    createdAt: dto.created_at ?? 0,
    source: dto.source as DocumentVersion["source"],
  };
}

function toDocumentSession(dto: SessionDto): DocumentSession {
  return {
    documentId: dto.document_id,
    fileName: dto.file_name,
    startedAt: dto.started_at ?? 0,
    lastSyncedAt: dto.last_synced_at ?? 0,
    reused: dto.reused,
  };
}

function toBreachResult(dto: BreachResultDto): BreachResult {
  return { count: dto.count ?? 0, checkedAt: dto.checked_at ?? 0 };
}

function toTourStep(dto: TourStepDto_Serialize): ProjectTourStep {
  return {
    position: dto.position ?? 0,
    path: dto.path,
    note: dto.note,
    originApp: dto.origin_app,
    createdAt: dto.created_at ?? 0,
  };
}

function toTour(dto: TourDto_Serialize): ProjectTour {
  return {
    id: dto.id,
    projectId: dto.project_id,
    title: dto.title,
    originApp: dto.origin_app,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    steps: dto.steps.map(toTourStep),
  };
}

function toPendingTour(dto: PendingTourDto_Serialize): PendingTour {
  return {
    id: dto.id,
    projectId: dto.project_id,
    projectName: dto.project_name,
    title: dto.title,
    originApp: dto.origin_app,
    createdAt: dto.created_at ?? 0,
    steps: dto.steps.map(toTourStep),
  };
}

function toActivity(dto: ActivityDto): ProjectActivity {
  return {
    id: dto.id,
    projectId: dto.project_id,
    appId: dto.app_id,
    appName: dto.app_name,
    kind: dto.kind,
    target: dto.target,
    label: dto.label,
    at: dto.at ?? 0,
  };
}

function toAppSummary(dto: AppSummaryDto): ProjectAppSummary {
  return {
    appName: dto.app_name,
    notes: dto.notes ?? 0,
    tags: dto.tags ?? 0,
    links: dto.links ?? 0,
    tourSteps: dto.tour_steps ?? 0,
  };
}

function toProjectContent(dto: ProjectContentDto_Serialize): ProjectContent {
  return {
    notes: dto.notes.map(toProjectNote),
    tags: dto.tags.map((tag) => ({
      target: tag.target,
      tag: tag.tag,
      originApp: tag.origin_app,
      createdAt: tag.created_at ?? 0,
    })),
    links: dto.links.map((link) => ({
      id: link.id,
      source: link.source,
      target: link.target,
      originApp: link.origin_app,
      createdAt: link.created_at ?? 0,
    })),
    tours: dto.tours.map(toTour),
    pendingTours: dto.pending_tours.map(toPendingTour),
    activity: dto.activity.map(toActivity),
    apps: dto.apps.map(toAppSummary),
  };
}

function toBackup(dto: {
  name: string;
  created_at: number | null;
  size_bytes: number | null;
  source: string;
}): Backup {
  return {
    name: dto.name,
    createdAt: dto.created_at ?? 0,
    sizeBytes: dto.size_bytes ?? 0,
    source: dto.source === "second" ? "second" : "local",
  };
}

function toBackupStatus(dto: BackupStatusDto_Serialize): BackupStatus {
  return {
    name: dto.name,
    createdAt: dto.created_at ?? 0,
    sizeBytes: dto.size_bytes ?? 0,
    verified: dto.verified ?? null,
    failure: dto.failure ?? null,
    secondFolderError: dto.second_folder_error ?? null,
  };
}

function toHardeningStatus(dto: HardeningStatusDto_Serialize): HardeningStatus {
  return {
    autoLockMinutes: dto.auto_lock_minutes,
    lockOnSleep: dto.lock_on_sleep,
    systemLockSupported: dto.system_lock_supported,
    systemLockAvailable: dto.system_lock_available,
    secondFolder: dto.second_folder ?? null,
    secondFolderError: dto.second_folder_error ?? null,
    newestBackup: dto.newest_backup ? toBackupStatus(dto.newest_backup) : null,
    closeToTray: dto.close_to_tray,
  };
}

function toPassphraseStrength(dto: PassphraseStrengthDto_Serialize): PassphraseStrength {
  return {
    level: dto.level,
    label: dto.label,
    hint: dto.hint,
    warning: dto.warning ?? null,
    suggestions: dto.suggestions,
  };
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
  return {
    pages: dto.pages,
    pictures: dto.pictures,
    collections: dto.collections,
    skipped: dto.skipped,
  };
}

function toCollection(dto: CollectionDto_Serialize): Collection {
  return {
    id: dto.id,
    name: dto.name,
    icon: dto.icon,
    description: dto.description,
    builtIn: dto.built_in,
    private: dto.private,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    fieldCount: dto.field_count ?? 0,
    entryCount: dto.entry_count ?? 0,
  };
}

function toField(dto: FieldDto_Serialize): CollectionField {
  return {
    id: dto.id,
    collectionId: dto.collection_id,
    name: dto.name,
    type: dto.type as FieldType,
    position: dto.position ?? 0,
    options: {
      choices: dto.options.choices.map((choice) => ({
        id: choice.id,
        name: choice.name,
        color: choice.color,
      })),
      include_time: dto.options.include_time,
    },
    linkCollectionId: dto.link_collection_id,
  };
}

function toRelation(dto: RelationDto): Relation {
  return {
    fieldId: dto.field_id,
    fieldName: dto.field_name,
    collectionId: dto.collection_id,
    entryId: dto.entry_id,
    title: dto.title,
  };
}

function toEntry(dto: EntryDto): CollectionEntry {
  const values: Record<string, unknown> = (() => {
    try {
      return JSON.parse(dto.values_json) as Record<string, unknown>;
    } catch {
      return {};
    }
  })();
  return {
    id: dto.id,
    collectionId: dto.collection_id,
    title: dto.title,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
    values,
    linkedFrom: dto.linked_from.map(toRelation),
  };
}

function toView(dto: CollectionViewDto): CollectionView {
  let options: ViewOptions = { sort: [], kind: "table", group_field_id: null };
  try {
    options = JSON.parse(dto.options_json) as ViewOptions;
  } catch {
    // A malformed saved view falls back to a plain table.
  }
  return {
    id: dto.id,
    collectionId: dto.collection_id,
    name: dto.name,
    position: dto.position ?? 0,
    options: {
      filter: options.filter ?? null,
      sort: options.sort ?? [],
      kind: options.kind ?? "table",
      group_field_id: options.group_field_id ?? null,
    },
  };
}

function toFieldOptions(options: FieldOptions): FieldOptionsDto_Serialize {
  return {
    choices: options.choices.map((choice) => ({
      id: choice.id,
      name: choice.name,
      color: choice.color,
    })),
    include_time: options.include_time,
  };
}

function toCsvPreview(dto: CsvPreviewDto): CsvPreview {
  return {
    token: dto.token,
    fileName: dto.file_name,
    delimiter: dto.delimiter,
    hasHeader: dto.has_header,
    headers: dto.headers,
    rows: dto.rows,
    totalRows: dto.total_rows ?? 0,
    errors: dto.errors,
    suggestedName: dto.suggested_name,
  };
}

function toCsvImportSummary(dto: CsvImportSummaryDto): CsvImportSummary {
  return {
    collectionId: dto.collection_id,
    collectionName: dto.collection_name,
    entriesCreated: dto.entries_created ?? 0,
    fieldsCreated: dto.fields_created ?? 0,
    skippedCells: dto.skipped_cells ?? 0,
  };
}

function toSemanticStatus(dto: SemanticStatusDto): SemanticStatus {
  return {
    model: dto.model,
    modelBytes: dto.model_bytes ?? 0,
    downloaded: dto.downloaded,
    ready: dto.ready,
    diskBytes: dto.disk_bytes ?? 0,
    totalPages: dto.total_pages ?? 0,
    indexedPages: dto.indexed_pages ?? 0,
    pendingPages: dto.pending_pages ?? 0,
    chunks: dto.chunks ?? 0,
    vectorBytes: dto.vector_bytes ?? 0,
  };
}

function toSemanticHit(dto: SemanticHitDto_Serialize): SemanticHit {
  return { page: toPage(dto.page), snippet: dto.snippet, score: dto.score ?? 0 };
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

/**
 * Run `listener` whenever the door writes to a project, so an open Projects
 * screen redraws without a reload. Returns an unsubscribe function.
 */
export function onProjectsChanged(listener: () => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen("horus-projects-changed", () => listener()).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/** Fires when a backup's copy or check moved on. Returns an unsubscribe. */
export function onBackupChanged(listener: () => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen("horus-backup-changed", () => listener()).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/**
 * Fires when an automatic lock (idle, sleep or screen lock) wants the page to
 * finish its saves first. Answer with `lockSaveDone`; Rust waits at most 1.5 s.
 */
export function onLockPending(listener: () => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen("horus-lock-pending", () => listener()).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/**
 * Fires when the vault locked itself (sleep, screen lock or idle). The window
 * must go back to the unlock screen, discarding every decrypted value.
 */
export function onVaultLocked(listener: () => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen("horus-vault-locked", () => listener()).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/** Fires when a document, folder or version changed. Returns an unsubscribe. */
export function onDocumentsChanged(listener: () => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen("horus-documents-changed", () => listener()).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/** Fires when an editor's temporary copy disappeared without a replacement. */
export function onDocumentFileGone(listener: (documentId: string) => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen<string>("horus-document-file-gone", (event) => listener(event.payload)).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}


export interface OrganizerSource {
  id: string;
  name: string;
  status: "idle" | "syncing" | "ready" | "error" | "needs_auth" | string;
  statusMessage: string | null;
  lastSyncAt: number | null;
  lastOkAt: number | null;
  /** While true, nothing from this source reaches a paired app. */
  hiddenFromApps: boolean;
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
  /** The source's display name; "" when the command doesn't share it. */
  source?: string;
}

/** One row of the Organizer's "What changed" list. */
export interface OrganizerChange {
  kind: "added" | "removed" | "moved" | "bulk" | string;
  externalId: string | null;
  title: string | null;
  from: string | null;
  to: string | null;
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

/** One thing a connector needs before it can run, and how to fix it. */
export interface ConnectorRequirementItem {
  id: string;
  label: string;
  ok: boolean;
  problem: string | null;
  fix: string | null;
}

/** The setup checklist for one connector. */
export interface ConnectorRequirements {
  id: string;
  name: string;
  ok: boolean;
  items: ConnectorRequirementItem[];
}

/** One line of connector install progress. */
export interface ConnectorInstallProgress {
  name: string;
  /** One of `python`, `environment`, `packages`, `browser`. */
  step: string;
  /** Null when the step starts; otherwise one line of its output. */
  line: string | null;
}

/** The end of an install; `error` carries the failing step and the tail. */
export interface ConnectorInstallDone {
  name: string;
  done: boolean;
  error: string | null;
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

export interface MailStatus {
  status: "idle" | "syncing" | "ready" | "error" | "needs_auth" | string;
  statusMessage: string | null;
  lastSyncAt: number | null;
  lastOkAt: number | null;
  unreadNotifications: number;
  unreadMessages: number;
}

export interface MailNotification {
  id: string;
  sourceId: string;
  sourceName: string;
  title: string;
  body: string | null;
  url: string | null;
  postedAt: string;
  seen: boolean;
}

export interface MailMessage {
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

export interface MailSyncResult {
  notifications: number;
  messages: number;
  syncedAt: number;
}

export interface InboxNewEvent {
  source: string;
  count: number;
}

/** Subscribe to backend mail changes. Returns the unsubscribe function. */
export function onInboxChanged(handler: () => void): Promise<() => void> {
  return listen("inbox://changed", handler);
}

/** New unread mail reported by a source. Returns the unsubscribe function. */
export function onInboxNew(handler: (event: InboxNewEvent) => void): Promise<() => void> {
  return listen<InboxNewEvent>("inbox://new", (event) => handler(event.payload));
}

/** One schedule reminder or the on-start change summary, from the Rust loop. */
export interface ReminderDueEvent {
  /** The event's title, or the summary line that starts with "While you were away". */
  title: string;
  /** `class-soon`, `day-before`, `hour-before`, or `changes` for the summary. */
  kind: string;
}

/** A reminder or change summary came due. Returns the unsubscribe function. */
export function onReminderDue(handler: (event: ReminderDueEvent) => void): Promise<() => void> {
  return listen<ReminderDueEvent>("reminder://due", (event) => handler(event.payload));
}


/** One connector install's output line. Returns the unsubscribe function. */
export function onConnectorInstallProgress(
  handler: (event: ConnectorInstallProgress) => void,
): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen<ConnectorInstallProgress>("connector-install-progress", (event) =>
    handler(event.payload),
  ).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

/** The end of one connector install. Returns the unsubscribe function. */
export function onConnectorInstallDone(
  handler: (event: ConnectorInstallDone) => void,
): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen<ConnectorInstallDone>("connector-install-done", (event) =>
    handler(event.payload),
  ).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return () => {
    cancelled = true;
    stop?.();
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
    hiddenFromApps: dto.hidden_from_apps,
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
    source: "",
  };
}

function toVisibleEvent(dto: VisibleEventDto_Serialize): OrganizerEvent {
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
    url: null,
    source: dto.source,
  };
}

function toChange(dto: ChangeDto_Serialize): OrganizerChange {
  return {
    kind: dto.kind,
    externalId: dto.external_id,
    title: dto.title,
    from: dto.from,
    to: dto.to,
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

function toConnectorRequirements(dto: ConnectorRequirementsDto_Serialize): ConnectorRequirements {
  return {
    id: dto.id,
    name: dto.name,
    ok: dto.ok,
    items: dto.items.map((item) => ({
      id: item.id,
      label: item.label,
      ok: item.ok,
      problem: item.problem ?? null,
      fix: item.fix ?? null,
    })),
  };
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

function toMailStatus(dto: MailStatusDto_Serialize): MailStatus {
  return {
    status: dto.status,
    statusMessage: dto.status_message,
    lastSyncAt: dto.last_sync_at,
    lastOkAt: dto.last_ok_at,
    unreadNotifications: dto.unread_notifications ?? 0,
    unreadMessages: dto.unread_messages ?? 0,
  };
}

function toNotification(dto: NotificationDto_Serialize): MailNotification {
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

function toMailMessage(dto: MessageDto_Serialize): MailMessage {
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

function toMailSync(dto: MailSyncDto): MailSyncResult {
  return {
    notifications: dto.notifications ?? 0,
    messages: dto.messages ?? 0,
    syncedAt: dto.synced_at ?? 0,
  };
}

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
  /** Restores the copy the person picked, from the data folder or the second one. */
  backupRestore: (name: string, source: Backup["source"]): Promise<void> =>
    call(commands.backupRestore(name, source)).then(done),
  hardeningStatus: async (): Promise<HardeningStatus> =>
    toHardeningStatus(await call(commands.hardeningStatus())),
  hardeningSetAutoLock: async (minutes: number): Promise<HardeningStatus> =>
    toHardeningStatus(await call(commands.hardeningSetAutoLock(minutes))),
  hardeningSetLockOnSleep: async (enabled: boolean): Promise<HardeningStatus> =>
    toHardeningStatus(await call(commands.hardeningSetLockOnSleep(enabled))),
  hardeningSetCloseToTray: async (enabled: boolean): Promise<HardeningStatus> =>
    toHardeningStatus(await call(commands.hardeningSetCloseToTray(enabled))),
  hardeningActivityPing: (): Promise<void> => call(commands.hardeningActivityPing()).then(done),
  /** Whether browser connectors are switched on. Off until the owner turns it on. */
  experimentalGet: (): Promise<boolean> => call(commands.experimentalGet()),
  experimentalSet: (enabled: boolean): Promise<void> =>
    call(commands.experimentalSet(enabled)).then(done),
  /** Answers an automatic lock's save request. It never locks by itself. */
  lockSaveDone: (): Promise<void> => call(commands.lockSaveDone()).then(done),
  /** Opens the system folder dialog. Null when it was cancelled. */
  backupSecondFolderPick: async (): Promise<HardeningStatus | null> => {
    const status = await call(commands.backupSecondFolderPick());
    return status ? toHardeningStatus(status) : null;
  },
  backupSecondFolderClear: async (): Promise<HardeningStatus> =>
    toHardeningStatus(await call(commands.backupSecondFolderClear())),
  /** Advice only; the passphrase is sent once and never kept. */
  passphraseStrength: async (passphrase: string): Promise<PassphraseStrength> =>
    toPassphraseStrength(await call(commands.passphraseStrength(passphrase))),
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
  /** Places a page before `beforeId` (or last) inside `parentId`. */
  pageMoveOrdered: (
    pageId: string,
    parentId: string | null,
    beforeId: string | null,
  ): Promise<void> =>
    call(commands.pageMoveOrdered(pageId, parentId, beforeId)).then(done),
  /** Sets a page's emoji or `icon:<name>`, or clears it with null. */
  pageSetIcon: (pageId: string, icon: string | null): Promise<void> =>
    call(commands.pageSetIcon(pageId, icon)).then(done),
  /** Today's Journal entry, created the first time. `date` is `YYYY-MM-DD`. */
  dailyNote: async (date: string): Promise<Page> =>
    toPage(await call(commands.dailyNote(date))),
  /** A note into the Inbox with the origin "Quick capture". */
  quickCapture: async (text: string): Promise<Page> =>
    toPage(await call(commands.quickCapture(text))),
  /** Every tag in the vault, with its page count. */
  tagList: (): Promise<TagSummary[]> => call(commands.tagList()),
  /** The pages that carry one tag. */
  tagPages: async (tag: string): Promise<Page[]> =>
    (await call(commands.tagPages(tag))).map(toPage),
  templateList: (): Promise<TemplateSummary[]> => call(commands.templateList()),
  templateSave: (pageId: string, name: string): Promise<TemplateSummary> =>
    call(commands.templateSave(pageId, name)),
  templateCreate: async (
    templateId: string,
    parentId: string | null = null,
  ): Promise<Page> => toPage(await call(commands.templateCreate(templateId, parentId))),
  templateDelete: (templateId: string): Promise<void> =>
    call(commands.templateDelete(templateId)).then(done),
  search: async (query: string): Promise<SearchHit[]> =>
    (await call(commands.search(query))).map((hit) => ({
      page: toPage(hit.page),
      snippet: toSnippet(hit.snippet),
    })),
  /** The local model and index status; safe before the model is downloaded. */
  semanticStatus: async (): Promise<SemanticStatus> =>
    toSemanticStatus(await call(commands.semanticStatus())),
  /** Loads a model that is already on disk. Never downloads. */
  semanticPrepare: async (): Promise<SemanticStatus> =>
    toSemanticStatus(await call(commands.semanticPrepare())),
  /** Downloads and loads the model. Only from an explicit click. */
  semanticDownloadModel: async (): Promise<SemanticStatus> =>
    toSemanticStatus(await call(commands.semanticDownloadModel())),
  /** Embeds the next batch of stale pages; repeat while `pendingPages` > 0. */
  semanticRefreshBatch: async (): Promise<SemanticBatch> => {
    const batch = await call(commands.semanticRefreshBatch());
    return { indexed: batch.indexed ?? 0, status: toSemanticStatus(batch.status) };
  },
  /** Pages closest in meaning. Empty while the model is not set up. */
  semanticSearch: async (query: string, limit = 10): Promise<SemanticHit[]> =>
    (await call(commands.semanticSearch(query, limit))).map(toSemanticHit),
  /** Forgets the vectors; the next refresh rebuilds them. */
  semanticRebuild: async (): Promise<SemanticStatus> =>
    toSemanticStatus(await call(commands.semanticRebuild())),
  pageBacklinks: async (pageId: string): Promise<Page[]> =>
    (await call(commands.pageBacklinks(pageId))).map(toPage),
  /** Pages whose text links to a schedule event. */
  eventBacklinks: async (eventId: string): Promise<Page[]> =>
    (await call(commands.eventBacklinks(eventId))).map(toPage),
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
  collectionList: async (): Promise<Collection[]> =>
    (await call(commands.collectionList())).map(toCollection),
  collectionCreate: async (
    name: string,
    icon: string | null,
    description: string | null,
    isPrivate: boolean,
  ): Promise<Collection> =>
    toCollection(await call(commands.collectionCreate(name, icon, description, isPrivate))),
  collectionUpdate: async (
    collectionId: string,
    name: string,
    icon: string | null,
    description: string | null,
    isPrivate: boolean,
  ): Promise<Collection> =>
    toCollection(
      await call(commands.collectionUpdate(collectionId, name, icon, description, isPrivate)),
    ),
  collectionDelete: (collectionId: string, confirmed: boolean): Promise<void> =>
    call(commands.collectionDelete(collectionId, confirmed)).then(done),
  collectionFieldList: async (collectionId: string): Promise<CollectionField[]> =>
    (await call(commands.collectionFieldList(collectionId))).map(toField),
  collectionFieldCreate: async (
    collectionId: string,
    name: string,
    fieldType: FieldType,
    options: FieldOptions,
    linkCollectionId: string | null,
  ): Promise<CollectionField> =>
    toField(
      await call(
        commands.collectionFieldCreate(
          collectionId,
          name,
          fieldType,
          toFieldOptions(options),
          linkCollectionId,
        ),
      ),
    ),
  collectionFieldUpdate: async (
    fieldId: string,
    name: string,
    options: FieldOptions,
    linkCollectionId: string | null,
  ): Promise<CollectionField> =>
    toField(
      await call(
        commands.collectionFieldUpdate(fieldId, name, toFieldOptions(options), linkCollectionId),
      ),
    ),
  collectionFieldReorder: (collectionId: string, fieldIds: string[]): Promise<void> =>
    call(commands.collectionFieldReorder(collectionId, fieldIds)).then(done),
  collectionFieldDelete: (fieldId: string): Promise<void> =>
    call(commands.collectionFieldDelete(fieldId)).then(done),
  collectionEntryCreate: async (collectionId: string, title: string): Promise<CollectionEntry> =>
    toEntry(await call(commands.collectionEntryCreate(collectionId, title))),
  collectionEntryList: async (
    collectionId: string,
    viewId: string | null,
    filter: Filter | null,
    sort: SortKey[],
  ): Promise<CollectionEntry[]> =>
    (
      await call(
        commands.collectionEntryList(
          collectionId,
          viewId,
          filter ? JSON.stringify(filter) : null,
          sort.length > 0 ? JSON.stringify(sort) : null,
        ),
      )
    ).map(toEntry),
  collectionEntryGet: async (entryId: string): Promise<CollectionEntry> =>
    toEntry(await call(commands.collectionEntryGet(entryId))),
  collectionEntrySetValue: (entryId: string, fieldId: string, value: unknown): Promise<void> =>
    call(commands.collectionEntrySetValue(entryId, fieldId, JSON.stringify(value))).then(done),
  collectionEntrySetValues: (
    entryId: string,
    values: Record<string, unknown>,
  ): Promise<void> =>
    call(commands.collectionEntrySetValues(entryId, JSON.stringify(values))).then(done),
  collectionEntryDelete: (entryId: string): Promise<void> =>
    call(commands.collectionEntryDelete(entryId)).then(done),
  collectionRelations: async (entryId: string): Promise<Relation[]> =>
    (await call(commands.collectionRelations(entryId))).map(toRelation),
  collectionViewList: async (collectionId: string): Promise<CollectionView[]> =>
    (await call(commands.collectionViewList(collectionId))).map(toView),
  collectionViewCreate: async (
    collectionId: string,
    name: string,
    options: ViewOptions,
  ): Promise<CollectionView> =>
    toView(
      await call(commands.collectionViewCreate(collectionId, name, JSON.stringify(options))),
    ),
  collectionViewUpdate: async (
    viewId: string,
    name: string,
    options: ViewOptions,
  ): Promise<CollectionView> =>
    toView(await call(commands.collectionViewUpdate(viewId, name, JSON.stringify(options)))),
  collectionViewDelete: (viewId: string): Promise<void> =>
    call(commands.collectionViewDelete(viewId)).then(done),
  collectionCsvPick: async (): Promise<CsvPreview | null> => {
    const preview = await call(commands.collectionCsvPick());
    return preview && toCsvPreview(preview);
  },
  collectionCsvImport: async (
    token: string,
    collectionId: string | null,
    mapping: CsvColumnMapping[],
  ): Promise<CsvImportSummary> =>
    toCsvImportSummary(
      await call(
        commands.collectionCsvImport(token, collectionId, JSON.stringify(mapping)),
      ),
    ),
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
  /** The same app's Projects requests, from the plain store. */
  doorProjectsLog: async (appId: string): Promise<AccessLogEntry[]> =>
    (await call(commands.doorProjectsLog(appId))).map(toLogEntry),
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
  /** The plain project data: notes, tags, links, tours and agent activity. */
  projectContent: async (projectId: string): Promise<ProjectContent> =>
    toProjectContent(await call(commands.projectContent(projectId))),
  /** Write a plain Markdown note into a project as its owner. */
  projectNoteAdd: async (
    projectId: string,
    markdown: string,
    about: string | null = null,
  ): Promise<ProjectNote> =>
    toProjectNote(await call(commands.projectNoteAdd(projectId, markdown, about))),
  /** Draft tours waiting for review, for one project or every project. */
  projectPendingTours: async (projectId: string | null = null): Promise<PendingTour[]> =>
    (await call(commands.projectPendingTours(projectId))).map(toPendingTour),
  /** Turn a draft into a real tour. */
  projectAcceptTour: async (id: string): Promise<ProjectTour> =>
    toTour(await call(commands.projectAcceptTour(id))),
  projectRejectTour: (id: string): Promise<void> =>
    call(commands.projectRejectTour(id)).then(done),
  /** One graph of every project, joined by shared tags and Life mentions. */
  projectCrossGraph: (): Promise<CrossGraph> => call(commands.projectCrossGraph()),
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
  /** Live keys, by name. Never includes a secret. */
  keyList: async (): Promise<KeyItem[]> => (await call(commands.keyList())).map(toKey),
  keyTrashList: async (): Promise<KeyItem[]> =>
    (await call(commands.keyTrashList())).map(toKey),
  keyGet: async (keyId: string): Promise<KeyItem> => toKey(await call(commands.keyGet(keyId))),
  keyCreate: async (draft: KeyDraft, secret: string): Promise<KeyItem> =>
    toKey(await call(commands.keyCreate(toDraftDto(draft, secret)))),
  /** Save an edit. A null secret keeps the stored one. */
  keyUpdate: async (keyId: string, draft: KeyDraft, secret: string | null): Promise<KeyItem> =>
    toKey(await call(commands.keyUpdate(keyId, toDraftDto(draft, secret)))),
  /** The only call that returns a secret. Show it, then forget it. */
  keyReveal: (keyId: string): Promise<string> => call(commands.keyReveal(keyId)),
  /** Copy from Rust; the secret never enters the webview. */
  keyCopySecret: (keyId: string): Promise<void> =>
    call(commands.keyCopySecret(keyId)).then(done),
  keyDelete: (keyId: string): Promise<void> => call(commands.keyDelete(keyId)).then(done),
  keyRestore: (keyId: string): Promise<void> => call(commands.keyRestore(keyId)).then(done),
  keyPurge: (keyId: string): Promise<void> => call(commands.keyPurge(keyId)).then(done),
  /** Keys by name, username, url, kind or used_by. Never the secret. */
  keySearch: async (query: string): Promise<KeyItem[]> =>
    (await call(commands.keySearch(query))).map(toKey),
  keyGenerate: (
    mode: "password" | "passphrase",
    options: {
      length: number;
      symbols: boolean;
      digits: boolean;
      excludeAmbiguous: boolean;
      words: number;
      separator: string;
    },
  ): Promise<string> =>
    call(
      commands.keyGenerate(
        mode,
        options.length,
        options.symbols,
        options.digits,
        options.excludeAmbiguous,
        options.words,
        options.separator,
      ),
    ),
  /** One Have I Been Pwned check. Only a five-character hash prefix is sent. */
  keyCheckBreach: async (keyId: string): Promise<BreachResult> =>
    toBreachResult(await call(commands.keyCheckBreach(keyId))),
  /** Documents in one folder, or every live document with null. */
  documentList: async (folderId: string | null): Promise<DocumentItem[]> =>
    (await call(commands.documentList(folderId))).map(toDocument),
  /** Every live document, for Ctrl+K and the editor's `[[` menu. */
  documentAll: async (): Promise<DocumentItem[]> =>
    (await call(commands.documentAll())).map(toDocument),
  documentFolderList: async (): Promise<DocumentFolder[]> =>
    (await call(commands.documentFolderList())).map(toDocumentFolder),
  documentCreateFolder: async (name: string, parentId: string | null): Promise<DocumentFolder> =>
    toDocumentFolder(await call(commands.documentCreateFolder(name, parentId))),
  documentRenameFolder: (folderId: string, name: string): Promise<void> =>
    call(commands.documentRenameFolder(folderId, name)).then(done),
  documentMoveFolder: (folderId: string, parentId: string | null): Promise<void> =>
    call(commands.documentMoveFolder(folderId, parentId)).then(done),
  documentDeleteFolder: (folderId: string): Promise<void> =>
    call(commands.documentDeleteFolder(folderId)).then(done),
  documentGet: async (documentId: string): Promise<DocumentItem> =>
    toDocument(await call(commands.documentGet(documentId))),
  /** Opens the native file picker in Rust. Null when it was cancelled. */
  documentImport: async (folderId: string | null): Promise<DocumentItem | null> => {
    const document = await call(commands.documentImport(folderId));
    return document && toDocument(document);
  },
  /** Opens the native save dialog in Rust. False when it was cancelled. */
  documentExport: (documentId: string, version: number | null): Promise<boolean> =>
    call(commands.documentExport(documentId, version)),
  documentRename: async (documentId: string, name: string): Promise<DocumentItem> =>
    toDocument(await call(commands.documentRename(documentId, name))),
  documentMove: async (documentId: string, folderId: string | null): Promise<DocumentItem> =>
    toDocument(await call(commands.documentMove(documentId, folderId))),
  documentSetPrivate: async (documentId: string, isPrivate: boolean): Promise<DocumentItem> =>
    toDocument(await call(commands.documentSetPrivate(documentId, isPrivate))),
  documentTag: async (documentId: string, tag: string): Promise<DocumentItem> =>
    toDocument(await call(commands.documentTag(documentId, tag))),
  documentUntag: async (documentId: string, tag: string): Promise<DocumentItem> =>
    toDocument(await call(commands.documentUntag(documentId, tag))),
  documentTrash: (documentId: string): Promise<void> =>
    call(commands.documentTrash(documentId)).then(done),
  documentRestore: (documentId: string): Promise<void> =>
    call(commands.documentRestore(documentId)).then(done),
  documentPurge: (documentId: string): Promise<void> =>
    call(commands.documentPurge(documentId)).then(done),
  documentTrashList: async (): Promise<DocumentItem[]> =>
    (await call(commands.documentTrashList())).map(toDocument),
  documentVersions: async (documentId: string): Promise<DocumentVersion[]> =>
    (await call(commands.documentVersions(documentId))).map(toDocumentVersion),
  documentRestoreVersion: async (documentId: string, number: number): Promise<DocumentVersion> =>
    toDocumentVersion(await call(commands.documentRestoreVersion(documentId, number))),
  /** PDF or image bytes, decoded from base64. Never a path. */
  documentPreviewBytes: async (documentId: string): Promise<DocumentPreviewBytes> => {
    const preview = await call(commands.documentPreviewBytes(documentId));
    return { mime: preview.mime, data: preview.data };
  },
  /** Sanitised HTML for a DOCX or ODT. */
  documentPreviewHtml: (documentId: string): Promise<string> =>
    call(commands.documentPreviewHtml(documentId)),
  documentPreviewTable: async (documentId: string): Promise<DocumentTablePreview> => {
    const preview = await call(commands.documentPreviewTable(documentId));
    return {
      sheets: preview.sheets.map((sheet) => ({
        name: sheet.name,
        rows: sheet.rows,
        totalRows: sheet.total_rows ?? 0,
        totalColumns: sheet.total_columns ?? 0,
        truncated: sheet.truncated,
      })),
      note: preview.note,
    };
  },
  /** Decrypts the current version into a private folder and opens the editor. */
  documentOpenExternal: async (documentId: string): Promise<DocumentSession> =>
    toDocumentSession(await call(commands.documentOpenExternal(documentId))),
  documentDoneEditing: (documentId: string): Promise<void> =>
    call(commands.documentDoneEditing(documentId)).then(done),
  /** The Markdown and its Yjs state, for Horus's own editor. */
  documentEditLoad: async (
    documentId: string,
  ): Promise<{ documentId: string; markdown: string; state: Uint8Array; version: number }> => {
    const edit = await call(commands.documentEditLoad(documentId));
    return {
      documentId: edit.document_id,
      markdown: edit.markdown,
      state: base64ToBytes(edit.state),
      version: edit.version ?? 0,
    };
  },
  /** True when the save made a new version; false when it deduped. */
  documentEditSave: (documentId: string, markdown: string): Promise<boolean> =>
    call(commands.documentEditSave(documentId, markdown)),
  documentEditClose: (documentId: string): Promise<void> =>
    call(commands.documentEditClose(documentId)).then(done),
  documentSessions: async (): Promise<DocumentSession[]> =>
    (await call(commands.documentSessions())).map(toDocumentSession),
  /** A boolean only: the webview never sends a path. */
  documentSetDropTarget: (active: boolean): Promise<void> =>
    call(commands.documentSetDropTarget(active)).then(done),
  documentSearch: async (query: string): Promise<DocumentHit[]> =>
    (await call(commands.documentSearch(query))).map((hit: DocumentHitDto_Serialize) => ({
      document: toDocument(hit.document),
      snippet: hit.snippet,
    })),
  documentSemanticSearch: async (query: string): Promise<DocumentSemanticHit[]> =>
    (await call(commands.documentSemanticSearch(query))).map(
      (hit: DocumentSemanticHitDto_Serialize) => ({
        document: toDocument(hit.document),
        snippet: hit.snippet,
        score: hit.score ?? 0,
      }),
    ),
  documentEmbedBatch: (): Promise<number> =>
    call(commands.documentEmbedBatch()).then((count) => count ?? 0),
  organizerSource: async (): Promise<OrganizerSource | null> => {
    const dto = await call(commands.organizerSource());
    return dto ? toSource(dto) : null;
  },
  /** Every connector source, with its "Hidden from apps" switch. */
  sourceList: async (): Promise<OrganizerSource[]> =>
    (await call(commands.sourceList())).map(toSource),
  /** Keep one source out of what paired apps read, or let it through again. */
  sourceSetHidden: (sourceId: string, hidden: boolean): Promise<void> =>
    call(commands.sourceSetHidden(sourceId, hidden)).then(done),
  organizerEvents: async (from: string, to: string): Promise<OrganizerEvent[]> =>
    (await call(commands.organizerEvents(from, to))).map(toEvent),
  /** Every source's events between two days, for the merged calendar. */
  organizerEventsAll: async (from: string, to: string): Promise<OrganizerEvent[]> =>
    (await call(commands.organizerEventsAll(from, to))).map(toVisibleEvent),
  /** Upcoming events for the `[[` menu, today onward, every source. */
  organizerEventList: async (limit = 30): Promise<OrganizerEvent[]> =>
    (await call(commands.organizerEventList(limit))).map(toEvent),
  organizerSyncNow: async (): Promise<SyncResult> => toSync(await call(commands.organizerSyncNow())),
  /** What changed at a source's syncs, newest first. */
  organizerChanges: async (sourceId: string): Promise<OrganizerChange[]> =>
    (await call(commands.organizerChanges(sourceId))).map(toChange),
  organizerOpenUrl: (url: string): Promise<void> => call(commands.organizerOpenUrl(url)).then(done),
  connectorsList: async (): Promise<ConnectorInfo[]> =>
    (await call(commands.connectorsList())).map(toConnectorInfo),
  connectorStatus: async (connectorId: string): Promise<ConnectorStatus> =>
    toConnectorStatus(await call(commands.connectorStatus(connectorId))),
  /** What each connector needs before it can run. Starts no process. */
  connectorsRequirements: async (): Promise<ConnectorRequirements[]> =>
    (await call(commands.connectorsRequirements())).map(toConnectorRequirements),
  /** Start building one connector's Python environment. Progress comes as events. */
  connectorInstall: (name: string): Promise<void> =>
    call(commands.connectorInstall(name)).then(done),
  /** Delete the data-folder venv; the checkout's own venv is untouched. */
  connectorInstallRemove: (name: string): Promise<void> =>
    call(commands.connectorInstallRemove(name)).then(done),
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
  mailStatus: async (sourceId: string | null = null): Promise<MailStatus> =>
    toMailStatus(await call(commands.mailStatus(sourceId))),
  mailUnreadTotal: async (): Promise<number> => (await call(commands.mailUnreadTotal())) ?? 0,
  mailNotifications: async (sourceId: string | null = null): Promise<MailNotification[]> =>
    (await call(commands.mailNotifications(sourceId))).map(toNotification),
  mailMessages: async (sourceId: string | null = null): Promise<MailMessage[]> =>
    (await call(commands.mailMessages(sourceId))).map(toMailMessage),
  mailSyncSource: async (sourceId: string): Promise<MailSyncResult> =>
    toMailSync(await call(commands.mailSyncSource(sourceId))),
  mailSyncNow: async (): Promise<MailSyncResult> => toMailSync(await call(commands.mailSyncNow())),
  mailMarkNotificationSeen: (id: string): Promise<void> =>
    call(commands.mailMarkNotificationSeen(id)).then(done),
  mailMarkMessageSeen: (id: string): Promise<void> =>
    call(commands.mailMarkMessageSeen(id)).then(done),
  mailMarkAllSeen: (): Promise<void> => call(commands.mailMarkAllSeen()).then(done),
  connectorCall: (connectorId: string, tool: string, args: string): Promise<string> =>
    call(commands.connectorCall(connectorId, tool, args)),

};
