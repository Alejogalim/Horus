/**
 * The only module that talks to the Tauri backend. It wraps the generated
 * bindings (bindings.ts, produced by tauri-specta), turns rejections into
 * `IpcCallError`s with a stable `code`, and converts base64 to bytes.
 */
import { commands, type ErrorCode, type IpcError, type VaultStatus } from "./bindings";
import { base64ToBytes, bytesToBase64 } from "./base64";

export type { ErrorCode, VaultStatus };

export interface Page {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
}

export interface PageState {
  page: Page;
  /** Full Yjs state as a v1 update. */
  state: Uint8Array;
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

function toPage(dto: {
  id: string;
  title: string;
  created_at: number | null;
  updated_at: number | null;
}): Page {
  return {
    id: dto.id,
    title: dto.title,
    createdAt: dto.created_at ?? 0,
    updatedAt: dto.updated_at ?? 0,
  };
}

export const ipc = {
  vaultStatus: (): Promise<VaultStatus> => call(commands.vaultStatus()),
  vaultCreate: (passphrase: string): Promise<void> =>
    call(commands.vaultCreate(passphrase)).then(() => undefined),
  vaultUnlock: (passphrase: string): Promise<void> =>
    call(commands.vaultUnlock(passphrase)).then(() => undefined),
  vaultLock: (): Promise<void> => call(commands.vaultLock()).then(() => undefined),
  pageList: async (): Promise<Page[]> => (await call(commands.pageList())).map(toPage),
  pageCreate: async (title: string): Promise<Page> => toPage(await call(commands.pageCreate(title))),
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
};
