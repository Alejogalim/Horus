// @vitest-environment happy-dom
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";
import { VaultPanel } from "./VaultPanel";

/** React renders off the event loop; one macrotask is enough for this panel. */
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

const { experimentalSet } = vi.hoisted(() => ({
  experimentalSet: vi.fn(async (enabled: boolean) => void enabled),
}));

vi.mock("../../lib/ipc", () => ({
  IpcCallError: class IpcCallError extends Error {},
  ipc: {
    vaultHasRecoveryKey: async () => true,
    backupList: async () => [],
    hardeningStatus: async () => ({
      autoLockMinutes: 15,
      lockOnSleep: true,
      systemLockSupported: true,
      systemLockAvailable: true,
      secondFolder: null,
      secondFolderError: null,
      newestBackup: null,
    }),
    vaultLocation: async () => "",
    semanticStatus: async () => ({
      model: "bge-small",
      modelBytes: 0,
      downloaded: false,
      ready: false,
      diskBytes: 0,
      totalPages: 0,
      indexedPages: 0,
      pendingPages: 0,
      chunks: 0,
      vectorBytes: 0,
    }),
    passphraseStrength: async () => ({
      level: 1,
      label: "Weak",
      hint: "",
      warning: null,
      suggestions: [],
    }),
    experimentalSet,
  },
  onBackupChanged: () => () => undefined,
}));

test("the toggle saves the switch and tells the shell", async () => {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = createRoot(container);
  const changed = vi.fn();
  root.render(
    createElement(VaultPanel, {
      onClose: () => undefined,
      connectorsEnabled: false,
      onConnectorsEnabledChange: changed,
    }),
  );
  await flush();

  const toggle = container.querySelector<HTMLButtonElement>(
    '[role="switch"][aria-label="Experimental connectors"]',
  );
  expect(toggle?.textContent).toBe("Off");
  expect(container.textContent).toContain("may break");

  toggle?.click();
  await flush();
  expect(experimentalSet).toHaveBeenCalledWith(true);
  expect(changed).toHaveBeenCalledWith(true);

  root.unmount();
  container.remove();
});
