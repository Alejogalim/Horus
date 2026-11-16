import { useCallback, useEffect, useMemo, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { Icon } from "../../components/Icon";
import { EXPERIMENTAL_OFF_HINT, readableConnectorError } from "../../lib/experimental";
import { GoogleSessionPanel, SIGN_IN_POLLING } from "../connector/GoogleSession";
import { VklassSignIn } from "../vklass/VklassSignIn";
import {
  IpcCallError,
  ipc,
  type ConnectorStatus,
  type MailMessage,
  type MailNotification,
  type MailStatus,
  type OrganizerSource,
  type SignInStatus,
} from "../../lib/ipc";

const REFRESH_MS = 60_000;
const SIGN_IN_POLL_MS = 2_000;

type Tab = "updates" | "messages";
type SourceFilter = "all" | "vklass" | "gmail";

function readableError(error: unknown): string {
  if (error instanceof IpcCallError) return readableConnectorError(error.message);
  return "The source could not be reached.";
}

function whenLabel(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.valueOf())) return "";
  return new Intl.DateTimeFormat("sv-SE", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
    timeZone: "Europe/Stockholm",
  }).format(date);
}

function lastSyncLabel(status: MailStatus | null): string {
  if (!status?.lastOkAt) return "Never synced";
  return `Synced ${new Intl.DateTimeFormat("sv-SE", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(status.lastOkAt))}`;
}

function sourceName(source: SourceFilter): string {
  if (source === "gmail") return "Gmail";
  if (source === "vklass") return "Vklass";
  return "your sources";
}

function filterLabel(filter: SourceFilter): string {
  if (filter === "gmail") return "Gmail";
  if (filter === "vklass") return "Vklass";
  return "All";
}

function statusText(
  status: MailStatus | null,
  connector: ConnectorStatus | null,
  filter: SourceFilter,
  gmail: ConnectorStatus | null,
  vklass: ConnectorStatus | null,
  connectorsEnabled: boolean,
): string {
  if (!connectorsEnabled) return "Connectors are off";
  if (filter === "all") {
    if (status?.status === "syncing") return "Syncing\u2026";
    if (status?.status === "error") return "Last sync failed";
    if (status?.status === "needs_auth") return "Sign in to a source";
    if (
      (vklass?.available && !vklass.hasSession) ||
      (gmail?.available && !gmail.hasSession)
    ) {
      return "Sign in to a source";
    }
    return status?.lastOkAt ? "Ready" : "Ready to sync";
  }
  if (!connector) return "Checking connector\u2026";
  if (!connector.available) return "Connector not installed";
  if (!connector.hasSession) return "Not signed in";
  if (status?.status === "syncing") return "Syncing\u2026";
  if (status?.status === "error") return "Last sync failed";
  if (status?.status === "ready") return "Signed in";
  return "Ready to sync";
}

function errorStatus(message: string): ConnectorStatus {
  return {
    available: true,
    configured: false,
    hasSession: false,
    running: false,
    message,
  };
}

export function MailScreen({
  workspace,
  connectorsEnabled,
}: {
  workspace: Workspace;
  connectorsEnabled: boolean;
}) {
  const { report, sidebarOpen } = workspace;
  const [tab, setTab] = useState<Tab>("updates");
  const [filter, setFilter] = useState<SourceFilter>("all");
  const [notifications, setNotifications] = useState<MailNotification[]>([]);
  const [messages, setMessages] = useState<MailMessage[]>([]);
  const [sources, setSources] = useState<OrganizerSource[]>([]);
  const [status, setStatus] = useState<MailStatus | null>(null);
  const [vklass, setVklass] = useState<ConnectorStatus | null>(null);
  const [gmail, setGmail] = useState<ConnectorStatus | null>(null);
  const [signIn, setSignIn] = useState<SignInStatus | null>(null);
  const [signInBusy, setSignInBusy] = useState(false);
  const [signInError, setSignInError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const selectedSource = filter === "all" ? null : filter;

  const refresh = useCallback(
    async (quiet = false) => {
      try {
        const [nextNotifications, nextMessages, nextStatus, nextSources, nextVklass, nextGmail] =
          await Promise.all([
            ipc.mailNotifications(selectedSource),
            ipc.mailMessages(selectedSource),
            ipc.mailStatus(selectedSource),
            ipc.sourceList(),
            ipc.connectorStatus("vklass").catch((error: unknown) =>
              errorStatus(readableError(error)),
            ),
            ipc.connectorStatus("google").catch((error: unknown) =>
              errorStatus(readableError(error)),
            ),
          ]);
        setNotifications(nextNotifications);
        setMessages(nextMessages);
        setStatus(nextStatus);
        setSources(nextSources);
        setVklass(nextVklass);
        setGmail(nextGmail);
      } catch {
        if (!quiet) report("Mail couldn't be loaded. Lock and unlock the vault to try again.");
      } finally {
        setLoading(false);
      }
    },
    [report, selectedSource],
  );

  useEffect(() => {
    const initial = window.setTimeout(() => void refresh(), 0);
    const timer = window.setInterval(() => void refresh(true), REFRESH_MS);
    return () => {
      window.clearTimeout(initial);
      window.clearInterval(timer);
    };
  }, [refresh]);

  useEffect(() => {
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
  }, []);

  const signInPolling = Boolean(signIn && SIGN_IN_POLLING.has(signIn.state));
  useEffect(() => {
    if (!signInPolling) return;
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
  }, [signInPolling]);

  const sync = useCallback(async () => {
    if (!connectorsEnabled) {
      report(EXPERIMENTAL_OFF_HINT);
      return;
    }
    setBusy(true);
    const sources: Array<"vklass" | "gmail"> =
      filter === "all" ? ["vklass", "gmail"] : [filter];
    const parts: string[] = [];
    let firstError: string | null = null;
    try {
      for (const source of sources) {
        try {
          const result = await ipc.mailSyncSource(source);
          const counts: string[] = [];
          if (source === "vklass" && result.notifications > 0) {
            counts.push(
              result.notifications === 1 ? "1 update" : `${result.notifications} updates`,
            );
          }
          counts.push(result.messages === 1 ? "1 message" : `${result.messages} messages`);
          parts.push(`${counts.join(" and ")} from ${sourceName(source)}`);
        } catch (error) {
          if (!firstError) firstError = readableError(error);
        }
      }
      if (firstError) report(firstError);
      else report(`Synced ${parts.join(", ")}.`);
      await refresh(true);
    } finally {
      setBusy(false);
    }
  }, [connectorsEnabled, filter, refresh, report]);

  const startSignIn = async () => {
    setSignInBusy(true);
    setSignInError(null);
    try {
      setSignIn(await ipc.connectorSignInStart("google"));
    } catch (error) {
      setSignInError(readableError(error));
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
      } else {
        report("Signed in to Google.");
      }
      await refresh(true);
    } catch (error) {
      setSignInError(readableError(error));
    } finally {
      setSignInBusy(false);
    }
  };

  const cancelSignIn = async () => {
    setSignInBusy(true);
    setSignInError(null);
    try {
      setSignIn(await ipc.connectorSignInCancel("google"));
      await refresh(true);
    } catch (error) {
      setSignInError(readableError(error));
    } finally {
      setSignInBusy(false);
    }
  };

  const signOutVklass = async () => {
    setBusy(true);
    try {
      const next = await ipc.vklassSignOut(true);
      setVklass(next);
      report("Signed out of Vklass.");
      await refresh(true);
    } catch (error) {
      report(readableError(error));
    } finally {
      setBusy(false);
    }
  };

  const markAll = async () => {
    setBusy(true);
    try {
      await ipc.mailMarkAllSeen();
      setNotifications((current) => current.map((item) => ({ ...item, seen: true })));
      setMessages((current) => current.map((item) => ({ ...item, unread: false })));
      await refresh(true);
    } catch (error) {
      report(readableError(error));
    } finally {
      setBusy(false);
    }
  };

  const openNotification = (notification: MailNotification) => {
    if (!notification.seen) {
      setNotifications((current) =>
        current.map((item) => (item.id === notification.id ? { ...item, seen: true } : item)),
      );
      void ipc.mailMarkNotificationSeen(notification.id).catch((error: unknown) => {
        report(readableError(error));
      });
    }
    if (notification.url) {
      void ipc.organizerOpenUrl(notification.url).catch((error: unknown) => {
        report(readableError(error));
      });
    }
  };

  const openMessage = (message: MailMessage) => {
    if (message.unread) {
      setMessages((current) =>
        current.map((item) => (item.id === message.id ? { ...item, unread: false } : item)),
      );
      void ipc.mailMarkMessageSeen(message.id).catch((error: unknown) => {
        report(readableError(error));
      });
    }
    if (message.url) {
      void ipc.organizerOpenUrl(message.url).catch((error: unknown) => {
        report(readableError(error));
      });
    }
  };

  const setHidden = async (source: OrganizerSource, hidden: boolean) => {
    setBusy(true);
    try {
      await ipc.sourceSetHidden(source.id, hidden);
      report(
        hidden
          ? `${source.name} is now hidden from apps.`
          : `${source.name} is now visible to apps with the mail scope.`,
      );
      await refresh(true);
    } catch (error) {
      report(readableError(error));
    } finally {
      setBusy(false);
    }
  };

  const connector = filter === "gmail" ? gmail : filter === "vklass" ? vklass : null;
  const unreadTotal = (status?.unreadNotifications ?? 0) + (status?.unreadMessages ?? 0);
  const vklassSignedOut = Boolean(vklass?.available && !vklass.hasSession);
  const gmailSignedOut = Boolean(gmail?.available && !gmail.hasSession);
  const showVklassSignIn = connectorsEnabled && filter !== "gmail" && vklassSignedOut;
  const showGmailSignIn = connectorsEnabled && filter !== "vklass" && gmailSignedOut;
  const connectorMissing =
    filter === "gmail"
      ? gmail && !gmail.available
      : filter === "vklass"
        ? vklass && !vklass.available
        : (vklass && !vklass.available) || (gmail && !gmail.available);
  const dotState =
    filter === "all"
      ? status?.status === "error" || status?.status === "needs_auth"
        ? "error"
        : status?.lastOkAt
          ? "ok"
          : "idle"
      : !connector?.hasSession
        ? "idle"
        : status?.status === "error"
          ? "error"
          : "ok";

  const visible = useMemo(
    () => (tab === "updates" ? notifications : messages),
    [messages, notifications, tab],
  );

  const emptyMessage = useMemo(() => {
    if (tab === "updates") {
      if (filter === "gmail") return "Gmail has no updates; check Messages.";
      if (filter === "all") return "No updates yet.";
      return "No Vklass updates yet.";
    }
    if (filter === "gmail") return "No Gmail messages yet.";
    if (filter === "vklass") return "No Vklass messages yet.";
    return "No messages yet.";
  }, [filter, tab]);

  return (
    <>
      <aside className="sidebar" aria-label="Mail" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Mail</h2>
            {!loading && unreadTotal > 0 && <span className="sidebar-count">{unreadTotal}</span>}
          </header>
          <p className="sidebar-empty">
            Notifications and message threads from Vklass and Gmail, kept in this vault.
          </p>
          <nav className="mail-source-filter" aria-label="Mail sources">
            {(["all", "vklass", "gmail"] as const).map((source) => (
              <button
                key={source}
                className="mail-source-filter-btn"
                aria-pressed={filter === source}
                onClick={() => setFilter(source)}
              >
                {filterLabel(source)}
              </button>
            ))}
          </nav>
          <nav className="mail-side-tabs" aria-label="Mail views">
            <button
              className="mail-side-tab"
              aria-current={tab === "updates" ? "true" : undefined}
              onClick={() => setTab("updates")}
            >
              Updates
              {status?.unreadNotifications ? <span>{status.unreadNotifications}</span> : null}
            </button>
            <button
              className="mail-side-tab"
              aria-current={tab === "messages" ? "true" : undefined}
              onClick={() => setTab("messages")}
            >
              Messages
              {status?.unreadMessages ? <span>{status.unreadMessages}</span> : null}
            </button>
          </nav>
          <div className="sidebar-foot">
            <span className="page-date">{lastSyncLabel(status)}</span>
          </div>
        </div>
      </aside>

      <section className="stage">
        <header className="topbar">
          <div className="crumbs">
            <span className="crumbs-here">Mail</span>
          </div>
          <div className="save">
            <span className="org-status">
              <span className="org-dot" data-state={dotState} />
              {statusText(status, connector, filter, gmail, vklass, connectorsEnabled)}
            </span>
            <button
              className="btn btn-quiet"
              onClick={() => void markAll()}
              disabled={busy || unreadTotal === 0}
              title="Mark every update and message as read"
            >
              Mark all read
            </button>
            <button
              className="btn btn-quiet"
              onClick={() => void sync()}
              disabled={
                busy ||
                (filter === "gmail" ? !gmail?.available : filter === "vklass" ? !vklass?.available : false)
              }
              title="Fetch notifications and messages now"
            >
              <Icon name="restore" />
              Sync
            </button>
          </div>
        </header>

        <div className="stage-scroll">
          <div className="mail">
            <div className="org-head">
              <div>
                <h1 className="org-title">Mail</h1>
                <p className="org-sub">
                  Vklass notices and Gmail threads, kept in this vault.
                </p>
              </div>
              <span className="org-meta">{lastSyncLabel(status)}</span>
            </div>

            {filter !== "all" && connector && (
              <div className="org-source">
                <div className="org-source-name">
                  <span className="org-dot" data-state={dotState} />
                  <strong>{filterLabel(filter)}</strong>
                  <span className="org-meta">
                    {statusText(status, connector, filter, gmail, vklass, connectorsEnabled)}
                  </span>
                </div>
                <div className="org-actions">
                  {(() => {
                    const row = sources.find((source) => source.id === filter);
                    return row ? (
                      <label className="org-toggle">
                        <input
                          type="checkbox"
                          checked={row.hiddenFromApps}
                          disabled={busy}
                          onChange={(event) => void setHidden(row, event.target.checked)}
                        />
                        <span>Hidden from apps</span>
                      </label>
                    ) : null;
                  })()}
                  {filter === "vklass" && vklass?.hasSession && (
                    <button
                      className="btn btn-quiet"
                      onClick={() => void signOutVklass()}
                      disabled={busy}
                    >
                      Sign out
                    </button>
                  )}
                </div>
              </div>
            )}

            {connectorMissing && (
              <p className="org-note">
                A connector needed for this source isn't installed for this build. Set its
                {" "}
                <code>HORUS_*_CONNECTOR_DIR</code> variable or install it in the app resources.
              </p>
            )}

            {!connectorsEnabled && <p className="org-note">{EXPERIMENTAL_OFF_HINT}</p>}

            {showVklassSignIn && (
              <VklassSignIn
                busy={busy}
                onBusy={setBusy}
                onError={report}
                onSignedIn={async (next) => {
                  setVklass(next);
                  report("Signed in to Vklass.");
                  await sync();
                }}
              />
            )}

            {showGmailSignIn && (
              <GoogleSessionPanel
                compact
                status={gmail}
                signIn={signIn}
                busy={signInBusy}
                error={signInError}
                onStart={() => void startSignIn()}
                onFinish={() => void finishSignIn()}
                onCancel={() => void cancelSignIn()}
              />
            )}

            {connectorsEnabled && (status?.statusMessage || connector?.message) && (
              <p className="org-error" role="status">
                {status?.statusMessage ?? connector?.message}
              </p>
            )}

            <div className="mail-tabs" role="tablist" aria-label="Mail views">
              <button
                role="tab"
                aria-selected={tab === "updates"}
                className="mail-tab"
                onClick={() => setTab("updates")}
              >
                Updates
                {status?.unreadNotifications ? (
                  <span className="mail-tab-count">{status.unreadNotifications}</span>
                ) : null}
              </button>
              <button
                role="tab"
                aria-selected={tab === "messages"}
                className="mail-tab"
                onClick={() => setTab("messages")}
              >
                Messages
                {status?.unreadMessages ? (
                  <span className="mail-tab-count">{status.unreadMessages}</span>
                ) : null}
              </button>
            </div>

            {loading ? (
              <p className="org-empty">Loading mail...</p>
            ) : visible.length === 0 ? (
              <div className="org-empty">
                <Icon name="inbox" />
                <p>{emptyMessage}</p>
                <p className="org-meta">
                  {connector?.hasSession || filter === "all"
                    ? `Sync to fetch the latest from ${sourceName(filter)}.`
                    : "Sign in above, then sync."}
                </p>
              </div>
            ) : tab === "updates" ? (
              <ul className="mail-list">
                {notifications.map((notification) => (
                  <li className="mail-item" key={notification.id} data-unread={!notification.seen}>
                    <button
                      type="button"
                      className="mail-item-main"
                      onClick={() => openNotification(notification)}
                    >
                      <span className="mail-dot" data-unread={!notification.seen} />
                      <span className="mail-item-body">
                        <span className="mail-item-title">
                          <span className="mail-source-badge" data-source={notification.sourceId}>
                            {notification.sourceName}
                          </span>
                          {notification.title}
                        </span>
                        {notification.body && (
                          <span className="mail-item-text">{notification.body}</span>
                        )}
                      </span>
                      <span className="mail-item-meta">
                        <span>{whenLabel(notification.postedAt)}</span>
                        {notification.url && <span className="mail-open">Open</span>}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <ul className="mail-list">
                {messages.map((message) => (
                  <li className="mail-item" key={message.id} data-unread={message.unread}>
                    <button
                      type="button"
                      className="mail-item-main"
                      onClick={() => openMessage(message)}
                    >
                      <span className="mail-dot" data-unread={message.unread} />
                      <span className="mail-item-body">
                        <span className="mail-item-title">
                          <span className="mail-source-badge" data-source={message.sourceId}>
                            {message.sourceName}
                          </span>
                          {message.subject || message.sender || "Message thread"}
                        </span>
                        <span className="mail-item-text">
                          {[message.sender, message.body].filter(Boolean).join(" \u2014 ")}
                        </span>
                      </span>
                      <span className="mail-item-meta">
                        <span>{whenLabel(message.sentAt)}</span>
                        {message.hasAttachments && <span className="mail-tag">Attachment</span>}
                        {message.url && <span className="mail-open">Open</span>}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </section>
    </>
  );
}
