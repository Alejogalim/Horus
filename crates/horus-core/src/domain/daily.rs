//! The daily note: one Journal entry per day.
//!
//! The note is a normal entry in the built-in Journal collection, found by its
//! Date value rather than by title, so renaming it does not make a second copy
//! the next time the shortcut is pressed. The Journal starts Private, which is
//! what keeps these pages away from paired apps.

use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use uuid::Uuid;

use super::collections::{valid_date, CollectionEntry, FieldType};
use super::Workspace;
use crate::{Error, Result};

/// The built-in collection daily notes live in.
pub const JOURNAL_NAME: &str = "Journal";
const DATE_FIELD_NAME: &str = "Date";

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl Workspace {
    /// The Journal entry for `date` (`YYYY-MM-DD`), created the first time and
    /// returned unchanged on every later call.
    pub fn daily_note(&mut self, date: &str) -> Result<CollectionEntry> {
        let date = date.trim();
        if !valid_date(date) || date.contains('T') {
            return Err(Error::InvalidInput(
                "the daily note needs a date like 2026-11-14".into(),
            ));
        }
        let journal = self.resolve_collection(JOURNAL_NAME)?;
        let date_field = self
            .list_fields(journal.id)?
            .into_iter()
            .find(|field| {
                field.field_type == FieldType::Date && field.name.eq_ignore_ascii_case(DATE_FIELD_NAME)
            })
            .ok_or_else(|| {
                Error::InvalidInput("the Journal has no Date field to find entries by".into())
            })?;

        let stored = serde_json::to_string(&Value::String(date.to_owned()))
            .map_err(|_| Error::InvalidInput("that date cannot be stored".into()))?;
        let existing: Option<String> = self
            .store()
            .conn()
            .query_row(
                "SELECT p.id FROM pages p
                 JOIN entry_values v ON v.entry_id = p.id
                 WHERE p.collection_id = ?1 AND p.deleted_at IS NULL
                   AND v.field_id = ?2 AND v.value = ?3
                 ORDER BY p.created_at, p.id LIMIT 1",
                params![
                    journal.id.to_string(),
                    date_field.id.to_string(),
                    stored
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            let id = Uuid::parse_str(&id)
                .map_err(|_| Error::InvalidInput("the daily note has no valid id".into()))?;
            return self.get_entry(id);
        }

        let entry = self.create_entry(journal.id, &date_title(date))?;
        self.set_entry_value(entry.id, date_field.id, Value::String(date.to_owned()))?;
        self.get_entry(entry.id)
    }
}

/// `2026-11-14` as `14 November 2026`, the note's title.
pub fn date_title(date: &str) -> String {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return date.to_owned();
    }
    let (Some(year), Ok(month), Ok(day)) = (
        parts.first().and_then(|text| text.parse::<u32>().ok()),
        parts[1].parse::<usize>(),
        parts[2].parse::<u32>(),
    ) else {
        return date.to_owned();
    };
    let Some(name) = month.checked_sub(1).and_then(|index| MONTHS.get(index)) else {
        return date.to_owned();
    };
    format!("{day} {name} {year}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collections::Collection;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;

    fn open(dir: &Path) -> Workspace {
        use crate::vault;
        let pass = SecretString::from("correct horse battery".to_owned());
        if vault::exists(dir) {
            Workspace::open(vault::unlock(dir, &pass).unwrap()).unwrap()
        } else {
            Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
        }
    }

    fn journal(ws: &Workspace) -> Collection {
        ws.resolve_collection(JOURNAL_NAME).unwrap()
    }

    #[test]
    fn the_same_day_gives_the_same_entry() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let first = ws.daily_note("2026-11-14").unwrap();
        let second = ws.daily_note("2026-11-14").unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(first.title, "14 November 2026");
        assert_eq!(first.collection_id, journal(&ws).id);

        // It lands in the Journal, which is Private and holds one entry.
        assert!(journal(&ws).private);
        let entries = ws.collection_entries(journal(&ws).id).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, first.id);
        let date_field = ws
            .list_fields(journal(&ws).id)
            .unwrap()
            .into_iter()
            .find(|field| field.name == DATE_FIELD_NAME)
            .unwrap();
        assert_eq!(
            entries[0].values.get(&date_field.id),
            Some(&Value::String("2026-11-14".into()))
        );

        // A different day is a different entry.
        let other = ws.daily_note("2026-11-15").unwrap();
        assert_ne!(other.id, first.id);
        assert_eq!(other.title, "15 November 2026");
        assert_eq!(ws.collection_entries(journal(&ws).id).unwrap().len(), 2);
    }

    #[test]
    fn a_renamed_note_is_still_found_by_its_date() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let first = ws.daily_note("2026-11-14").unwrap();
        ws.rename_page(first.id, "A day worth keeping").unwrap();
        let again = ws.daily_note("2026-11-14").unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(again.title, "A day worth keeping");
    }

    #[test]
    fn a_bad_date_is_refused_before_anything_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        for bad in ["", "2026-13-01", "14/11/2026", "2026-11-14T09:30"] {
            assert!(matches!(
                ws.daily_note(bad),
                Err(Error::InvalidInput(_))
            ));
        }
        assert!(ws
            .collection_entries(journal(&ws).id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn date_titles_are_readable_and_fall_back_to_the_input() {
        assert_eq!(date_title("2026-01-01"), "1 January 2026");
        assert_eq!(date_title("2026-12-31"), "31 December 2026");
        assert_eq!(date_title("nonsense"), "nonsense");
    }
}
