import { expect, it, vi } from "vitest";

vi.mock("./ipc", () => ({ ipc: {} }));
const { registerSaver, saveAll } = await import("./saveRegistry");

it("saveAll runs every saver and rejects if one fails", async () => {
  const ok = vi.fn(async () => {});
  const bad = vi.fn(async () => {
    throw new Error("disk full");
  });
  const unregisterOk = registerSaver(ok);
  const unregisterBad = registerSaver(bad);

  await expect(saveAll()).rejects.toThrow("disk full");
  expect(ok).toHaveBeenCalledTimes(1); // one failure does not skip the others

  unregisterBad();
  await expect(saveAll()).resolves.toBeUndefined();
  unregisterOk();
});
