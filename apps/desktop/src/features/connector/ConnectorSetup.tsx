import { Icon } from "../../components/Icon";
import type { ConnectorRequirements } from "../../lib/ipc";
import { INSTALL_STEPS, canInstall, setupGroups } from "./setup";
import type { ConnectorInstallState } from "./useConnectorInstall";

interface Props {
  requirements: ConnectorRequirements[];
  /** True while a probe is running, so the button cannot stack checks. */
  checking: boolean;
  onCheckAgain: () => void;
  installs: Record<string, ConnectorInstallState>;
  onInstall: (id: string) => void;
  onRemove: (id: string) => void;
}

type StepState = "done" | "active" | "failed" | "pending";

function stepStates(install: ConnectorInstallState): StepState[] {
  const current = INSTALL_STEPS.findIndex((step) => step.id === install.step);
  return INSTALL_STEPS.map((_, index) => {
    if (install.done && install.error) {
      if (index === current) return "failed";
      return index < current ? "done" : "pending";
    }
    if (install.done) return "done";
    if (index < current) return "done";
    if (index === current) return "active";
    return "pending";
  });
}

function InstallPanel({
  install,
  onInstall,
  onRemove,
}: {
  install: ConnectorInstallState;
  onInstall: () => void;
  onRemove: () => void;
}) {
  const running = !install.done;
  const states = stepStates(install);
  return (
    <div className="connector-install">
      <ol className="connector-install-steps">
        {INSTALL_STEPS.map((step, index) => (
          <li key={step.id} data-state={states[index]}>
            <Icon name={states[index] === "failed" ? "alert" : "check"} />
            {step.label}
          </li>
        ))}
      </ol>
      {install.lines.length > 0 && (
        <pre className="connector-install-log" aria-live="polite">
          {install.lines.map((entry) => entry.line).join("\n")}
        </pre>
      )}
      {install.error && <p className="connector-setup-problem">{install.error}</p>}
      <div className="connector-install-actions">
        <button className="btn btn-primary" onClick={onInstall} disabled={running}>
          {running ? "Installing…" : install.error ? "Try again" : "Install again"}
        </button>
        <button className="btn btn-quiet" onClick={onRemove} disabled={running}>
          Remove environment
        </button>
      </div>
    </div>
  );
}

/**
 * The checklist above the tool console: what a connector still needs, the one
 * click that builds it, and the exact commands behind "Show manual steps".
 * Hidden once every connector is ready.
 */
export function ConnectorSetup({
  requirements,
  checking,
  onCheckAgain,
  installs,
  onInstall,
  onRemove,
}: Props) {
  const groups = setupGroups(requirements);
  if (groups.length === 0) return null;
  return (
    <section className="connector-setup" aria-label="Connector setup">
      <div className="connector-setup-head">
        <div>
          <h2>Setup</h2>
          <p>
            Install builds this connector's Python environment under the data folder and downloads
            the Camoufox browser (about 1.3 GB) into Camoufox's own cache, outside the data folder
            and backups. It uses the network only when you click.
          </p>
        </div>
        <button className="btn btn-quiet" onClick={onCheckAgain} disabled={checking}>
          {checking ? "Checking…" : "Check again"}
        </button>
      </div>
      {groups.map((group) => {
        const installable = canInstall(group);
        const install = installs[group.id];
        const running = Boolean(install && !install.done);
        const fixes = group.items.filter((item) => !item.ok && item.fix);
        return (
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
                </li>
              ))}
            </ul>

            {install && <InstallPanel
              install={install}
              onInstall={() => onInstall(group.id)}
              onRemove={() => onRemove(group.id)}
            />}

            {installable && !install && (
              <div className="connector-install-actions">
                <button
                  className="btn btn-primary"
                  onClick={() => onInstall(group.id)}
                  disabled={running || checking}
                >
                  Install
                </button>
                <button className="btn btn-quiet" onClick={() => onRemove(group.id)}>
                  Remove environment
                </button>
                <span className="connector-install-hint">
                  Downloads the pinned packages and about 1.3 GB for the browser. Removing the environment leaves the browser cache.
                </span>
              </div>
            )}

            {fixes.length > 0 && (
              <details className="connector-setup-manual">
                <summary>Show manual steps</summary>
                {fixes.map((item) => (
                  <div key={item.id}>
                    <span className="field-label">{item.label}</span>
                    <pre className="connector-setup-fix">
                      <code>{item.fix}</code>
                    </pre>
                  </div>
                ))}
              </details>
            )}
          </div>
        );
      })}
    </section>
  );
}
