import { Icon } from "../../components/Icon";
import type { ConnectorRequirements } from "../../lib/ipc";
import { setupGroups } from "./setup";

interface Props {
  requirements: ConnectorRequirements[];
  /** True while a probe is running, so the button cannot stack checks. */
  checking: boolean;
  onCheckAgain: () => void;
}

/**
 * The checklist above the tool console: what a connector still needs and the
 * exact command that fixes it. Hidden once every connector is ready.
 */
export function ConnectorSetup({ requirements, checking, onCheckAgain }: Props) {
  const groups = setupGroups(requirements);
  if (groups.length === 0) return null;
  return (
    <section className="connector-setup" aria-label="Connector setup">
      <div className="connector-setup-head">
        <div>
          <h2>Setup</h2>
          <p>
            The connector needs these before it can run. Fix them below, then check again.
          </p>
        </div>
        <button className="btn btn-quiet" onClick={onCheckAgain} disabled={checking}>
          {checking ? "Checking…" : "Check again"}
        </button>
      </div>
      {groups.map((group) => (
        <div className="connector-setup-group" key={group.id}>
          <h3>{group.name}</h3>
          <ul>
            {group.items.map((item) => (
              <li key={item.id} data-ok={item.ok}>
                <span className="connector-setup-label">
                  <Icon name={item.ok ? "check" : "alert"} />
                  {item.label}
                </span>
                {!item.ok && item.problem && (
                  <p className="connector-setup-problem">{item.problem}</p>
                )}
                {!item.ok && item.fix && (
                  <pre className="connector-setup-fix">
                    <code>{item.fix}</code>
                  </pre>
                )}
              </li>
            ))}
          </ul>
        </div>
      ))}
    </section>
  );
}
