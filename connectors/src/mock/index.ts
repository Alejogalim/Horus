/**
 * A fake connector with made-up events. It is the reference implementation of
 * the contract: copy this folder to start a real one. Horus also uses it to
 * build and test the Organizer before any real connector exists.
 */
import { serveConnector } from "../connector.ts";
import type { Course, Event, Message } from "../contract.ts";

/** Set by `configure`. A real connector keeps its link or token here, in memory only. */
let studentName = "";

function addDays(date: string, days: number): string {
  const next = new Date(`${date}T00:00:00Z`);
  next.setUTCDate(next.getUTCDate() + days);
  return next.toISOString().slice(0, 10);
}

/** A fixed week, repeated: two lessons on weekdays, a test on Wednesdays, a deadline on Fridays. */
function eventsOn(date: string): Event[] {
  const weekday = new Date(`${date}T00:00:00Z`).getUTCDay();
  if (weekday === 0 || weekday === 6) return [];
  const events: Event[] = [
    {
      external_id: `mock-${date}-math`,
      title: "Mathematics AA HL",
      all_day: false,
      start: `${date}T08:15:00+01:00`,
      end: `${date}T09:35:00+01:00`,
      kind: "class",
      location: "Room B204",
    },
    {
      external_id: `mock-${date}-physics`,
      title: "Physics HL",
      all_day: false,
      start: `${date}T10:00:00+01:00`,
      end: `${date}T11:20:00+01:00`,
      kind: "class",
      location: "Lab 2",
    },
  ];
  if (weekday === 3) {
    events.push({
      external_id: `mock-${date}-test`,
      title: "Chemistry test: equilibrium",
      all_day: false,
      start: `${date}T13:00:00+01:00`,
      end: `${date}T14:30:00+01:00`,
      kind: "exam",
    });
  }
  if (weekday === 5) {
    events.push({
      external_id: `mock-${date}-deadline`,
      title: "TOK essay draft",
      all_day: true,
      start: date,
      end: addDays(date, 1),
      kind: "deadline",
      description: studentName ? `Hand in for ${studentName}` : undefined,
    });
  }
  return events;
}

serveConnector({
  describe: () => ({
    contract_version: 1,
    id: "mock",
    name: "Mock school",
    fields: [
      { key: "student_name", label: "Student name", secret: false, required: false, help: "Shown in deadlines." },
    ],
    notifications: true,
    messages: true,
    courses: true,
  }),

  configure: ({ settings }) => {
    studentName = settings.student_name ?? "";
    return { ok: true };
  },

  check_auth: () => ({ ok: true }),

  list_events: ({ from, to }) => {
    const events: Event[] = [];
    for (let date = from; date <= to; date = addDays(date, 1)) events.push(...eventsOn(date));
    return { events, covered: { from, to } };
  },

  list_notifications: () => ({
    notifications: [
      {
        external_id: "mock-note-1",
        title: "Physics lab moved to Thursday",
        body: "Bring your lab notebook.",
        posted_at: "2026-11-10T14:05:00+01:00",
      },
    ],
  }),

  list_messages: () => {
    const messages: Message[] = [
      {
        external_id: "mock-thread-1",
        thread_id: "mock-thread-1",
        sender: "Alexia Mady",
        subject: "Business Management / Monday Class",
        body: "Bring your SL Paper 2 preparation.",
        sent_at: "2026-11-13T14:03:00+01:00",
        unread: false,
      },
    ];
    return { messages };
  },

  list_courses: () => {
    const courses: Course[] = [
      { external_id: "mock-course-1", name: "Mathematics AA HL" },
      { external_id: "mock-course-2", name: "Physics HL" },
    ];
    return { courses };
  },
});
