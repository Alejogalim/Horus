//! Entries: ordinary Life pages with a collection id.
//!
//! An entry is a page (Yjs body, title, children, backlinks, search), so it
//! inherits everything pages already do. The only difference is the
//! `collection_id` on its row; the page tree leaves such pages out and the
//! collection screen lists them instead.
//!
//! Values are stored separately, by field id, so renaming a field or a
//! collection never touches a cell.

use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use uuid::Uuid;

use super::schema::CollectionField;
use super::values::validate_value;
use super::views::{apply, Filter, SortKey};
use crate::domain::Workspace;
use crate::{Error, Result};

/// One entry with its typed values, keyed by field id.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionEntry {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub values: BTreeMap<Uuid, Value>,
}

/// One "linked from" line: the source entry and the field it points through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub field_id: Uuid,
    pub field_name: String,
    pub collection_id: Uuid,
    pub entry_id: Uuid,
    pub title: String,
}

impl Workspace {
    /// Create a new entry: a page that belongs to `collection_id`.
    pub fn create_entry(&mut self, collection_id: Uuid, title: &str) -> Result<CollectionEntry> {
        self.get_collection(collection_id)?;
        let title = super::super::clean_title(title)?;
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "INSERT INTO pages
             (id, title, collection_id, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
            params![
                id.to_string(),
                title,
                collection_id.to_string(),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(CollectionEntry {
            id,
            collection_id,
            title: title.to_owned(),
            created_at: now,
            updated_at: now,
            values: BTreeMap::new(),
        })
    }

    /// Every live entry of a collection, with values, before filtering.
    pub fn collection_entries(&self, collection_id: Uuid) -> Result<Vec<CollectionEntry>> {
        self.get_collection(collection_id)?;
        let conn = self.store().conn();
        let rows: Vec<(String, String, i64, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT id, title, created_at, updated_at FROM pages
                 WHERE collection_id = ?1 AND deleted_at IS NULL ORDER BY id",
            )?;
            let rows = stmt.query_map([collection_id.to_string()], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut values = self.values_by_collection(collection_id)?;
        let mut entries = Vec::with_capacity(rows.len());
        for (id, title, created_at, updated_at) in rows {
            let Ok(id) = Uuid::parse_str(&id) else {
                continue;
            };
            entries.push(CollectionEntry {
                id,
                collection_id,
                title,
                created_at,
                updated_at,
                values: values.remove(&id).unwrap_or_default(),
            });
        }
        Ok(entries)
    }

    /// The entries of a collection after a filter and sort (a saved view's, or
    /// the door's own JSON).
    pub fn list_entries(
        &self,
        collection_id: Uuid,
        filter: Option<&Filter>,
        sort: &[SortKey],
    ) -> Result<Vec<CollectionEntry>> {
        let entries = self.collection_entries(collection_id)?;
        let fields = self.list_fields(collection_id)?;
        Ok(apply(entries, &fields, filter, sort))
    }

    /// One entry by page id. A page that is not an entry is refused, so a caller
    /// cannot mistake an ordinary page for one.
    pub fn get_entry(&self, entry_id: Uuid) -> Result<CollectionEntry> {
        let (collection_id, title, created_at, updated_at): (String, String, i64, i64) = self
            .store()
            .conn()
            .query_row(
                "SELECT collection_id, title, created_at, updated_at FROM pages
                 WHERE id = ?1 AND deleted_at IS NULL AND collection_id IS NOT NULL",
                [entry_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| Error::InvalidInput("that entry does not exist".into()))?;
        let collection_id = Uuid::parse_str(&collection_id)
            .map_err(|_| Error::InvalidInput("that entry has no collection".into()))?;
        Ok(CollectionEntry {
            id: entry_id,
            collection_id,
            title,
            created_at,
            updated_at,
            values: self.values_of_entry(entry_id)?,
        })
    }

    /// Set one cell. The value is validated against the field's type before it
    /// is stored; a null clears the cell.
    pub fn set_entry_value(
        &mut self,
        entry_id: Uuid,
        field_id: Uuid,
        value: Value,
    ) -> Result<Value> {
        let (_, field) = self.entry_and_field(entry_id, field_id)?;
        let validated = validate_value(self.store().conn(), &field, &value)?;
        self.write_value(entry_id, field_id, &validated)?;
        self.touch_entry(entry_id)?;
        Ok(validated)
    }

    /// Set several cells at once. Every value is validated before any is
    /// written, so a bad cell cannot leave an entry half-updated.
    pub fn set_entry_values(
        &mut self,
        entry_id: Uuid,
        values: &BTreeMap<Uuid, Value>,
    ) -> Result<BTreeMap<Uuid, Value>> {
        let mut validated = BTreeMap::new();
        let mut fields = Vec::new();
        for (field_id, value) in values {
            let (_, field) = self.entry_and_field(entry_id, *field_id)?;
            let value = validate_value(self.store().conn(), &field, value)?;
            validated.insert(*field_id, value);
            fields.push(field_id);
        }
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        for field_id in fields {
            let value = &validated[field_id];
            if value.is_null() {
                tx.execute(
                    "DELETE FROM entry_values WHERE entry_id = ?1 AND field_id = ?2",
                    params![entry_id.to_string(), field_id.to_string()],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO entry_values (entry_id, field_id, value, updated_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(entry_id, field_id) DO UPDATE
                     SET value = excluded.value, updated_at = excluded.updated_at",
                    params![
                        entry_id.to_string(),
                        field_id.to_string(),
                        serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
                        now
                    ],
                )?;
            }
        }
        tx.execute(
            "UPDATE pages SET updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![entry_id.to_string(), now, hlc, device],
        )?;
        tx.commit()?;
        Ok(validated)
    }

    /// Move an entry to the trash, like any page.
    pub fn delete_entry(&mut self, entry_id: Uuid) -> Result<()> {
        self.get_entry(entry_id)?;
        self.trash_page(entry_id)
    }

    /// Every entry pointing at `entry_id` through a link field. This is the
    /// reverse side of a relation; the forward value is in the source's cell.
    pub fn collection_relations(&self, entry_id: Uuid) -> Result<Vec<Relation>> {
        let needle = serde_json::to_string(&entry_id.to_string()).unwrap_or_default();
        let mut stmt = self.store().conn().prepare(
            "SELECT f.id, f.name, f.collection_id, p.id, p.title
             FROM entry_values v
             JOIN collection_fields f ON f.id = v.field_id
             JOIN pages p ON p.id = v.entry_id
             WHERE f.type = 'link' AND f.deleted_at IS NULL
               AND p.deleted_at IS NULL AND p.collection_id IS NOT NULL
               AND v.value = ?1
             ORDER BY p.title, p.id",
        )?;
        let rows = stmt.query_map([needle], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut relations = Vec::new();
        for row in rows {
            let (field_id, field_name, collection_id, source_id, title) = row?;
            let (Ok(field_id), Ok(collection_id), Ok(source_id)) = (
                Uuid::parse_str(&field_id),
                Uuid::parse_str(&collection_id),
                Uuid::parse_str(&source_id),
            ) else {
                continue;
            };
            relations.push(Relation {
                field_id,
                field_name,
                collection_id,
                entry_id: source_id,
                title,
            });
        }
        Ok(relations)
    }

    /// The title of a live entry, for a link value in the door or a CSV export.
    pub fn entry_title(&self, entry_id: Uuid) -> Option<String> {
        self.store()
            .conn()
            .query_row(
                "SELECT title FROM pages
                 WHERE id = ?1 AND deleted_at IS NULL AND collection_id IS NOT NULL",
                [entry_id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    fn entry_and_field(&self, entry_id: Uuid, field_id: Uuid) -> Result<(Uuid, CollectionField)> {
        let entry = self.get_entry(entry_id)?;
        let field = self.get_field(field_id)?;
        if field.collection_id != entry.collection_id {
            return Err(Error::InvalidInput(
                "that field belongs to another collection".into(),
            ));
        }
        Ok((entry.collection_id, field))
    }

    fn values_of_entry(&self, entry_id: Uuid) -> Result<BTreeMap<Uuid, Value>> {
        let mut stmt = self.store().conn().prepare(
            "SELECT v.field_id, v.value FROM entry_values v
             JOIN collection_fields f ON f.id = v.field_id
             WHERE v.entry_id = ?1 AND f.deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([entry_id.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut values = BTreeMap::new();
        for row in rows {
            let (field_id, value) = row?;
            let Ok(field_id) = Uuid::parse_str(&field_id) else {
                continue;
            };
            if let Ok(value) = serde_json::from_str(&value) {
                values.insert(field_id, value);
            }
        }
        Ok(values)
    }

    fn values_by_collection(
        &self,
        collection_id: Uuid,
    ) -> Result<BTreeMap<Uuid, BTreeMap<Uuid, Value>>> {
        let mut stmt = self.store().conn().prepare(
            "SELECT v.entry_id, v.field_id, v.value
             FROM entry_values v
             JOIN collection_fields f ON f.id = v.field_id
             WHERE f.collection_id = ?1 AND f.deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([collection_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut by_entry: BTreeMap<Uuid, BTreeMap<Uuid, Value>> = BTreeMap::new();
        for row in rows {
            let (entry_id, field_id, value) = row?;
            let (Ok(entry_id), Ok(field_id)) =
                (Uuid::parse_str(&entry_id), Uuid::parse_str(&field_id))
            else {
                continue;
            };
            if let Ok(value) = serde_json::from_str(&value) {
                by_entry
                    .entry(entry_id)
                    .or_default()
                    .insert(field_id, value);
            }
        }
        Ok(by_entry)
    }

    fn write_value(&mut self, entry_id: Uuid, field_id: Uuid, value: &Value) -> Result<()> {
        let conn = self.store().conn();
        if value.is_null() {
            conn.execute(
                "DELETE FROM entry_values WHERE entry_id = ?1 AND field_id = ?2",
                params![entry_id.to_string(), field_id.to_string()],
            )?;
        } else {
            conn.execute(
                "INSERT INTO entry_values (entry_id, field_id, value, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(entry_id, field_id) DO UPDATE
                 SET value = excluded.value, updated_at = excluded.updated_at",
                params![
                    entry_id.to_string(),
                    field_id.to_string(),
                    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
                    super::super::now_ms()
                ],
            )?;
        }
        Ok(())
    }

    /// A value change is a change to the entry page, so its timestamp moves and
    /// sync notices it.
    fn touch_entry(&mut self, entry_id: Uuid) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "UPDATE pages SET updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![entry_id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collections::schema::FieldType;
    use crate::domain::collections::schema::{Choice, FieldOptions};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;
    use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn books(dir: &Path) -> (Workspace, Uuid, Uuid, Uuid, Uuid) {
        let mut ws = workspace(dir);
        let collection = ws.create_collection("Books", None, None, false).unwrap();
        let author = ws
            .create_field(
                collection.id,
                "Author",
                FieldType::Text,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        let rating = ws
            .create_field(
                collection.id,
                "Rating",
                FieldType::Number,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        let status = ws
            .create_field(
                collection.id,
                "Status",
                FieldType::Select,
                FieldOptions {
                    choices: vec![Choice {
                        id: "to-read".into(),
                        name: "To read".into(),
                        color: "amber".into(),
                    }],
                    include_time: false,
                },
                None,
            )
            .unwrap();
        (ws, collection.id, author.id, rating.id, status.id)
    }

    #[test]
    fn an_entry_is_a_page_with_a_body_and_a_title() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, ..) = books(dir.path());
        let entry = ws.create_entry(collection, "Dune").unwrap();
        assert_eq!(entry.title, "Dune");

        // It is a normal page: it loads, takes a Yjs body and can be renamed.
        let page = ws.load_page(entry.id).unwrap();
        assert_eq!(page.page.collection_id, Some(collection));
        assert_eq!(page.page.parent_id, None);
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new("A desert planet"));
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(entry.id, &update).unwrap();
        ws.rename_page(entry.id, "Dune (1965)").unwrap();
        let loaded = ws.get_entry(entry.id).unwrap();
        assert_eq!(loaded.title, "Dune (1965)");

        // Children are allowed, as on any page.
        let child = ws.create_page("Chapter 1", None, Some(entry.id)).unwrap();
        assert_eq!(child.parent_id, Some(entry.id));
    }

    #[test]
    fn values_are_typed_and_survive_field_renames() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, author, rating, status) = books(dir.path());
        let entry = ws.create_entry(collection, "Dune").unwrap();
        ws.set_entry_value(entry.id, author, "Frank Herbert".into())
            .unwrap();
        ws.set_entry_value(entry.id, rating, 5.into()).unwrap();
        ws.set_entry_value(entry.id, status, "to-read".into())
            .unwrap();

        // A wrong type is refused with a sentence naming the field.
        let error = ws
            .set_entry_value(entry.id, rating, "five".into())
            .unwrap_err();
        assert!(error.to_string().contains("Rating"), "{error}");

        // Renaming the field keeps the value, because values use field ids.
        ws.update_field(author, "Writer", FieldOptions::default(), None)
            .unwrap();
        let loaded = ws.get_entry(entry.id).unwrap();
        assert_eq!(loaded.values[&author], "Frank Herbert");
        assert_eq!(loaded.values[&rating], 5);
        assert_eq!(loaded.values[&status], "to-read");

        // Clearing a cell removes it.
        ws.set_entry_value(entry.id, rating, Value::Null).unwrap();
        assert!(!ws.get_entry(entry.id).unwrap().values.contains_key(&rating));
    }

    #[test]
    fn set_many_values_validates_everything_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, author, rating, _) = books(dir.path());
        let entry = ws.create_entry(collection, "Dune").unwrap();
        let mut values = BTreeMap::new();
        values.insert(author, Value::String("Frank Herbert".into()));
        values.insert(rating, Value::String("not a number".into()));
        assert!(ws.set_entry_values(entry.id, &values).is_err());
        assert!(
            ws.get_entry(entry.id).unwrap().values.is_empty(),
            "nothing was written"
        );
    }

    #[test]
    fn filters_sorting_and_links_work_across_entries() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, author, rating, status) = books(dir.path());
        let dune = ws.create_entry(collection, "Dune").unwrap();
        let emma = ws.create_entry(collection, "Emma").unwrap();
        ws.set_entry_value(dune.id, author, "Frank Herbert".into())
            .unwrap();
        ws.set_entry_value(dune.id, rating, 5.into()).unwrap();
        ws.set_entry_value(dune.id, status, "to-read".into())
            .unwrap();
        ws.set_entry_value(emma.id, author, "Jane Austen".into())
            .unwrap();
        ws.set_entry_value(emma.id, rating, 4.into()).unwrap();

        let filter: Filter = serde_json::from_value(serde_json::json!({
            "match": "and",
            "conditions": [{"field_id": author, "op":"contains", "value":"herbert"}]
        }))
        .unwrap();
        let found = ws.list_entries(collection, Some(&filter), &[]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Dune");

        let sort = vec![SortKey {
            field_id: Some(rating),
            direction: super::super::views::SortDirection::Desc,
        }];
        let sorted = ws.list_entries(collection, None, &sort).unwrap();
        assert_eq!(
            sorted.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
            ["Dune", "Emma"]
        );

        // A link field points at another entry; the reverse side lists it.
        let related = ws
            .create_field(
                collection,
                "Sequel of",
                FieldType::Link,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        ws.set_entry_value(dune.id, related.id, emma.id.to_string().into())
            .unwrap();
        let backlinks = ws.collection_relations(emma.id).unwrap();
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].entry_id, dune.id);
        assert_eq!(backlinks[0].field_name, "Sequel of");

        // A link must point at an entry, not an ordinary page.
        let page = ws.create_page("Ordinary", None, None).unwrap();
        assert!(ws
            .set_entry_value(dune.id, related.id, page.id.to_string().into())
            .is_err());
    }

    #[test]
    fn a_trashed_entry_disappears_and_lists_exclude_it() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, ..) = books(dir.path());
        let entry = ws.create_entry(collection, "Gone").unwrap();
        ws.delete_entry(entry.id).unwrap();
        assert!(ws.list_entries(collection, None, &[]).unwrap().is_empty());
        assert!(ws.get_entry(entry.id).is_err());
        // Restoring it through the trash brings it back under its collection.
        ws.restore_page(entry.id).unwrap();
        assert_eq!(ws.list_entries(collection, None, &[]).unwrap().len(), 1);
    }
}
