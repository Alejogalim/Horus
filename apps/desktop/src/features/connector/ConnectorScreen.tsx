import { useCallback, useEffect, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { Icon } from "../../components/Icon";
import { readableConnectorError } from "../../lib/experimental";
import {
  IpcCallError,
  ipc,
  type ConnectorRequirements,
  type ConnectorStatus,
  type SignInStatus,
} from "../../lib/ipc";
import { ConnectorSetup } from "./ConnectorSetup";
import { useConnectorInstall } from "./useConnectorInstall";
import {
  GoogleSessionPanel,
  SIGN_IN_OPEN,
  SIGN_IN_POLLING,
  googleSessionText,
} from "./GoogleSession";

const REFRESH_MS = 60_000;
const SIGN_IN_POLL_MS = 2_000;
const DESTRUCTIVE = new Set(["configure", "clear_session", "clear_credentials"]);

type ViewKey = "vklass" | "google-classroom" | "google-gmail";

interface ToolPreset {
  name: string;
  hint: string;
  args: Record<string, unknown>;
}

interface HistoryItem {
  id: number;
  view: ViewKey;
  tool: string;
  ok: boolean;
  elapsed: number;
  at: number;
  args: string;
  response: string;
}

function isoDate(offsetDays: number): string {
  const date = new Date();
  date.setDate(date.getDate() + offsetDays);
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: "Europe/Stockholm",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(date);
}

function since(days: number): string {
  return new Date(Date.now() - days * 24 * 60 * 60 * 1000).toISOString();
}

const GOOGLE_SESSION_TOOLS: ToolPreset[] = [
  { name: "sign_in_start", hint: "Open the Google sign-in window", args: {} },
  { name: "sign_in_status", hint: "Current sign-in state", args: {} },
  { name: "sign_in_finish", hint: "Close and validate the session", args: {} },
  { name: "sign_in_cancel", hint: "Close without saving", args: {} },
];

function googleCommonPresets(): ToolPreset[] {
  return [
    { name: "describe", hint: "Identity and fields", args: {} },
    { name: "status", hint: "Profile and saved session", args: {} },
    { name: "check_auth", hint: "Test the saved Google session", args: {} },
  ];
}

function googleAdminPresets(): ToolPreset[] {
  return [
    ...GOOGLE_SESSION_TOOLS,
    {
      name: "configure",
      hint: "Save Google settings",
      args: { settings: { account_index: "0" }, secrets: {} },
    },
    { name: "clear_session", hint: "Delete the Google profile", args: {} },
    { name: "clear_credentials", hint: "Alias for clear_session", args: {} },
  ];
}

function viewPresets(view: ViewKey): ToolPreset[] {
  if (view === "vklass") {
    return [
      { name: "describe", hint: "Identity and fields", args: {} },
      { name: "status", hint: "Credentials and session", args: {} },
      { name: "check_auth", hint: "Test the saved session", args: {} },
      {
        name: "list_events",
        hint: "Schedule window",
        args: { from: isoDate(-7), to: isoDate(30) },
      },
      { name: "list_notifications", hint: "Notifications since a moment", args: { since: since(30) } },
      { name: "list_messages", hint: "Message threads since a moment", args: { since: since(30) } },
      { name: "list_courses", hint: "Current Vklass courses", args: {} },
      {
        name: "configure",
        hint: "Save connector settings/secrets",
        args: { settings: {}, secrets: { username: "", password: "" } },
      },
      { name: "clear_session", hint: "Forget the browser session", args: {} },
      { name: "clear_credentials", hint: "Forget credentials and session", args: {} },
    ];
  }

  if (view === "google-gmail") {
    return [
      ...googleCommonPresets(),
      { name: "list_messages", hint: "Inbox threads since a moment", args: { since: since(30) } },
      ...googleAdminPresets(),
    ];
  }

  return [
    ...googleCommonPresets(),
    { name: "list_courses", hint: "Google Classroom courses", args: {} },
    {
      name: "list_events",
      hint: "Classroom deadlines in a window",
      args: { from: isoDate(-7), to: isoDate(30) },
    },
    ...googleAdminPresets(),
  ];
}

function viewLabel(view: ViewKey): string {
  if (view === "vklass") return "Vklass";
  if (view === "google-gmail") return "Google Gmail";
  return "Google Classroom";
}

function viewConnector(view: ViewKey): "vklass" | "google" {
  return view === "vklass" ? "vklass" : "google";
}

function readableError(error: unknown): string {
  if (error instanceof IpcCallError) return readableConnectorError(error.message);
  return "The connector call failed.";
}

function statusText(status: ConnectorStatus | null): string {
  if (!status) return "Checking connector\u2026";
  if (!status.available) return "Not installed";
  if (!status.hasSession) return "Not signed in";
  return "Ready";
}

export function ConnectorScreen({ workspace }: { workspace: Workspace }) {
  const { sidebarOpen } = workspace;
  const [view, setView] = useState<ViewKey>("vklass");
  const tools = viewPresets(view);
  const connectorId = viewConnector(view);
  const [tool, setTool] = useState(tools[0]!.name);
  const [args, setArgs] = useState(() => JSON.stringify(tools[0]!.args, null, 2));
  const [status, setStatus] = useState<ConnectorStatus | null>(null);
  const [signIn, setSignIn] = useState<SignInStatus | null>(null);
  const [signInBusy, setSignInBusy] = useState(false);
  const [signInError, setSignInError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [response, setResponse] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [elapsed, setElapsed] = useState<number | null>(null);
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [requirements, setRequirements] = useState<ConnectorRequirements[]>([]);
  const [checking, setChecking] = useState(false);

  const checkRequirements = useCallback(async () => {
    setChecking(true);
    try {
      setRequirements(await ipc.connectorsRequirements());
    } catch {
      // The checklist is help, not a gate: a failed probe just hides it.
      setRequirements([]);
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- the probe runs once on open
    void checkRequirements();
  }, [checkRequirements]);

  const { installs, install, remove } = useConnectorInstall(() => {
    void checkRequirements();
  });

  useEffect(() => {
    let alive = true;
    const load = () => {
      ipc
        .connectorStatus(connectorId)
        .then((next) => {
          if (alive) setStatus(next);
        })
        .catch(() => {
          if (alive) setStatus(null);
        });
    };
    const initial = window.setTimeout(load, 0);
    const timer = window.setInterval(load, REFRESH_MS);
    return () => {
      alive = false;
      window.clearTimeout(initial);
      window.clearInterval(timer);
    };
  }, [connectorId]);

  useEffect(() => {
    if (connectorId !== "google") return;
    let alive = true;
    ipc
      .connectorSignInStatus("google")
      .then((next) => {
        if (alive) setSignIn(next);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [connectorId]);

  const signInPolling = Boolean(signIn && SIGN_IN_POLLING.has(signIn.state));
  useEffect(() => {
    if (connectorId !== "google" || !signInPolling) return;
    let alive = true;
    const timer = window.setInterval(() => {
      ipc
        .connectorSignInStatus("google")
        .then((next) => {
          if (alive) setSignIn(next);
        })
        .catch(() => undefined);
    }, SIGN_IN_POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [connectorId, signInPolling]);

  const preset = tools.find((item) => item.name === tool) ?? tools[0]!;
  const signInOpen = Boolean(signIn && SIGN_IN_OPEN.has(signIn.state));
  const sessionReady =
    connectorId === "google"
      ? Boolean(status?.hasSession || signIn?.state === "ready")
      : Boolean(status?.hasSession);
  const dotState = !status?.available || !sessionReady ? "idle" : "ok";
  const statusLabel =
    connectorId === "google" ? googleSessionText(status, signIn) : statusText(status);

  const refreshStatus = useCallback(async () => {
    try {
      setStatus(await ipc.connectorStatus("google"));
    } catch {
      setStatus(null);
    }
  }, []);

  const changeView = (next: ViewKey) => {
    const nextTools = viewPresets(next);
    setView(next);
    setTool(nextTools[0]!.name);
    setArgs(JSON.stringify(nextTools[0]!.args, null, 2));
    setStatus(null);
    setError(null);
    setResponse("");
    setElapsed(null);
    setSignInError(null);
    if (next === "vklass") setSignIn(null);
  };

  const chooseTool = (name: string) => {
    const next = tools.find((item) => item.name === name) ?? tools[0]!;
    setTool(next.name);
    setArgs(JSON.stringify(next.args, null, 2));
    setError(null);
  };

  const reset = () => {
    setArgs(JSON.stringify(preset.args, null, 2));
    setError(null);
  };

  const startSignIn = async () => {
    setSignInBusy(true);
    setSignInError(null);
    try {
      setSignIn(await ipc.connectorSignInStart("google"));
    } catch (caught) {
      setSignInError(readableError(caught));
    } finally {
      setSignInBusy(false);
    }
  };

  const finishSignIn = async () => {
    setSignInBusy(true);
    setSignInError(null);
    try {
      const next = await ipc.connectorSignInFinish("google");
      setSignIn(next);
      if (next.state === "failed") {
        setSignInError(next.message ?? "Google is not usable yet. Sign in again.");
      }
      await refreshStatus();
    } catch (caught) {
      setSignInError(readableError(caught));
    } finally {
      setSignInBusy(false);
    }
  };

  const cancelSignIn = async () => {
    setSignInBusy(true);
    setSignInError(null);
    try {
      setSignIn(await ipc.connectorSignInCancel("google"));
      await refreshStatus();
    } catch (caught) {
      setSignInError(readableError(caught));
    } finally {
      setSignInBusy(false);
    }
  };

  const signOutGoogle = async () => {
    if (
      !window.confirm(
        "Sign out of Google? This deletes the saved browser profile and requires signing in again.",
      )
    ) {
      return;
    }
    setSignInBusy(true);
    setSignInError(null);
    try {
      const raw = await ipc.connectorCall("google", "clear_session", "{}");
      const parsed = JSON.parse(raw) as { ok?: boolean; message?: string };
      if (parsed.ok === false) {
        setSignInError(parsed.message ?? "The Google profile could not be deleted.");
      }
      setSignIn(null);
      await refreshStatus();
    } catch (caught) {
      setSignInError(readableError(caught));
    } finally {
      setSignInBusy(false);
    }
  };

  const send = useCallback(async () => {
    if (
      DESTRUCTIVE.has(tool) &&
      !window.confirm(`Run ${tool} on ${viewLabel(view)}? This changes connector state.`)
    ) {
      return;
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(args);
    } catch {
      setError("Arguments must be valid JSON.");
      return;
    }
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      setError("Arguments must be a JSON object.");
      return;
    }
    setBusy(true);
    setError(null);
    setResponse("");
    setElapsed(null);
    const started = performance.now();
    try {
      const result = await ipc.connectorCall(connectorId, tool, JSON.stringify(parsed));
      const took = Math.round(performance.now() - started);
      setResponse(result);
      setElapsed(took);
      setHistory((current) =>
        [
          {
            id: Date.now(),
            view,
            tool,
            ok: true,
            elapsed: took,
            at: Date.now(),
            args: tool === "configure" ? "Arguments hidden for configure" : args,
            response: result,
          },
          ...current,
        ].slice(0, 12),
      );
      if (connectorId === "google" && (tool.startsWith("sign_in_") || tool === "clear_session")) {
        const [nextStatus, nextSignIn] = await Promise.all([
          ipc.connectorStatus("google").catch(() => null),
          ipc.connectorSignInStatus("google").catch(() => null),
        ]);
        if (nextStatus) setStatus(nextStatus);
        if (nextSignIn) setSignIn(nextSignIn);
      }
    } catch (caught) {
      const message = readableError(caught);
      const took = Math.round(performance.now() - started);
      setError(message);
      setElapsed(took);
      setHistory((current) =>
        [
          {
            id: Date.now(),
            view,
            tool,
            ok: false,
            elapsed: took,
            at: Date.now(),
            args: tool === "configure" ? "Arguments hidden for configure" : args,
            response: message,
          },
          ...current,
        ].slice(0, 12),
      );
    } finally {
      setBusy(false);
    }
  }, [args, connectorId, tool, view]);

  const openHistory = (item: HistoryItem) => {
    if (viewConnector(item.view) !== connectorId) setStatus(null);
    if (item.view === "vklass") setSignIn(null);
    setView(item.view);
    setTool(item.tool);
    setArgs(item.args);
    setResponse(item.response);
    setElapsed(item.elapsed);
    setError(item.ok ? null : item.response);
    setSignInError(null);
  };

  return (
    <>
      <aside className="sidebar" aria-label="Connector tools" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Connector</h2>
            <span className="org-dot" data-state={dotState} />
          </header>
          <label className="field connector-picker">
            <span className="field-label">Connector</span>
            <select
              className="field-input"
              value={view}
              onChange={(event) => changeView(event.target.value as ViewKey)}
              disabled={busy || signInBusy || signInOpen}
            >
              <option value="vklass">Vklass</option>
              <option value="google-classroom">Google Classroom</option>
              <option value="google-gmail">Google Gmail</option>
            </select>
          </label>
          <p className="sidebar-empty">
            {connectorId === "google"
              ? "Read-only Gmail and Classroom views. Sign in from the panel."
              : "All connector tools. Destructive calls ask first."}
          </p>
          <nav className="connector-tools" aria-label="Connector tools">
            {tools.map((item) => (
              <button
                key={item.name}
                className="connector-tool"
                aria-current={tool === item.name ? "true" : undefined}
                onClick={() => chooseTool(item.name)}
              >
                <span>{item.name}</span>
                <small>{item.hint}</small>
              </button>
            ))}
          </nav>
          <div className="sidebar-foot">
            <span className="page-date">{statusLabel}</span>
          </div>
        </div>
      </aside>

      <section className="stage">
        <header className="topbar">
          <div className="crumbs">
            <span className="crumbs-here">Connector {"\u00b7"} {viewLabel(view)}</span>
          </div>
          <div className="save">
            <span className="org-status">
              <span className="org-dot" data-state={dotState} />
              {statusLabel}
            </span>
            <button className="btn btn-quiet" onClick={reset} disabled={busy}>
              Reset args
            </button>
          </div>
        </header>

        <div className="stage-scroll">
          <div className="connector">
            <div className="org-head">
              <div>
                <h1 className="org-title">Connector</h1>
                <p className="org-sub">
                  Send any command to {viewLabel(view)} and inspect the raw answer.
                </p>
              </div>
              <span className="org-meta">{status?.message ?? "No secrets are logged."}</span>
            </div>

            <ConnectorSetup
              requirements={requirements}
              checking={checking}
              onCheckAgain={() => void checkRequirements()}
              installs={installs}
              onInstall={(id) => void install(id)}
              onRemove={(id) => void remove(id)}
            />

            {connectorId === "google" && (
              <GoogleSessionPanel
                status={status}
                signIn={signIn}
                busy={signInBusy}
                error={signInError}
                onStart={() => void startSignIn()}
                onFinish={() => void finishSignIn()}
                onCancel={() => void cancelSignIn()}
                onSignOut={() => void signOutGoogle()}
              />
            )}

            <div className="connector-editor">
              <div className="connector-row">
                <label className="field">
                  <span className="field-label">Tool</span>
                  <select
                    className="field-input"
                    value={tool}
                    onChange={(event) => chooseTool(event.target.value)}
                    disabled={busy}
                  >
                    {tools.map((item) => (
                      <option key={item.name} value={item.name}>
                        {item.name}
                      </option>
                    ))}
                  </select>
                </label>
                <button
                  className="btn btn-primary"
                  onClick={() => void send()}
                  disabled={busy || signInBusy || signInOpen}
                >
                  <Icon name="terminal" />
                  {busy ? "Running..." : "Send"}
                </button>
              </div>
              <label className="field">
                <span className="field-label">Arguments (JSON)</span>
                <textarea
                  className="field-input connector-args"
                  value={args}
                  onChange={(event) => setArgs(event.target.value)}
                  spellCheck={false}
                  rows={9}
                  disabled={busy}
                />
              </label>
              <p className="org-meta">
                {connectorId === "google"
                  ? "Read-only. Google results may contain personal data; Horus does not write them to disk. Destructive calls ask first."
                  : "All connector tools are available. Destructive calls ask first; configure arguments are never kept in history."}
              </p>
            </div>

            <div className="connector-result" aria-live="polite">
              <div className="connector-result-head">
                <strong>Response</strong>
                {elapsed !== null && <span className="org-meta">{elapsed} ms</span>}
              </div>
              {error ? (
                <pre className="connector-response" data-state="error">
                  {error}
                </pre>
              ) : response ? (
                <pre className="connector-response">{response}</pre>
              ) : (
                <p className="org-empty">Run a tool to see its answer here.</p>
              )}
            </div>

            {history.length > 0 && (
              <section className="connector-history">
                <h2 className="field-label">Recent calls</h2>
                <ul>
                  {history.map((item) => (
                    <li key={item.id}>
                      <button
                        className="connector-history-item"
                        data-ok={item.ok}
                        onClick={() => openHistory(item)}
                        disabled={signInOpen}
                      >
                        <span>{item.tool}</span>
                        <span>
                          {viewLabel(item.view)} {"\u00b7"} {item.ok ? "ok" : "error"} {"\u00b7"}{" "}
                          {item.elapsed} ms {"\u00b7"}{" "}
                          {new Intl.DateTimeFormat("sv-SE", {
                            hour: "2-digit",
                            minute: "2-digit",
                            second: "2-digit",
                          }).format(item.at)}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </div>
        </div>
      </section>
    </>
  );
}
