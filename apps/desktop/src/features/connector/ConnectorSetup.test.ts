// @vitest-environment happy-dom
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { expect, test } from "vitest";
import type { ConnectorRequirements } from "../../lib/ipc";
import { ConnectorSetup } from "./ConnectorSetup";
import type { ConnectorInstallState } from "./useConnectorInstall";

/** React renders off the event loop; one macrotask is enough for these trees. */
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

const NOT_READY: ConnectorRequirements[] = [
  {
    id: "vklass",
    name: "Vklass",
    ok: false,
    items: [
      {
        id: "python",
        label: "Python",
        ok: false,
        problem: "Python was not found at .venv/bin/python.",
        fix: "python3 -m venv connectors/vklass/.venv",
      },
      { id: "packages", label: "Packages", ok: true, problem: null, fix: null },
      { id: "camoufox", label: "Camoufox", ok: true, problem: null, fix: null },
      { id: "files", label: "Connector files", ok: true, problem: null, fix: null },
    ],
  },
];

const READY: ConnectorRequirements[] = [{ ...NOT_READY[0]!, ok: true }];

interface Options {
  installs?: Record<string, ConnectorInstallState>;
  onInstall?: (id: string) => void;
  onRemove?: (id: string) => void;
}

function panel(requirements: ConnectorRequirements[], options: Options = {}) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = createRoot(container);
  const render = async () => {
    root.render(
      createElement(ConnectorSetup, {
        requirements,
        checking: false,
        onCheckAgain: () => undefined,
        installs: options.installs ?? {},
        onInstall: options.onInstall ?? (() => undefined),
        onRemove: options.onRemove ?? (() => undefined),
      }),
    );
    await flush();
  };
  return { container, root, render };
}

const RUNNING: ConnectorInstallState = {
  step: "packages",
  steps: ["python", "environment", "packages"],
  lines: [
    { step: "python", line: "Found python3" },
    { step: "packages", line: "Collecting mcp==2.3.0" },
  ],
  done: false,
  error: null,
};

test("the setup panel lists the missing pieces with their fix commands", async () => {
  const { container, root, render } = panel(NOT_READY);
  await render();
  const text = container.textContent ?? "";
  expect(text).toContain("Setup");
  expect(text).toContain("Vklass");
  expect(text).toContain("Python");
  expect(text).toContain("Python was not found at .venv/bin/python.");
  expect(container.querySelector("pre code")?.textContent).toBe(
    "python3 -m venv connectors/vklass/.venv",
  );
  expect(container.querySelector("summary")?.textContent).toBe("Show manual steps");
  root.unmount();
  container.remove();
});

test("the install button is there when a step can build the environment", async () => {
  const { container, root, render } = panel(NOT_READY);
  await render();
  const buttons = Array.from(container.querySelectorAll("button"));
  expect(buttons.some((button) => button.textContent === "Install")).toBe(true);
  expect(buttons.some((button) => button.textContent === "Remove environment")).toBe(true);
  root.unmount();
  container.remove();
});

test("progress lines and the active step render while an install runs", async () => {
  const { container, root, render } = panel(NOT_READY, { installs: { vklass: RUNNING } });
  await render();
  expect(container.querySelector(".connector-install-log")?.textContent).toContain(
    "Collecting mcp==2.3.0",
  );
  const steps = Array.from(container.querySelectorAll(".connector-install-steps li"));
  expect(steps.map((step) => step.getAttribute("data-state"))).toEqual([
    "done",
    "done",
    "active",
    "pending",
  ]);
  root.unmount();
  container.remove();
});

test("the setup panel is gone when every connector is ready", async () => {
  const { container, root, render } = panel(READY);
  await render();
  expect(container.textContent).toBe("");
  root.unmount();
  container.remove();
});
