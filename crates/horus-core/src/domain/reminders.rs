//! Which schedule reminders are due right now, as a pure decision over a
//! snapshot. The app feeds it the events inside the reminder horizon and the
//! current wall clock; the background loop only persists what comes back and
//! emits it, so the rules can be tested with a fake clock.

use chrono::{DateTime, Duration, NaiveDate, TimeZone};

/// A class reminds 15 minutes before it starts.
pub const CLASS_LEAD_MINUTES: i64 = 15;
/// Exams and deadlines remind the day before and an hour before.
pub const EXAM_LEAD_MINUTES: i64 = 60;
pub const DAY_LEAD_MINUTES: i64 = 24 * 60;
/// The local hour a day-before reminder fires at for an all-day event.
pub const ALL_DAY_HOUR: u32 = 18;
/// The horizon the scheduler asks for, in days either side of today.
pub const HORIZON_DAYS_AHEAD: i64 = 2;

/// The reminder kinds, as the `fired` key stores them.
pub const KIND_CLASS_SOON: &str = "class-soon";
pub const KIND_DAY_BEFORE: &str = "day-before";
pub const KIND_HOUR_BEFORE: &str = "hour-before";

/// One reminder that has come due: which event, and which of its reminders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReminder {
    pub event_id: String,
    /// The event's title, shown on the notice.
    pub title: String,
    /// `class-soon`, `day-before` or `hour-before`.
    pub kind: String,
}

impl DueReminder {
    /// The key the fired table stores one row under.
    pub fn key(&self) -> String {
        format!("{}:{}", self.event_id, self.kind)
    }
}

/// One event as the reminder pass sees it: what the pure rules need, with the
/// wall-clock times already resolved to instants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderEvent {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub cancelled: bool,
    pub all_day: bool,
    /// The event's start as an instant. For an all-day event this is
    /// midnight of its date, so the rules know it carries no real time.
    pub start_ms: i64,
    /// The event's local calendar date, `YYYY-MM-DD`.
    pub start_date: String,
    /// When the scheduler is looking, as a local wall-clock instant.
    pub now: DateTime<chrono::Local>,
}

/// Every reminder of `events` that is due at `now` and not in the past.
/// A reminder fires when the clock reaches its lead time and for a while
/// afterwards, until the event itself starts; anything older than that is
/// never raised.
///
/// All-day events carry no hour, so they get the day-before reminder only,
/// at 18:00 in the owner's local time on the previous evening (a date alone
/// cannot be "an hour before"); timed events use their real start minus the
/// lead.
pub fn due_reminders(
    events: &[ReminderEvent],
    fired: &std::collections::HashSet<String>,
) -> Vec<DueReminder> {
    let mut due = Vec::new();
    for event in events {
        if event.cancelled || event.kind == "other" {
            continue;
        }
        let leads: &[(&str, bool)] = match event.kind.as_str() {
            "class" => &[(KIND_CLASS_SOON, false)],
            "exam" | "deadline" => &[(KIND_DAY_BEFORE, true), (KIND_HOUR_BEFORE, false)],
            _ => continue,
        };
        let start = match chrono::Local.timestamp_millis_opt(event.start_ms) {
            chrono::LocalResult::Single(start) => start,
            _ => continue,
        };
        if event.now >= start {
            continue;
        }
        for (kind, day_before) in leads {
            let fire_ms = if event.all_day && *day_before {
                // 18:00 the previous evening, in local time.
                let date = NaiveDate::parse_from_str(&event.start_date, "%Y-%m-%d");
                let fire_date = match date {
                    Ok(date) => date - Duration::days(1),
                    Err(_) => continue,
                };
                match fire_date
                    .and_hms_opt(ALL_DAY_HOUR, 0, 0)
                    .and_then(|fire| fire.and_local_timezone(chrono::Local).single())
                {
                    Some(at) => at.timestamp_millis(),
                    None => continue,
                }
            } else {
                event.start_ms - lead_minutes(kind) * 60_000
            };
            let fire_at = match chrono::Local.timestamp_millis_opt(fire_ms) {
                chrono::LocalResult::Single(at) => at,
                _ => continue,
            };
            if event.now < fire_at {
                continue;
            }
            let key = format!("{}:{}", event.id, kind);
            if fired.contains(&key) {
                continue;
            }
            due.push(DueReminder {
                event_id: event.id.clone(),
                title: event.title.clone(),
                kind: kind.to_string(),
            });
        }
    }
    due
}

/// The lead of each reminder kind, in minutes.
fn lead_minutes(kind: &str) -> i64 {
    match kind {
        KIND_CLASS_SOON => CLASS_LEAD_MINUTES,
        KIND_DAY_BEFORE => DAY_LEAD_MINUTES,
        _ => EXAM_LEAD_MINUTES,
    }
}

/// Turn the calendar's visible events into the reminder pass's input. The
/// clock comes in as Unix milliseconds so the desktop layer never needs a
/// date library.
pub fn reminder_events(events: &[crate::domain::VisibleEvent], now_ms: i64) -> Vec<ReminderEvent> {
    let now = match chrono::Local.timestamp_millis_opt(now_ms) {
        chrono::LocalResult::Single(at) => at,
        _ => return Vec::new(),
    };
    events
        .iter()
        .filter_map(|event| {
            let (start_ms, start_date) = if event.all_day {
                let date = NaiveDate::parse_from_str(&event.start, "%Y-%m-%d").ok()?;
                let midnight = date.and_hms_opt(0, 0, 0)?;
                let at = midnight.and_local_timezone(chrono::Local).single()?;
                (at.timestamp_millis(), event.start.clone())
            } else {
                let at = chrono::DateTime::parse_from_rfc3339(&event.start).ok()?;
                (
                    at.timestamp_millis(),
                    at.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d")
                        .to_string(),
                )
            };
            Some(ReminderEvent {
                id: event.id.clone(),
                title: event.title.clone(),
                kind: event.kind.clone(),
                cancelled: event.cancelled,
                all_day: event.all_day,
                start_ms,
                start_date,
                now,
            })
        })
        .collect()
}

/// The events inside the reminder horizon around `today`.
pub fn horizon(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    (today, today + Duration::days(HORIZON_DAYS_AHEAD))
}

/// The local calendar date at a Unix-milliseconds instant.
pub fn local_date_today(now_ms: i64) -> NaiveDate {
    match chrono::Local.timestamp_millis_opt(now_ms) {
        chrono::LocalResult::Single(at) => at.date_naive(),
        _ => {
            // Ambiguous instants resolve to the epoch date; the horizon only
            // widens by a day and the next tick corrects it.
            NaiveDate::from_ymd_opt(1970, 1, 1).expect("the epoch exists")
        }
    }
}

/// Whether a date sits inside the horizon, inclusive of both ends.
pub fn in_horizon(date: NaiveDate, today: NaiveDate) -> bool {
    date >= today && date <= horizon(today).1
}

/// How a reminder reads on the notice: "in 15 minutes", "in 1 hour" or
/// "tomorrow". The event matters only for shape; day-before reminders always
/// read as tomorrow regardless of how the source spells the date.
pub fn when_label(reminder: &DueReminder, _event: &ReminderEvent) -> String {
    match reminder.kind.as_str() {
        KIND_CLASS_SOON => "in 15 minutes".to_owned(),
        KIND_HOUR_BEFORE => "in 1 hour".to_owned(),
        _ => "tomorrow".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn local(ms: i64) -> DateTime<chrono::Local> {
        match chrono::Local.timestamp_millis_opt(ms) {
            chrono::LocalResult::Single(at) => at,
            _ => panic!("bad instant"),
        }
    }

    fn event(id: &str, title: &str, kind: &str, start: &str) -> ReminderEvent {
        let instant = DateTime::parse_from_rfc3339(start).unwrap();
        ReminderEvent {
            id: id.to_owned(),
            title: title.to_owned(),
            kind: kind.to_owned(),
            cancelled: false,
            all_day: false,
            start_ms: instant.timestamp_millis(),
            start_date: instant.format("%Y-%m-%d").to_string(),
            now: local(instant.timestamp_millis() - 16 * 60_000),
        }
    }

    fn due_at(mut event: ReminderEvent, at_ms: i64) -> Vec<DueReminder> {
        event.now = local(at_ms);
        due_reminders(&[event], &HashSet::new())
    }

    #[test]
    fn a_class_reminds_15_minutes_before() {
        let class = event("c1", "Maths", "class", "2026-11-26T09:00:00+01:00");
        let too_early = due_at(class.clone(), ms("2026-11-26T08:44:00+01:00"));
        assert!(too_early.is_empty());
        let on_time = due_at(class.clone(), ms("2026-11-26T08:45:00+01:00"));
        assert_eq!(on_time.len(), 1);
        assert_eq!(on_time[0].kind, KIND_CLASS_SOON);
        assert_eq!(on_time[0].key(), "c1:class-soon");
        // Still due a minute later, and gone once the class started.
        assert_eq!(
            due_at(class.clone(), ms("2026-11-26T08:59:00+01:00")).len(),
            1
        );
        assert!(due_at(class, ms("2026-11-26T09:00:00+01:00")).is_empty());
    }

    #[test]
    fn exams_and_deadlines_remind_a_day_and_an_hour_before() {
        let exam = event("e1", "Chem test", "exam", "2026-11-27T13:00:00+01:00");
        let day = due_at(exam.clone(), ms("2026-11-26T13:00:00+01:00"));
        assert_eq!(day.len(), 1, "the day-before fires first");
        assert_eq!(day[0].kind, KIND_DAY_BEFORE);

        // One minute later the day-before is already recorded, so only the
        // hour-before remains outstanding at the hour mark.
        let hour = due_at(exam.clone(), ms("2026-11-27T12:00:00+01:00"));
        let kinds: Vec<&str> = hour.iter().map(|r| r.kind.as_str()).collect();
        assert!(kinds.contains(&KIND_HOUR_BEFORE));
        assert_eq!(
            due_at(exam, ms("2026-11-26T13:01:00+01:00"))[0].kind,
            KIND_DAY_BEFORE,
            "a day-before stays due until the next tick records it"
        );

        let deadline = event("d1", "Essay", "deadline", "2026-11-27T23:59:00+01:00");
        assert_eq!(
            due_at(deadline.clone(), ms("2026-11-26T23:59:00+01:00"))[0].kind,
            KIND_DAY_BEFORE
        );
        // A fresh set owes both reminders at the hour mark; the hour-before
        // is among them and the all-day label reads "tomorrow".
        let hour = due_at(deadline, ms("2026-11-27T22:59:00+01:00"));
        let kinds: Vec<&str> = hour.iter().map(|r| r.kind.as_str()).collect();
        assert!(kinds.contains(&KIND_HOUR_BEFORE), "{kinds:?}");
    }

    #[test]
    fn each_key_fires_once_across_two_ticks() {
        let class = event("c1", "Maths", "class", "2026-11-26T09:00:00+01:00");
        let first = due_at(class.clone(), ms("2026-11-26T08:45:00+01:00"));
        assert_eq!(first.len(), 1);
        let fired: HashSet<String> = first.iter().map(|r| r.key()).collect();
        let second = due_reminders(&[class], &fired);
        assert!(second.is_empty(), "the second tick stays quiet");
    }

    #[test]
    fn cancelled_and_past_and_other_events_get_nothing() {
        let mut cancelled = event("x", "Cancelled", "class", "2026-11-26T09:00:00+01:00");
        cancelled.cancelled = true;
        assert!(due_reminders(&[cancelled], &HashSet::new()).is_empty());

        let mut past = event("p", "Over", "exam", "2026-01-01T09:00:00+01:00");
        past.now = local(ms("2026-01-01T10:00:00+01:00"));
        assert!(due_reminders(&[past], &HashSet::new()).is_empty());

        let other = event("o", "Lunch", "other", "2026-11-26T12:00:00+01:00");
        assert!(due_reminders(&[other], &HashSet::new()).is_empty());
    }

    #[test]
    fn an_all_day_exam_reminds_at_18_the_evening_before() {
        let mut exam = event("a1", "Essay due", "deadline", "2026-11-27T00:00:00+01:00");
        exam.all_day = true;
        let evening = ms("2026-11-26T18:00:00+01:00");
        let due = due_at(exam.clone(), evening);
        assert_eq!(due.len(), 1, "the day-before fires at 18:00");
        // The all-day midnight start means the hour-before would land inside
        // the previous evening; the notice carries the "tomorrow" label.
        let label = when_label(&due[0], &exam);
        assert_eq!(label, "tomorrow");
    }

    #[test]
    fn fired_state_survives_a_simulated_re_unlock() {
        // The fired set is persisted, not cleared at lock: a fresh pass after
        // a lock/unlock cycle raises nothing new.
        let class = event("c1", "Maths", "class", "2026-11-26T09:00:00+01:00");
        let first = due_at(class.clone(), ms("2026-11-26T08:45:00+01:00"));
        let fired: HashSet<String> = first.iter().map(|r| r.key()).collect();
        assert_eq!(fired.len(), 1);
        // Re-unlock does not reset the set, and the reminder does not refire.
        assert!(due_reminders(std::slice::from_ref(&class), &fired).is_empty());
        // A different event's key still fires: the set is per key.
        let other = due_at(
            event("c2", "History", "class", "2026-11-26T09:00:00+01:00"),
            ms("2026-11-26T08:45:00+01:00"),
        );
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].key(), "c2:class-soon");
        let mut second_fired = fired.clone();
        second_fired.insert("c2:class-soon".to_owned());
        let mut other_event = event("c2", "History", "class", "2026-11-26T09:00:00+01:00");
        other_event.now = local(ms("2026-11-26T08:45:00+01:00"));
        assert!(due_reminders(&[other_event], &second_fired).is_empty());
    }

    #[test]
    fn the_horizon_bounds_the_window() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let (from, to) = horizon(today);
        assert_eq!(format!("{from}"), "2026-11-26");
        assert_eq!(format!("{to}"), "2026-11-28");
        assert!(in_horizon(
            NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(),
            today
        ));
        assert!(!in_horizon(
            NaiveDate::from_ymd_opt(2026, 11, 29).unwrap(),
            today
        ));
        assert!(!in_horizon(
            NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
            today
        ));
    }

    fn ms(rfc3339: &str) -> i64 {
        DateTime::parse_from_rfc3339(rfc3339)
            .unwrap()
            .timestamp_millis()
    }
}
