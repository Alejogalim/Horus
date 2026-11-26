import { useCallback, useEffect, useMemo, useState } from "react";
import type { Workspace } from "../../app/Shell";
import { Icon } from "../../components/Icon";
import { EXPERIMENTAL_OFF_HINT, readableConnectorError } from "../../lib/experimental";
import { VklassSignIn } from "../vklass/VklassSignIn";
import {
  cellEvents,
  coversDay,
  monthGrid,
  nextMonth,
  prevMonth,
  weekDays,
} from "./calendarGrid";
import { dayStart } from "./calendarGrid";
import {
  CALENDAR_VIEWS,
  readView,
  sourceSlot,
  writeView,
  type CalendarView,
} from "./organizerViews";
import { requestOpenPage, setEventTitles } from "../../lib/pageTitles";
import {
  IpcCallError,
  ipc,
  type ConnectorStatus,
  type OrganizerChange,
  type OrganizerEvent,
  type OrganizerSource,
  type Page,
} from "../../lib/ipc";

const REFRESH_MS = 60_000;
/** Upcoming events the `[[` menu and the linked-pages panel read. */
const UPCOMING_LINK_LIMIT = 30;
const DAYS_BACK = 7;
const DAYS_AHEAD = 60;
/// The most chips a month cell draws before it counts the rest.
const MONTH_CELL_LIMIT = 3;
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

function shortDayLabel(iso: string): string {
  return new Intl.DateTimeFormat("sv-SE", {
    day: "numeric",
    month: "short",
  }).format(dateOf(iso));
}

function weekLabel(iso: string): string {
  const days = weekDays(iso);
  const first = days[0] ?? iso;
  const last = days[6] ?? iso;
  return `${shortDayLabel(first)} – ${shortDayLabel(last)}`;
}

function monthLabel(iso: string): string {
  return new Intl.DateTimeFormat("sv-SE", {
    month: "long",
    year: "numeric",
  }).format(dateOf(iso));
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
  focusEvent,
  onFocusEvent,
}: {
  workspace: Workspace;
  connectorsEnabled: boolean;
  /** An event a `[[event]]` link asked to open; null clears it. */
  focusEvent: string | null;
  onFocusEvent: (eventId: string | null) => void;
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
  const [view, setView] = useState<CalendarView>(() => readView());
  const [anchor, setAnchor] = useState(() => isoDate(0));
  const [selected, setSelected] = useState<string | null>(null);
  const [hiddenSources, setHiddenSources] = useState<string[]>([]);
  /** Pages whose text links the focused event, with their titles. */
  const [linkedPages, setLinkedPages] = useState<Page[]>([]);
  const [showLinked, setShowLinked] = useState(false);

  // The event a `[[event]]` link asked to open stays selected until the owner
  // picks something else themselves — no effect mirrors it into state.
  const selectEvent = useCallback(
    (eventId: string | null) => {
      setSelected(eventId);
      setShowLinked(eventId !== null);
      if (eventId === null) {
        setLinkedPages([]);
      }
      if (focusEvent !== null) {
        onFocusEvent(null);
      }
    },
    [focusEvent, onFocusEvent],
  );
  // While a link focus is pending it IS the selection; after the owner's own
  // pick clears it, the local state rules.
  const activeSelection = focusEvent ?? selected;

  const changeView = useCallback((next: CalendarView) => {
    setView(next);
    writeView(next);
  }, []);

  const refresh = useCallback(
    async (quiet = false) => {
      try {
        const [nextEvents, nextSources, nextStatus, nextChanges, upcoming] = await Promise.all([
          ipc.organizerEventsAll(range.from, range.to),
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
          ipc.organizerEventList(UPCOMING_LINK_LIMIT).catch(() => []),
        ]);
        setEvents(nextEvents);
        setSources(nextSources);
        setChanges(nextChanges);
        // Titles for `[[event]]` links everywhere in the app, live with syncs.
        setEventTitles(upcoming.map((event) => ({ id: event.id, title: event.title })));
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

  // Pages whose text links the selected event, refetched when it changes.
  // The effect body starts no state: the fetch lands in a callback.
  const linkedEventId = activeSelection;
  useEffect(() => {
    if (!linkedEventId) return;
    let cancelled = false;
    ipc
      .eventBacklinks(linkedEventId)
      .then((pages) => {
        if (!cancelled) setLinkedPages(pages);
      })
      .catch(() => {
        if (!cancelled) setLinkedPages([]);
      });
    return () => {
      cancelled = true;
    };
  }, [linkedEventId]);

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

  // Sources with something in the loaded window, in the sidebar's order.
  const knownSources = useMemo(() => {
    const ids = new Set(
      events.map((event) => event.source ?? "").filter((name) => name !== ""),
    );
    const byId = new Map(sources.map((row) => [row.id, row]));
    const rows: OrganizerSource[] = [];
    for (const id of ids) {
      const found = byId.get(id);
      rows.push(
        found ?? {
          id,
          name: id,
          status: "ready",
          statusMessage: null,
          lastSyncAt: null,
          lastOkAt: null,
          hiddenFromApps: false,
        },
      );
    }
    return rows.sort((a, b) => {
      if (a.id === VKLASS_SOURCE_ID) return -1;
      if (b.id === VKLASS_SOURCE_ID) return 1;
      return a.name.localeCompare(b.name);
    });
  }, [events, sources]);

  const filtered = useMemo(() => {
    if (hiddenSources.length === 0) return events;
    const off = new Set(hiddenSources);
    return events.filter((event) => !off.has(event.source ?? ""));
  }, [events, hiddenSources]);

  const groups = useMemo(() => {
    const byDate = new Map<string, OrganizerEvent[]>();
    for (const event of filtered) {
      if (!byDate.has(event.startDate)) byDate.set(event.startDate, []);
      byDate.get(event.startDate)!.push(event);
    }
    return [...byDate.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [filtered]);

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

  const stepLabel = useMemo(
    () => (view === "month" ? monthLabel(anchor) : view === "week" ? weekLabel(anchor) : ""),
    [view, anchor],
  );

  const slotOf = useCallback(
    (name: string): number =>
      sourceSlot({
        id: name,
        name,
        status: "ready",
        statusMessage: null,
        lastSyncAt: null,
        lastOkAt: null,
        hiddenFromApps: false,
      }),
    [],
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
            Every source's events for the next two months. Sign in from the main panel.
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
              <p className="org-sub">Your schedule, kept in this vault.</p>
            </div>
            <span className="org-meta">{lastSyncLabel(source)}</span>
          </div>

          <div className="org-sources">
            {rows.map((row) => (
              <div className="org-source" key={row.id} data-hidden={row.hiddenFromApps}>
                <div className="org-source-name">
                  <span
                    className={`org-swatch-${sourceSlot(row)}`}
                    aria-hidden="true"
                  />
                  {row.id === VKLASS_SOURCE_ID && (
                    <span className="org-dot" data-state={dotState} />
                  )}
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

          {activeSelection && linkedPages.length > 0 && (
            <div className="org-changes">
              <button
                className="btn btn-quiet org-changes-toggle"
                onClick={() => setShowLinked((open) => !open)}
                aria-expanded={showLinked}
              >
                <Icon name="organizer" />
                Linked pages ({linkedPages.length})
              </button>
              {showLinked && (
                <ul className="org-changes-list">
                  {linkedPages.map((page) => (
                    <li className="org-change" key={page.id}>
                      <span className="org-change-kind">Page</span>
                      <button
                        className="org-change-line org-linked-page"
                        onClick={() => requestOpenPage(page.id)}
                      >
                        {page.title || "Untitled"}
                      </button>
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

          <div className="org-viewbar">
            <div className="org-tabs" role="tablist" aria-label="Calendar views">
              {CALENDAR_VIEWS.map((candidate) => (
                <button
                  key={candidate.id}
                  role="tab"
                  aria-selected={view === candidate.id}
                  className="org-tab"
                  onClick={() => changeView(candidate.id)}
                >
                  {candidate.label}
                </button>
              ))}
            </div>
            {view !== "list" && (
              <div className="org-step">
                <button
                  className="btn btn-quiet org-step-btn"
                  onClick={() =>
                    setAnchor(view === "month" ? prevMonth(anchor) : dayStart(anchor, -7))
                  }
                  title={view === "month" ? "Previous month" : "Previous week"}
                >
                  ‹
                </button>
                <span className="org-step-label">{stepLabel}</span>
                <button
                  className="btn btn-quiet org-step-btn"
                  onClick={() =>
                    setAnchor(view === "month" ? nextMonth(anchor) : dayStart(anchor, 7))
                  }
                  title={view === "month" ? "Next month" : "Next week"}
                >
                  ›
                </button>
                <button
                  className="btn btn-quiet org-step-btn"
                  onClick={() => setAnchor(today)}
                  title="Back to today"
                >
                  Today
                </button>
              </div>
            )}
            {knownSources.length > 1 && (
              <div className="org-filter" aria-label="Filter by source">
                {knownSources.map((row) => (
                  <label className="org-filter-item" key={row.id}>
                    <input
                      type="checkbox"
                      checked={!hiddenSources.includes(row.id)}
                      onChange={(event) =>
                        setHiddenSources((current) =>
                          event.target.checked
                            ? current.filter((id) => id !== row.id)
                            : [...current, row.id],
                        )
                      }
                    />
                    <span className={`org-swatch-${sourceSlot(row)}`} aria-hidden="true" />
                    <span>{row.name}</span>
                  </label>
                ))}
              </div>
            )}
          </div>

          {loading ? (
            <p className="org-empty">Loading the schedule…</p>
          ) : view === "week" ? (
            <WeekGrid
              anchor={anchor}
              events={filtered}
              today={today}
              selected={activeSelection}
              onSelect={selectEvent}
              onOpen={open}
              slotOf={slotOf}
            />
          ) : view === "month" ? (
            <MonthGrid
              anchor={anchor}
              events={filtered}
              today={today}
              selected={activeSelection}
              onSelect={selectEvent}
              onOpen={open}
              slotOf={slotOf}
            />
          ) : groups.length === 0 ? (
            <div className="org-empty">
              <Icon name="organizer" />
              <p>No events in this window yet.</p>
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
                        data-source={slotOf(event.source ?? "")}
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
                            title="Open in the source"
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

function WeekGrid({
  anchor,
  events,
  today,
  selected,
  onSelect,
  onOpen,
  slotOf,
}: {
  anchor: string;
  events: OrganizerEvent[];
  today: string;
  selected: string | null;
  onSelect: (day: string) => void;
  onOpen: (event: OrganizerEvent) => void;
  slotOf: (source: string) => number;
}) {
  const days = weekDays(anchor);
  return (
    <div className="org-week" role="grid" aria-label="Week view">
      <div className="org-week-head" role="row">
        {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((name) => (
          <span className="org-week-day" key={name} role="columnheader">
            {name}
          </span>
        ))}
      </div>
      <div className="org-week-body">
        {days.map((day) => {
          const cells = cellEvents(events, day);
          return (
            <div
              className="org-week-cell"
              key={day}
              role="gridcell"
              aria-selected={selected === day}
              data-today={day === today}
              data-past={day < today}
            >
              <button
                className="org-week-date"
                onClick={() => onSelect(day)}
                aria-pressed={selected === day}
              >
                {day.slice(8, 10)}
              </button>
              {cells.allDay.length > 0 && (
                <ul className="org-cell-allday" aria-label="All-day events">
                  {cells.allDay.map((event) => (
                    <CellChip key={event.id} event={event} onOpen={onOpen} slotOf={slotOf} />
                  ))}
                </ul>
              )}
              <ul className="org-cell-timed" aria-label="Timed events">
                {cells.timed.map((event) => (
                  <li key={event.id} className="org-cell-row">
                    <span className="org-cell-time">{timeLabel(event)}</span>
                    <CellChip event={event} onOpen={onOpen} slotOf={slotOf} />
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function CellChip({
  event,
  onOpen,
  slotOf,
}: {
  event: OrganizerEvent;
  onOpen: (event: OrganizerEvent) => void;
  slotOf: (source: string) => number;
}) {
  const label = KIND_LABEL[event.kind] ?? "Event";
  const chip = (
    <span className="org-chip" data-kind={event.kind} data-cancelled={event.cancelled} data-source={slotOf(event.source ?? "")}>
      <span className="org-chip-title">{event.title}</span>
      <span className="org-chip-kind">{event.cancelled ? "Cancelled" : label}</span>
    </span>
  );
  if (!event.url) return chip;
  return (
    <button className="org-chip-btn" onClick={() => onOpen(event)} title="Open in the source">
      {chip}
    </button>
  );
}

function MonthGrid({
  anchor,
  events,
  today,
  selected,
  onSelect,
  onOpen,
  slotOf,
}: {
  anchor: string;
  events: OrganizerEvent[];
  today: string;
  selected: string | null;
  onSelect: (day: string) => void;
  onOpen: (event: OrganizerEvent) => void;
  slotOf: (source: string) => number;
}) {
  const rows = monthGrid(anchor);
  const selectedDay = selected;
  const selectedEvents = useMemo(
    () => (selectedDay ? events.filter((event) => coversDay(event, selectedDay)) : []),
    [events, selectedDay],
  );
  return (
    <div className="org-month" aria-label="Month view">
      <div className="org-week-head" role="row">
        {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((name) => (
          <span className="org-week-day" key={name} role="columnheader">
            {name}
          </span>
        ))}
      </div>
      {rows.map((row, index) => (
        <div className="org-month-row" key={index}>
          {row.map((day) =>
            day === null ? (
              <div className="org-month-cell" data-filler="true" key={`fill-${index}`} />
            ) : (
              (() => {
                const dayEvents = events.filter((event) => event.startDate === day);
                const shown = dayEvents.slice(0, MONTH_CELL_LIMIT);
                const more = dayEvents.length - shown.length;
                return (
                  <button
                    className="org-month-cell"
                    key={day}
                    data-today={day === today}
                    data-past={day < today}
                    aria-pressed={selected === day}
                    onClick={() => onSelect(day)}
                  >
                    <span className="org-month-date">{day.slice(8, 10)}</span>
                    <span className="org-month-chips">
                      {shown.map((event) => (
                        <span
                          key={event.id}
                          className="org-chip"
                          data-kind={event.kind}
                          data-cancelled={event.cancelled}
                          data-source={slotOf(event.source ?? "")}
                        >
                          {event.title}
                        </span>
                      ))}
                      {more > 0 && <span className="org-more">+{more} more</span>}
                    </span>
                  </button>
                );
              })()
            ),
          )}
        </div>
      ))}
      {selectedDay && (
        <div className="org-month-detail">
          <h2 className="org-day-title">
            {dayLabel(selectedDay)}
            {selectedDay === today && <span className="org-today">Today</span>}
          </h2>
          {selectedEvents.length === 0 ? (
            <p className="org-meta">Nothing this day.</p>
          ) : (
            <ul className="org-list">
              {selectedEvents.map((event) => (
                <li
                  className="org-event"
                  key={event.id}
                  data-kind={event.kind}
                  data-cancelled={event.cancelled}
                  data-source={slotOf(event.source ?? "")}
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
                      onClick={() => onOpen(event)}
                      title="Open in the source"
                    >
                      Open
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
