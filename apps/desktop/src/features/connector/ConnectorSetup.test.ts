// @vitest-environment happy-dom
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { expect, test } from "vitest";
import type { ConnectorRequirements } from "../../lib/ipc";
import { ConnectorSetup } from "./ConnectorSetup";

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

function panel(requirements: ConnectorRequirements[]) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = createRoot(container);
  const render = async () => {
    root.render(
      createElement(ConnectorSetup, {
        requirements,
        checking: false,
        onCheckAgain: () => undefined,
      }),
    );
    await flush();
  };
  return { container, root, render };
}

test("the setup panel lists the missing pieces with their fix commands", async () => {
  const { container, root, render } = panel(NOT_READY);
  await render();
  const text = container.textContent ?? "";
  expect(text).toContain("Setup");
  expect(text).toContain("Vklass");
  expect(text).toContain("Python");
  expect(text).toContain("Python was not found at .venv/bin/python.");
  expect(text).toContain("python3 -m venv connectors/vklass/.venv");
  expect(container.querySelector("pre code")?.textContent).toBe(
    "python3 -m venv connectors/vklass/.venv",
  );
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
