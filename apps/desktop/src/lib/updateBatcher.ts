import * as Y from "yjs";

export interface UpdateBatcherOptions {
  /** Quiet period after the last update before sending. */
  delayMs: number;
  /** Sends one merged update. May reject; the batch is then kept for retry. */
  send: (update: Uint8Array) => Promise<void>;
  onError?: (error: unknown) => void;
}

export interface UpdateBatcher {
  push(update: Uint8Array): void;
  /**
   * Send whatever is pending now and wait for it to finish. Rejects if the
   * send fails; the updates then stay pending and a later flush retries them.
   */
  flush(): Promise<void>;
  /** Cancel the timer. Does not send; call `flush` first if needed. */
  dispose(): void;
}

/**
 * Debounces Yjs updates: many small keystroke updates become one merged
 * update per quiet period. Sends never overlap, so Rust sees them in order.
 */
export function createUpdateBatcher(options: UpdateBatcherOptions): UpdateBatcher {
  let pending: Uint8Array[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  let queue: Promise<void> = Promise.resolve();

  const clear = () => {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
  };

  const sendPending = async () => {
    if (pending.length === 0) return;
    const batch = pending;
    pending = [];
    try {
      await options.send(batch.length === 1 ? batch[0]! : Y.mergeUpdates(batch));
    } catch (error) {
      pending = [...batch, ...pending]; // keep order; the next push or flush retries
      throw error;
    }
  };

  // Runs are chained so sends never overlap. `queue` swallows failures so one
  // failed run does not block later ones; the returned promise still rejects.
  const schedule = () => {
    const run = queue.then(sendPending);
    queue = run.catch(() => {});
    return run;
  };

  return {
    push(update) {
      pending.push(update);
      clear();
      timer = setTimeout(() => {
        timer = undefined;
        schedule().catch((error: unknown) => options.onError?.(error));
      }, options.delayMs);
    },
    flush() {
      clear();
      return schedule();
    },
    dispose: clear,
  };
}
