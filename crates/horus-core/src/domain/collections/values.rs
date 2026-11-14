//! Typed values: what a cell may hold, checked once in Rust.
//!
//! A value is stored as JSON and its shape is decided by the field's type, so
//! a client cannot put a string where a number belongs. A null clears a value
//! for every type. Rejections are `InvalidInput` with a sentence naming the
//! field, which the UI and the door both show as-is.

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use uuid::Uuid;

use super::schema::{CollectionField, FieldType};
use crate::{Error, Result};

/// The longest text or URL a cell may hold.
pub const MAX_TEXT_CHARS: usize = 200_000;
pub const MAX_URL_CHARS: usize = 2048;
pub const MAX_DATE_CHARS: usize = 40;

/// Check `value` against `field`, returning the canonical JSON to store.
/// `conn` is used by link fields, which must point at a live entry.
pub fn validate_value(conn: &Connection, field: &CollectionField, value: &Value) -> Result<Value> {
    if value.is_null() {
        return Ok(Value::Null);
    }
    let bad = |expected: &str| -> Error {
        Error::InvalidInput(format!(
            "{} expects {expected}, got {}",
            field.name,
            describe(value)
        ))
    };
    match field.field_type {
        FieldType::Text => {
            let text = value.as_str().ok_or_else(|| bad("text"))?;
            if text.chars().count() > MAX_TEXT_CHARS {
                return Err(Error::InvalidInput(format!(
                    "{} is longer than {MAX_TEXT_CHARS} characters",
                    field.name
                )));
            }
            Ok(Value::String(text.to_owned()))
        }
        FieldType::Number => {
            let number = value.as_f64().ok_or_else(|| bad("a number"))?;
            if !number.is_finite() {
                return Err(bad("a finite number"));
            }
            Ok(value.clone())
        }
        FieldType::Date => {
            let text = value.as_str().ok_or_else(|| bad("a date"))?;
            let text = text.trim();
            if text.chars().count() > MAX_DATE_CHARS || !valid_date(text) {
                return Err(Error::InvalidInput(format!(
                    "{} expects a date like 2026-03-14{}",
                    field.name,
                    if field.options.include_time {
                        " or 2026-03-14T09:30"
                    } else {
                        ""
                    }
                )));
            }
            Ok(Value::String(text.to_owned()))
        }
        FieldType::Checkbox => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| bad("true or false")),
        FieldType::Select => {
            let id = value.as_str().ok_or_else(|| bad("one of its choices"))?;
            if !field.options.choices.iter().any(|choice| choice.id == id) {
                return Err(Error::InvalidInput(format!(
                    "{} has no choice called {id}",
                    field.name
                )));
            }
            Ok(Value::String(id.to_owned()))
        }
        FieldType::MultiSelect => {
            let items = value.as_array().ok_or_else(|| bad("a list of choices"))?;
            let mut chosen: Vec<String> = Vec::new();
            for item in items {
                let id = item
                    .as_str()
                    .ok_or_else(|| bad("a list of choice ids"))?
                    .to_owned();
                if !field.options.choices.iter().any(|choice| choice.id == id) {
                    return Err(Error::InvalidInput(format!(
                        "{} has no choice called {id}",
                        field.name
                    )));
                }
                if !chosen.contains(&id) {
                    chosen.push(id);
                }
            }
            Ok(Value::Array(
                chosen.into_iter().map(Value::String).collect(),
            ))
        }
        FieldType::Link => {
            let raw = value.as_str().ok_or_else(|| bad("an entry id"))?;
            let target = Uuid::parse_str(raw)
                .map_err(|_| Error::InvalidInput(format!("{} expects an entry id", field.name)))?;
            ensure_link_target(conn, field, target)?;
            Ok(Value::String(target.to_string()))
        }
        FieldType::Url => {
            let text = value.as_str().ok_or_else(|| bad("a web address"))?;
            let text = text.trim();
            if text.chars().count() > MAX_URL_CHARS || !valid_url(text) {
                return Err(Error::InvalidInput(format!(
                    "{} expects a web address starting with http:// or https://",
                    field.name
                )));
            }
            Ok(Value::String(text.to_owned()))
        }
    }
}

/// A link must point at a live entry, and at the collection the field names.
fn ensure_link_target(conn: &Connection, field: &CollectionField, target: Uuid) -> Result<()> {
    let collection: Option<String> = conn
        .query_row(
            "SELECT collection_id FROM pages
             WHERE id = ?1 AND deleted_at IS NULL AND collection_id IS NOT NULL",
            [target.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(collection) = collection else {
        return Err(Error::InvalidInput(format!(
            "{} must point at an entry of a collection",
            field.name
        )));
    };
    if let Some(wanted) = field.link_collection_id {
        if collection != wanted.to_string() {
            return Err(Error::InvalidInput(format!(
                "{} must point at an entry of the collection it links to",
                field.name
            )));
        }
    }
    Ok(())
}

/// `YYYY-MM-DD`, or that followed by `THH:MM[:SS[.fff]][Z|±HH:MM]` for a date
/// with a time. Ranges are checked so `2026-13-40` is refused.
pub fn valid_date(text: &str) -> bool {
    let (date, time) = match text.split_once('T') {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    if !valid_calendar_date(date) {
        return false;
    }
    match time {
        None => true,
        Some(time) => valid_time(time),
    }
}

fn valid_calendar_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Some(year) = parse_digits(&bytes[0..4]) else {
        return false;
    };
    let Some(month) = parse_digits(&bytes[5..7]) else {
        return false;
    };
    let Some(day) = parse_digits(&bytes[8..10]) else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let days = match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn is_leap(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn parse_digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn valid_time(time: &str) -> bool {
    // Strip a trailing zone, which may be `Z` or `±HH:MM`.
    let time = time.strip_suffix('Z').unwrap_or(time);
    let time = if let Some((head, zone)) = time.rsplit_once(['+', '-']) {
        let zone_ok = zone.len() == 5
            && zone.as_bytes()[2] == b':'
            && parse_digits(&zone.as_bytes()[0..2]).is_some_and(|h| h < 24)
            && parse_digits(&zone.as_bytes()[3..5]).is_some_and(|m| m < 60);
        if !zone_ok {
            return false;
        }
        head
    } else {
        time
    };
    let parts: Vec<&str> = time.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return false;
    }
    let hour = parse_digits(parts[0].as_bytes());
    let minute = parse_digits(parts[1].as_bytes());
    let second = parts
        .get(2)
        .map(|part| {
            // Seconds may carry a fraction, which is dropped for the range check.
            let whole = part.split('.').next().unwrap_or(part);
            parse_digits(whole.as_bytes())
        })
        .unwrap_or(Some(0));
    let (Some(hour), Some(minute), Some(second)) = (hour, minute, second) else {
        return false;
    };
    hour < 24 && minute < 60 && second < 61
}

pub fn valid_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"));
    rest.is_some_and(|rest| !rest.is_empty())
        && !text.chars().any(char::is_whitespace)
        && !text.chars().any(char::is_control)
}

/// Whether a stored value means "no value": null, an empty string or an empty
/// list. Used by filters and by the door when it omits empty cells.
pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn describe(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collections::schema::{Choice, FieldOptions};

    fn field(field_type: FieldType) -> CollectionField {
        CollectionField {
            id: Uuid::now_v7(),
            collection_id: Uuid::now_v7(),
            name: "Field".into(),
            field_type,
            position: 0,
            options: FieldOptions::default(),
            link_collection_id: None,
        }
    }

    fn conn() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    #[test]
    fn text_takes_a_string_and_null_clears_it() {
        let c = conn();
        let f = field(FieldType::Text);
        assert_eq!(
            validate_value(&c, &f, &Value::String("hello".into())).unwrap(),
            "hello"
        );
        assert_eq!(validate_value(&c, &f, &Value::Null).unwrap(), Value::Null);
        assert!(validate_value(&c, &f, &Value::from(3)).is_err());
    }

    #[test]
    fn numbers_are_numbers_not_strings() {
        let c = conn();
        let f = field(FieldType::Number);
        assert_eq!(validate_value(&c, &f, &Value::from(3.5)).unwrap(), 3.5);
        assert!(validate_value(&c, &f, &Value::String("3.5".into())).is_err());
    }

    #[test]
    fn dates_accept_plain_dates_and_times_and_refuse_nonsense() {
        let c = conn();
        let f = field(FieldType::Date);
        for good in ["2026-03-14", "2026-03-14T09:30", "2026-03-14T23:59:59Z"] {
            assert!(
                validate_value(&c, &f, &Value::String(good.into())).is_ok(),
                "{good}"
            );
        }
        for bad in [
            "2026-13-01",
            "2026-02-30",
            "2026-3-1",
            "yesterday",
            "2026-03-14T25:00",
        ] {
            assert!(
                validate_value(&c, &f, &Value::String(bad.into())).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_select_must_name_one_of_its_choices() {
        let c = conn();
        let mut f = field(FieldType::Select);
        f.options.choices = vec![Choice {
            id: "todo".into(),
            name: "Todo".into(),
            color: "grey".into(),
        }];
        assert_eq!(
            validate_value(&c, &f, &Value::String("todo".into())).unwrap(),
            "todo"
        );
        assert!(validate_value(&c, &f, &Value::String("done".into())).is_err());
    }

    #[test]
    fn a_multi_select_dedupes_and_checks_every_choice() {
        let c = conn();
        let mut f = field(FieldType::MultiSelect);
        f.options.choices = vec![
            Choice {
                id: "a".into(),
                name: "A".into(),
                color: "red".into(),
            },
            Choice {
                id: "b".into(),
                name: "B".into(),
                color: "blue".into(),
            },
        ];
        let value = validate_value(&c, &f, &serde_json::json!(["a", "b", "a"])).unwrap();
        assert_eq!(value, serde_json::json!(["a", "b"]));
        assert!(validate_value(&c, &f, &serde_json::json!(["a", "z"])).is_err());
    }

    #[test]
    fn checkboxes_take_booleans_only() {
        let c = conn();
        let f = field(FieldType::Checkbox);
        assert!(validate_value(&c, &f, &Value::Bool(true)).unwrap() == Value::Bool(true));
        assert!(validate_value(&c, &f, &Value::from(1)).is_err());
    }

    #[test]
    fn urls_need_a_web_scheme() {
        let c = conn();
        let f = field(FieldType::Url);
        assert!(validate_value(&c, &f, &Value::String("https://example.com/a".into())).is_ok());
        assert!(validate_value(&c, &f, &Value::String("http://x".into())).is_ok());
        for bad in [
            "example.com",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://",
        ] {
            assert!(
                validate_value(&c, &f, &Value::String(bad.into())).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn empty_values_are_recognised_for_filters() {
        assert!(is_empty(&Value::Null));
        assert!(is_empty(&Value::String("  ".into())));
        assert!(is_empty(&serde_json::json!([])));
        assert!(!is_empty(&Value::Bool(false)));
        assert!(!is_empty(&Value::from(0)));
    }
}
