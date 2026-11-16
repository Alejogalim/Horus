/**
 * What the Connector screen's Setup panel shows, kept out of the component so
 * the rules can be tested without a DOM.
 */
import type { ConnectorRequirements } from "../../lib/ipc";

export interface SetupItem {
  id: string;
  label: string;
  ok: boolean;
  /** One sentence about what is missing; null when the item is fine. */
  problem: string | null;
  /** The exact command that fixes it; null when there is nothing to run. */
  fix: string | null;
}

export interface SetupGroup {
  id: string;
  name: string;
  items: SetupItem[];
}

/** The checklist for every connector that is not ready; empty when all is well. */
export function setupGroups(requirements: ConnectorRequirements[]): SetupGroup[] {
  return requirements
    .filter((connector) => !connector.ok)
    .map((connector) => ({
      id: connector.id,
      name: connector.name,
      items: connector.items.map((item) => ({
        id: item.id,
        label: item.label,
        ok: item.ok,
        problem: item.ok ? null : item.problem,
        fix: item.ok ? null : item.fix,
      })),
    }));
}

/** Whether the Setup panel has anything to say. */
export function needsSetup(requirements: ConnectorRequirements[]): boolean {
  return requirements.some((connector) => !connector.ok);
}
