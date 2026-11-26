import { useCallback, useEffect, useMemo, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { Icon } from "../../components/Icon";
import { EXPERIMENTAL_OFF_HINT, readableConnectorError } from "../../lib/experimental";
import { VklassSignIn } from "../vklass/VklassSignIn";
import {
  IpcCallError,
  ipc,
  type ConnectorStatus,
  type OrganizerChange,
  type OrganizerEvent,
  type OrganizerSource,
} from "../../lib/ipc";

const REFRESH_MS = 60_000;
const DAYS_BACK = 7;
const DAYS_AHEAD = 60;
/// The school's source id, the one this screen syncs.
const VKLASS_SOURCE_ID = "vklass";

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

function dateOf(iso: string): Date {
  return new Date(`${iso}T12:00:00`);
}

function dayLabel(iso: string): string {
  return new Intl.DateTimeFormat("sv-SE", {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(dateOf(iso));
}

function timeLabel(event: OrganizerEvent): string {
  if (event.allDay) return "All day";
  const format = new Intl.DateTimeFormat("sv-SE", {
    hour: "2-digit",
    minute: "2-digit",
    timeZone: "Europe/Stockholm",
  });
  const start = new Date(event.start);
  if (Number.isNaN(start.valueOf())) return "";
  const sameDay = event.end && event.end.slice(0, 10) === event.start.slice(0, 10);
  if (sameDay && event.end) {
    const end = new Date(event.end);
    if (!Number.isNaN(end.valueOf())) return `${format.format(start)}–${format.format(end)}`;
  }
  return format.format(start);
}

function lastSyncLabel(source: OrganizerSource | null): string {
  if (!source?.lastOkAt) return "Never synced";
  return `Synced ${new Intl.DateTimeFormat("sv-SE", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(source.lastOkAt))}`;
}

const KIND_LABEL: Record<string, string> = {
  class: "Lesson",
  exam: "Test",
  deadline: "Deadline",
  other: "Event",
};

const CHANGE_KIND_LABEL: Record<string, string> = {
  added: "New",
  removed: "Removed",
  moved: "Moved",
  bulk: "Schedule updated",
};

/// One line for the "What changed" list: "Maths moved 10:15 → 13:00, B204".
function changeLine(change: OrganizerChange): string {
  if (change.kind === "bulk") {
    const added = Number(change.from ?? 0);
    const removed = Number(change.to ?? 0);
    return `${added} ${added === 1 ? "event" : "events"} added, ${removed} ${
      removed === 1 ? "event" : "events"
    } removed.`;
  }
  if (change.kind === "moved") {
    return `${change.title ?? "Event"} moved ${change.from ?? ""} → ${change.to ?? ""}`;
  }
  return `${change.title ?? "Event"} ${change.kind === "added" ? "added" : "removed"}`;
}

function statusText(
  source: OrganizerSource | null,
  status: ConnectorStatus | null,
  connectorsEnabled: boolean,
): string {
  if (!connectorsEnabled) return "Connectors are off";
  if (!status) return "Checking connector…";
  if (!status.available) return "Connector not installed";
  if (!status.hasSession) return "Not signed in";
  if (source?.status === "syncing") return "Syncing…";
  if (source?.status === "error") return "Last sync failed";
  if (source?.status === "ready") return "Signed in";
  return "Ready to sync";
}

function readableError(error: unknown): string {
  if (error instanceof IpcCallError) return readableConnectorError(error.message);
  return "Vklass could not be reached.";
}

export function OrganizerScreen({
  workspace,
  connectorsEnabled,
}: {
  workspace: Workspace;
  connectorsEnabled: boolean;
}) {
  const { report, sidebarOpen } = workspace;
  const range = useMemo(() => ({ from: isoDate(-DAYS_BACK), to: isoDate(DAYS_AHEAD) }), []);
  const [events, setEvents] = useState<OrganizerEvent[]>([]);
  const [changes, setChanges] = useState<OrganizerChange[]>([]);
  const [showChanges, setShowChanges] = useState(false);
  const [source, setSource] = useState<OrganizerSource | null>(null);
  const [sources, setSources] = useState<OrganizerSource[]>([]);
  const [status, setStatus] = useState<ConnectorStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(
    async (quiet = false) => {
      try {
        const [nextEvents, nextSources, nextStatus, nextChanges] = await Promise.all([
          ipc.organizerEvents(range.from, range.to),
          ipc.sourceList(),
          ipc.vklassStatus().catch((error: unknown) => {
            if (error instanceof IpcCallError) {
              return {
                available: true,
                configured: false,
                hasSession: false,
                running: false,
                message: error.message,
              } satisfies ConnectorStatus;
            }
            throw error;
          }),
          ipc.organizerChanges(VKLASS_SOURCE_ID),
        ]);
        setEvents(nextEvents);
        setSources(nextSources);
        setChanges(nextChanges);
        setSource(nextSources.find((candidate) => candidate.id === VKLASS_SOURCE_ID) ?? null);
        setStatus(nextStatus);
      } catch {
        if (!quiet) report("The schedule couldn't be loaded. Lock and unlock the vault to try again.");
      } finally {
        setLoading(false);
      }
    },
    [range.from, range.to, report],
  );

  useEffect(() => {
    // Defer the first load one tick: the effect itself must not trigger the
    // synchronous part of a state update.
    const initial = window.setTimeout(() => void refresh(), 0);
    const timer = window.setInterval(() => void refresh(true), REFRESH_MS);
    return () => {
      window.clearTimeout(initial);
      window.clearInterval(timer);
    };
  }, [refresh]);

  const sync = useCallback(async () => {
    if (!connectorsEnabled) {
      report(EXPERIMENTAL_OFF_HINT);
      return;
    }
    setBusy(true);
    try {
      const result = await ipc.organizerSyncNow();
      report(
        result.events === 1
          ? "Synced 1 Vklass event."
          : `Synced ${result.events} Vklass events.`,
      );
      await refresh(true);
    } catch (error) {
      report(readableError(error));
      await refresh(true);
    } finally {
      setBusy(false);
    }
  }, [connectorsEnabled, refresh, report]);

  const signOut = async () => {
    setBusy(true);
    try {
      const next = await ipc.vklassSignOut(true);
      setStatus(next);
      report("Signed out of Vklass.");
      await refresh(true);
    } catch (error) {
      report(readableError(error));
    } finally {
      setBusy(false);
    }
  };

  const open = (event: OrganizerEvent) => {
    if (!event.url) return;
    void ipc.organizerOpenUrl(event.url).catch((error: unknown) => report(readableError(error)));
  };

  const setHidden = async (next: OrganizerSource, hidden: boolean) => {
    setBusy(true);
    try {
      await ipc.sourceSetHidden(next.id, hidden);
      report(
        hidden
          ? `${next.name} is now hidden from apps.`
          : `${next.name} is now visible to apps with the calendar scope.`,
      );
      await refresh(true);
    } catch (error) {
      report(readableError(error));
    } finally {
      setBusy(false);
    }
  };

  const groups = useMemo(() => {
    const byDate = new Map<string, OrganizerEvent[]>();
    for (const event of events) {
      const list = byDate.get(event.startDate);
      if (list) list.push(event);
      else byDate.set(event.startDate, [event]);
    }
    return [...byDate.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [events]);

  const today = isoDate(0);
  const signedOut = status?.available && !status.hasSession;
  const dotState = !status?.hasSession
    ? "idle"
    : source?.status === "error"
      ? "error"
      : "ok";

  // Every source the vault knows, with the school's at the top.
  const rows = useMemo<OrganizerSource[]>(
    () =>
      [...sources].sort((a, b) => {
        if (a.id === VKLASS_SOURCE_ID) return -1;
        if (b.id === VKLASS_SOURCE_ID) return 1;
        return a.name.localeCompare(b.name);
      }),
    [sources],
  );

  return (
    <>
      <aside className="sidebar" aria-label="Organizer" inert={!sidebarOpen}>
        <div className="sidebar-inner">
          <header className="sidebar-head">
            <h2 className="sidebar-title">Organizer</h2>
            {!loading && <span className="sidebar-count">{events.length}</span>}
          </header>
          <p className="sidebar-empty">
            Vklass events for the next two months. Sign in from the main panel.
          </p>
          <div className="sidebar-foot">
            <span className="page-date">{lastSyncLabel(source)}</span>
          </div>
        </div>
      </aside>

      <section className="stage">
        <header className="topbar">
        <div className="crumbs">
          <span className="crumbs-here">Organizer</span>
        </div>
        <div className="save">
          <span className="org-status">
            <span className="org-dot" data-state={dotState} />
            {statusText(source, status, connectorsEnabled)}
          </span>
          <button
            className="btn btn-quiet"
            onClick={() => void sync()}
            disabled={busy || !status?.available}
            title="Fetch the Vklass schedule now"
          >
            <Icon name="restore" />
            Sync
          </button>
        </div>
      </header>

      <div className="stage-scroll">
        <div className="organizer">
          <div className="org-head">
            <div>
              <h1 className="org-title">Organizer</h1>
              <p className="org-sub">Your Vklass schedule, kept in this vault.</p>
            </div>
            <span className="org-meta">{lastSyncLabel(source)}</span>
          </div>

          <div className="org-sources">
            {rows.map((row) => (
              <div className="org-source" key={row.id} data-hidden={row.hiddenFromApps}>
                <div className="org-source-name">
                  <span className="org-dot" data-state={row.id === VKLASS_SOURCE_ID ? dotState : "ok"} />
                  <strong>{row.name}</strong>
                  <span className="org-meta">
                    {row.id === VKLASS_SOURCE_ID
                      ? row.status === "ready" && status?.hasSession
                        ? "Up to date"
                        : statusText(source, status, connectorsEnabled)
                      : row.hiddenFromApps
                        ? "Hidden from apps"
                        : "Shared with apps"}
                  </span>
                </div>
                <div className="org-actions">
                  <label className="org-toggle">
                    <input
                      type="checkbox"
                      checked={row.hiddenFromApps}
                      disabled={busy}
                      onChange={(event) => void setHidden(row, event.target.checked)}
                    />
                    <span>Hidden from apps</span>
                  </label>
                  {row.id === VKLASS_SOURCE_ID && status?.hasSession && (
                    <button className="btn btn-quiet" onClick={() => void signOut()} disabled={busy}>
                      Sign out
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>

          {changes.length > 0 && (
            <div className="org-changes">
              <button
                className="btn btn-quiet org-changes-toggle"
                onClick={() => setShowChanges((open) => !open)}
                aria-expanded={showChanges}
              >
                <Icon name="organizer" />
                What changed ({changes.length})
              </button>
              {showChanges && (
                <ul className="org-changes-list">
                  {changes.map((change, index) => (
                    <li className="org-change" key={index} data-kind={change.kind}>
                      <span className="org-change-kind">
                        {CHANGE_KIND_LABEL[change.kind] ?? "Changed"}
                      </span>
                      <span className="org-change-line">{changeLine(change)}</span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {status && !status.available && (
            <p className="org-note">
              The Vklass connector isn't installed for this build, so the schedule can't be
              fetched. Set <code>HORUS_VKLASS_CONNECTOR_DIR</code> or install the connector in
              the app resources.
            </p>
          )}

          {signedOut && !connectorsEnabled && (
            <p className="org-note">{EXPERIMENTAL_OFF_HINT}</p>
          )}

          {signedOut && connectorsEnabled && (
            <VklassSignIn
              busy={busy}
              onBusy={setBusy}
              onError={report}
              onSignedIn={async (next) => {
                setStatus(next);
                report("Signed in to Vklass.");
                await sync();
              }}
            />
          )}

          {connectorsEnabled && (source?.statusMessage || status?.message) && (
            <p className="org-error" role="status">
              {source?.statusMessage ?? status?.message}
            </p>
          )}

          {loading ? (
            <p className="org-empty">Loading the schedule…</p>
          ) : groups.length === 0 ? (
            <div className="org-empty">
              <Icon name="organizer" />
              <p>No Vklass events in this window yet.</p>
              <p className="org-meta">
                {status?.hasSession
                  ? "Sync to fetch the next two months."
                  : "Sign in above, then sync to fetch the schedule."}
              </p>
            </div>
          ) : (
            <ol className="org-days">
              {groups.map(([date, dayEvents]) => (
                <li className="org-day" key={date} data-past={date < today}>
                  <h2 className="org-day-title">
                    {dayLabel(date)}
                    {date === today && <span className="org-today">Today</span>}
                  </h2>
                  <ul className="org-list">
                    {dayEvents.map((event) => (
                      <li
                        className="org-event"
                        key={event.id}
                        data-kind={event.kind}
                        data-cancelled={event.cancelled}
                      >
                        <span className="org-time">{timeLabel(event)}</span>
                        <div className="org-body">
                          <span className="org-event-title">{event.title}</span>
                          {(event.location || event.description) && (
                            <span className="org-event-meta">
                              {[event.location, event.description].filter(Boolean).join(" · ")}
                            </span>
                          )}
                        </div>
                        <span className="org-kind">{KIND_LABEL[event.kind] ?? "Event"}</span>
                        {event.cancelled && <span className="org-cancelled">Cancelled</span>}
                        {event.url && (
                          <button
                            className="btn btn-quiet org-open"
                            onClick={() => open(event)}
                            title="Open in Vklass"
                          >
                            Open
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ol>
          )}
        </div>
      </div>
      </section>
    </>
  );
}
