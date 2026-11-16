import { expect, test } from "vitest";
import type { ConnectorRequirements } from "../../lib/ipc";
import { needsSetup, setupGroups } from "./setup";

function requirements(ok: boolean): ConnectorRequirements[] {
  return [
    {
      id: "vklass",
      name: "Vklass",
      ok,
      items: [
        {
          id: "python",
          label: "Python",
          ok,
          problem: ok ? null : "Python was not found at .venv/bin/python.",
          fix: ok ? null : "python3 -m venv connectors/vklass/.venv",
        },
        { id: "packages", label: "Packages", ok: true, problem: null, fix: null },
      ],
    },
  ];
}

test("the checklist groups the problems per connector and keeps its fixes", () => {
  const groups = setupGroups(requirements(false));
  expect(groups).toHaveLength(1);
  expect(groups[0]!.name).toBe("Vklass");
  expect(groups[0]!.items[0]).toEqual({
    id: "python",
    label: "Python",
    ok: false,
    problem: "Python was not found at .venv/bin/python.",
    fix: "python3 -m venv connectors/vklass/.venv",
  });
  expect(needsSetup(requirements(false))).toBe(true);
});

test("nothing is listed once every connector is ready", () => {
  expect(setupGroups(requirements(true))).toEqual([]);
  expect(needsSetup(requirements(true))).toBe(false);
});
