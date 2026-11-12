import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { base64ToBytes, bytesToBase64 } from "./base64";
import { createUpdateBatcher } from "./updateBatcher";

function typing(doc: Y.Doc, chars: string[]): Uint8Array[] {
  const updates: Uint8Array[] = [];
  doc.on("update", (u: Uint8Array) => updates.push(u));
  const text = doc.getText("t");
  chars.forEach((c) => text.insert(text.length, c));
  return updates;
}

function textOf(update: Uint8Array): string {
  const doc = new Y.Doc();
  Y.applyUpdate(doc, update);
  return doc.getText("t").toString();
}

describe("createUpdateBatcher", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("merges updates within the quiet period into one send", async () => {
    const send = vi.fn<(u: Uint8Array) => Promise<void>>().mockResolvedValue(undefined);
    const batcher = createUpdateBatcher({ delayMs: 300, send });
    for (const u of typing(new Y.Doc(), ["a", "b", "c"])) batcher.push(u);

    await vi.advanceTimersByTimeAsync(299);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);

    expect(send).toHaveBeenCalledTimes(1);
    expect(textOf(send.mock.calls[0]![0])).toBe("abc");
  });

  it("flush rejects when the send fails, and a later flush retries everything", async () => {
    const send = vi
      .fn<(u: Uint8Array) => Promise<void>>()
      .mockRejectedValueOnce(new Error("locked"))
      .mockResolvedValue(undefined);
    const batcher = createUpdateBatcher({ delayMs: 300, send });
    const [first, second] = typing(new Y.Doc(), ["x", "y"]) as [Uint8Array, Uint8Array];

    batcher.push(first);
    await expect(batcher.flush()).rejects.toThrow("locked");

    batcher.push(second);
    await batcher.flush();
    expect(send).toHaveBeenCalledTimes(2);
    expect(textOf(send.mock.calls[1]![0])).toBe("xy"); // failed batch was retried
    await batcher.flush(); // nothing left
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("reports a failed timer-driven send through onError and keeps the data", async () => {
    const send = vi
      .fn<(u: Uint8Array) => Promise<void>>()
      .mockRejectedValueOnce(new Error("boom"))
      .mockResolvedValue(undefined);
    const onError = vi.fn();
    const batcher = createUpdateBatcher({ delayMs: 100, send, onError });
    const [first] = typing(new Y.Doc(), ["z"]) as [Uint8Array];

    batcher.push(first);
    await vi.advanceTimersByTimeAsync(100);
    expect(onError).toHaveBeenCalledTimes(1);

    await batcher.flush(); // an unsaved edit is still pending, so this sends it
    expect(send).toHaveBeenCalledTimes(2);
    expect(textOf(send.mock.calls[1]![0])).toBe("z");
  });
});

describe("base64", () => {
  it("round-trips bytes, including large buffers", () => {
    const bytes = new Uint8Array(100_000).map((_, i) => i % 256);
    expect(base64ToBytes(bytesToBase64(bytes))).toEqual(bytes);
  });
});
