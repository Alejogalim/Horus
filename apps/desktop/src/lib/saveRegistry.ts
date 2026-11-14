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

/** Fired on `window` when a close was stopped because saving failed. */
export const CLOSE_BLOCKED = "horus:close-blocked";

declare global {
  interface Window {
    /** Called by the Rust side when the window is asked to close. */
    __horusPrepareClose?: () => Promise<void>;
    /** Called by the Rust side while something is dragged over the window. */
    __horusDrag?: (over: boolean) => void;
    /** Called by the Rust side after a drop, with how many folders became projects. */
    __horusDropped?: (added: number) => void;
    /** Called by the Rust side with a picture read from disk, at the drop point. */
    __horusDropImage?: (image: { src: string; name: string; x: number; y: number }) => void;
    /** Called by the Rust side after files dropped on Documents were imported. */
    __horusDocumentsDropped?: (count: number) => void;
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
      // Keep the window open and let the person decide (see Shell).
    }
    await ipc.appCloseReady(saved).catch(() => undefined);
    if (!saved) window.dispatchEvent(new Event(CLOSE_BLOCKED));
  };
}
