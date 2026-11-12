import { ipc } from "./ipc";

/**
 * Anything with unsaved work (an open editor) registers a saver here. Locking
 * and window close call `saveAll` first, so edits inside the debounce window
 * are not lost.
 */
type Saver = () => Promise<void>;

const savers = new Set<Saver>();

export function registerSaver(saver: Saver): () => void {
  savers.add(saver);
  return () => {
    savers.delete(saver);
  };
}

/** Runs every saver. Rejects if any of them failed. */
export async function saveAll(): Promise<void> {
  const results = await Promise.allSettled([...savers].map((save) => save()));
  const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
  if (failed) throw failed.reason;
}

declare global {
  interface Window {
    /** Called by the Rust side when the window is asked to close. */
    __horusPrepareClose?: () => Promise<void>;
  }
}

/** Answer window close requests: save, then tell Rust whether it worked. */
export function installCloseHandler(): void {
  window.__horusPrepareClose = async () => {
    let saved = false;
    try {
      await saveAll();
      saved = true;
    } catch {
      // The editor already shows a save error; keep the window open.
    }
    await ipc.appCloseReady(saved).catch(() => undefined);
  };
}
