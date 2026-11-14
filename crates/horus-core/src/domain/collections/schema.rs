//! Collections, their fields, and their saved views.
//!
//! A field is referenced by id from every stored value, so renaming a field or
//! a collection never rewrites a cell. A field's type cannot change after it is
//! created: the stored values were validated against it.

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::views::{Filter, SortKey, ViewKind};
use crate::domain::Workspace;
use crate::{Error, Result};

pub const MAX_COLLECTION_NAME_CHARS: usize = 200;
pub const MAX_FIELD_NAME_CHARS: usize = 120;
pub const MAX_DESCRIPTION_CHARS: usize = 2000;
pub const MAX_FIELDS: usize = 200;
pub const MAX_CHOICES: usize = 200;
pub const MAX_VIEWS: usize = 100;

/// What a field holds. Stored as a string, so new types can arrive later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Number,
    Date,
    Checkbox,
    Select,
    MultiSelect,
    Link,
    Url,
}

impl FieldType {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldType::Text => "text",
            FieldType::Number => "number",
            FieldType::Date => "date",
            FieldType::Checkbox => "checkbox",
            FieldType::Select => "select",
            FieldType::MultiSelect => "multi_select",
            FieldType::Link => "link",
            FieldType::Url => "url",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "text" => Ok(FieldType::Text),
            "number" => Ok(FieldType::Number),
            "date" | "datetime" => Ok(FieldType::Date),
            "checkbox" => Ok(FieldType::Checkbox),
            "select" => Ok(FieldType::Select),
            "multi_select" | "multi-select" => Ok(FieldType::MultiSelect),
            "link" | "link_to_entry" | "link-to-entry" => Ok(FieldType::Link),
            "url" => Ok(FieldType::Url),
            _ => Err(Error::InvalidInput(format!("unknown field type: {text}"))),
        }
    }

    pub fn has_choices(self) -> bool {
        matches!(self, FieldType::Select | FieldType::MultiSelect)
    }

    pub fn label(self) -> &'static str {
        match self {
            FieldType::Text => "Text",
            FieldType::Number => "Number",
            FieldType::Date => "Date",
            FieldType::Checkbox => "Checkbox",
            FieldType::Select => "Select",
            FieldType::MultiSelect => "Multi-select",
            FieldType::Link => "Link to entry",
            FieldType::Url => "URL",
        }
    }
}

/// One choice of a select or multi-select field. `color` is a name the UI maps
/// to its muted palette, so a field keeps its look in every app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    #[serde(default = "default_color")]
    pub color: String,
}

fn default_color() -> String {
    "stone".to_owned()
}

/// The JSON stored on a field: choices for a select, and whether a date carries
/// a time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FieldOptions {
    #[serde(default)]
    pub choices: Vec<Choice>,
    #[serde(default)]
    pub include_time: bool,
}

impl FieldOptions {
    pub fn choice_name(&self, id: &str) -> Option<&str> {
        self.choices
            .iter()
            .find(|choice| choice.id == id)
            .map(|choice| choice.name.as_str())
    }

    pub fn choice_index(&self, id: &str) -> Option<usize> {
        self.choices.iter().position(|choice| choice.id == id)
    }

    fn validate(&self, field_type: FieldType) -> Result<()> {
        if self.choices.len() > MAX_CHOICES {
            return Err(Error::InvalidInput(format!(
                "a field can have at most {MAX_CHOICES} choices"
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for choice in &self.choices {
            if choice.id.trim().is_empty() || !seen.insert(choice.id.clone()) {
                return Err(Error::InvalidInput(
                    "choice ids must be non-empty and unique".into(),
                ));
            }
            if choice.name.trim().is_empty() {
                return Err(Error::InvalidInput("a choice needs a name".into()));
            }
            if choice.name.chars().count() > 80 || choice.color.chars().count() > 24 {
                return Err(Error::InvalidInput(
                    "a choice name or colour is too long".into(),
                ));
            }
        }
        if field_type.has_choices() && self.choices.is_empty() {
            return Err(Error::InvalidInput(
                "a select field needs at least one choice".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Collection {
    pub id: Uuid,
    pub name: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    /// Set for the collections Horus creates itself: tasks, people, journal,
    /// reading, expenses. A built-in is created once and may be extended, but
    /// deleting it needs confirmation.
    pub built_in: Option<String>,
    pub private: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CollectionField {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub name: String,
    pub field_type: FieldType,
    pub position: i64,
    pub options: FieldOptions,
    pub link_collection_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionView {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub name: String,
    pub position: i64,
    pub options: ViewOptions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewOptions {
    #[serde(default)]
    pub filter: Option<Filter>,
    #[serde(default)]
    pub sort: Vec<SortKey>,
    #[serde(default)]
    pub kind: ViewKind,
    #[serde(default)]
    pub group_field_id: Option<Uuid>,
}

const COLLECTION_COLUMNS: &str =
    "id, name, icon, description, built_in, private, created_at, updated_at";
const FIELD_COLUMNS: &str = "id, collection_id, name, type, position, options, link_collection_id";

fn parse_uuid(column: usize, text: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn collection_from_row(row: &Row<'_>) -> rusqlite::Result<Collection> {
    let id: String = row.get(0)?;
    Ok(Collection {
        id: parse_uuid(0, &id)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        description: row.get(3)?,
        built_in: row.get(4)?,
        private: row.get::<_, i64>(5)? != 0,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn field_from_row(row: &Row<'_>) -> rusqlite::Result<CollectionField> {
    let id: String = row.get(0)?;
    let collection_id: String = row.get(1)?;
    let field_type: String = row.get(3)?;
    let options: String = row.get(5)?;
    let link: Option<String> = row.get(6)?;
    let field_type = FieldType::parse(&field_type).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            "unknown field type".into(),
        )
    })?;
    let options = serde_json::from_str(&options).unwrap_or_default();
    Ok(CollectionField {
        id: parse_uuid(0, &id)?,
        collection_id: parse_uuid(1, &collection_id)?,
        name: row.get(2)?,
        field_type,
        position: row.get(4)?,
        options,
        link_collection_id: link.as_deref().map(|id| parse_uuid(6, id)).transpose()?,
    })
}

fn clean_name(name: &str, max: usize, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidInput(format!("{what} needs a name")));
    }
    if name.chars().count() > max {
        return Err(Error::InvalidInput(format!(
            "{what} is longer than {max} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::InvalidInput(format!(
            "{what} contains a control character"
        )));
    }
    Ok(name.to_owned())
}

fn clean_optional(text: Option<String>, max: usize, what: &str) -> Result<Option<String>> {
    let Some(text) = text else { return Ok(None) };
    let text = text.trim().to_owned();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > max {
        return Err(Error::InvalidInput(format!("{what} is too long")));
    }
    Ok(Some(text))
}

impl Workspace {
    /// Every live collection, built-ins first, then the owner's own.
    pub fn list_collections(&self) -> Result<Vec<Collection>> {
        let mut stmt = self.store().conn().prepare(&format!(
            "SELECT {COLLECTION_COLUMNS} FROM collections
             WHERE deleted_at IS NULL
             ORDER BY (built_in IS NULL), created_at, id"
        ))?;
        let rows = stmt.query_map([], collection_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_collection(&self, id: Uuid) -> Result<Collection> {
        self.store()
            .conn()
            .query_row(
                &format!(
                    "SELECT {COLLECTION_COLUMNS} FROM collections
                     WHERE id = ?1 AND deleted_at IS NULL"
                ),
                [id.to_string()],
                collection_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::InvalidInput("that collection does not exist".into()))
    }

    /// A collection by id, or by its name when the text is not an id. The door
    /// accepts either, which makes `list_entries` pleasant to call by hand.
    pub fn resolve_collection(&self, id_or_name: &str) -> Result<Collection> {
        if let Ok(id) = Uuid::parse_str(id_or_name.trim()) {
            return self.get_collection(id);
        }
        let name = id_or_name.trim();
        if name.is_empty() {
            return Err(Error::InvalidInput("a collection is required".into()));
        }
        self.store()
            .conn()
            .query_row(
                &format!(
                    "SELECT {COLLECTION_COLUMNS} FROM collections
                     WHERE deleted_at IS NULL AND lower(name) = lower(?1)
                     ORDER BY (built_in IS NULL), created_at LIMIT 1"
                ),
                [name],
                collection_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::InvalidInput("that collection does not exist".into()))
    }

    pub fn create_collection(
        &mut self,
        name: &str,
        icon: Option<String>,
        description: Option<String>,
        private: bool,
    ) -> Result<Collection> {
        let name = clean_name(name, MAX_COLLECTION_NAME_CHARS, "a collection")?;
        let icon = clean_optional(icon, 40, "the icon")?;
        let description = clean_optional(description, MAX_DESCRIPTION_CHARS, "the description")?;
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "INSERT INTO collections
             (id, name, icon, description, built_in, private, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?6, ?7, ?8)",
            params![
                id.to_string(),
                name,
                icon,
                description,
                private as i64,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(Collection {
            id,
            name,
            icon,
            description,
            built_in: None,
            private,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn update_collection(
        &mut self,
        id: Uuid,
        name: &str,
        icon: Option<String>,
        description: Option<String>,
        private: bool,
    ) -> Result<Collection> {
        self.get_collection(id)?;
        let name = clean_name(name, MAX_COLLECTION_NAME_CHARS, "a collection")?;
        let icon = clean_optional(icon, 40, "the icon")?;
        let description = clean_optional(description, MAX_DESCRIPTION_CHARS, "the description")?;
        let (now, hlc) = self.clock.tick();
        let changed = self.store().conn().execute(
            "UPDATE collections
             SET name = ?2, icon = ?3, description = ?4, private = ?5,
                 updated_at = ?6, hlc = ?7, device_id = ?8
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                name,
                icon,
                description,
                private as i64,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("that collection does not exist".into()));
        }
        self.get_collection(id)
    }

    /// Remove a collection and send its entries to the trash. A built-in needs
    /// `confirmed`, so a stray click cannot remove Tasks or Journal.
    pub fn delete_collection(&mut self, id: Uuid, confirmed: bool) -> Result<()> {
        let collection = self.get_collection(id)?;
        if collection.built_in.is_some() && !confirmed {
            return Err(Error::InvalidInput(
                "this is a built-in collection; confirm to delete it anyway".into(),
            ));
        }
        let entries: Vec<Uuid> = {
            let mut stmt = self
                .store()
                .conn()
                .prepare("SELECT id FROM pages WHERE collection_id = ?1 AND deleted_at IS NULL")?;
            let rows = stmt.query_map([id.to_string()], |row| row.get::<_, String>(0))?;
            let ids = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            ids.iter()
                .filter_map(|text| Uuid::parse_str(text).ok())
                .collect()
        };
        for entry in entries {
            self.trash_page(entry)?;
        }
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "UPDATE collections SET deleted_at = ?2, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        Ok(())
    }

    /// The fields of a collection, in the owner's order.
    pub fn list_fields(&self, collection_id: Uuid) -> Result<Vec<CollectionField>> {
        self.get_collection(collection_id)?;
        let mut stmt = self.store().conn().prepare(&format!(
            "SELECT {FIELD_COLUMNS} FROM collection_fields
             WHERE collection_id = ?1 AND deleted_at IS NULL
             ORDER BY position, id"
        ))?;
        let rows = stmt.query_map([collection_id.to_string()], field_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_field(&self, id: Uuid) -> Result<CollectionField> {
        self.store()
            .conn()
            .query_row(
                &format!(
                    "SELECT {FIELD_COLUMNS} FROM collection_fields
                     WHERE id = ?1 AND deleted_at IS NULL"
                ),
                [id.to_string()],
                field_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::InvalidInput("that field does not exist".into()))
    }

    pub fn create_field(
        &mut self,
        collection_id: Uuid,
        name: &str,
        field_type: FieldType,
        options: FieldOptions,
        link_collection_id: Option<Uuid>,
    ) -> Result<CollectionField> {
        self.get_collection(collection_id)?;
        let name = clean_name(name, MAX_FIELD_NAME_CHARS, "a field")?;
        options.validate(field_type)?;
        let count: i64 = self.store().conn().query_row(
            "SELECT count(*) FROM collection_fields
             WHERE collection_id = ?1 AND deleted_at IS NULL",
            [collection_id.to_string()],
            |row| row.get(0),
        )?;
        if count >= MAX_FIELDS as i64 {
            return Err(Error::InvalidInput(format!(
                "a collection can have at most {MAX_FIELDS} fields"
            )));
        }
        if let Some(target) = link_collection_id {
            self.get_collection(target)?;
        }
        if field_type != FieldType::Link && link_collection_id.is_some() {
            return Err(Error::InvalidInput(
                "only a link field can name a collection to link to".into(),
            ));
        }
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        let position = count;
        self.store().conn().execute(
            "INSERT INTO collection_fields
             (id, collection_id, name, type, position, options, link_collection_id,
              created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10)",
            params![
                id.to_string(),
                collection_id.to_string(),
                name,
                field_type.as_str(),
                position,
                serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_owned()),
                link_collection_id.map(|id| id.to_string()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(CollectionField {
            id,
            collection_id,
            name,
            field_type,
            position,
            options,
            link_collection_id,
        })
    }

    /// Rename a field or change its choices. The type stays: stored values were
    /// validated against it.
    pub fn update_field(
        &mut self,
        id: Uuid,
        name: &str,
        options: FieldOptions,
        link_collection_id: Option<Uuid>,
    ) -> Result<CollectionField> {
        let field = self.get_field(id)?;
        let name = clean_name(name, MAX_FIELD_NAME_CHARS, "a field")?;
        options.validate(field.field_type)?;
        if field.field_type != FieldType::Link && link_collection_id.is_some() {
            return Err(Error::InvalidInput(
                "only a link field can name a collection to link to".into(),
            ));
        }
        if let Some(target) = link_collection_id {
            self.get_collection(target)?;
        }
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "UPDATE collection_fields
             SET name = ?2, options = ?3, link_collection_id = ?4,
                 updated_at = ?5, hlc = ?6, device_id = ?7
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                name,
                serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_owned()),
                link_collection_id.map(|id| id.to_string()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        self.get_field(id)
    }

    /// Put the collection's fields in the given order. Every live field must be
    /// named exactly once.
    pub fn reorder_fields(&mut self, collection_id: Uuid, field_ids: &[Uuid]) -> Result<()> {
        let fields = self.list_fields(collection_id)?;
        if fields.len() != field_ids.len()
            || !fields.iter().all(|field| field_ids.contains(&field.id))
        {
            return Err(Error::InvalidInput(
                "the new order must name every field once".into(),
            ));
        }
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        for (position, id) in field_ids.iter().enumerate() {
            tx.execute(
                "UPDATE collection_fields SET position = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![id.to_string(), position as i64, now, hlc, device],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove a field and its stored values. Entry pages and other fields stay.
    pub fn delete_field(&mut self, id: Uuid) -> Result<()> {
        self.get_field(id)?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM entry_values WHERE field_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "UPDATE collection_fields SET deleted_at = ?2, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), now, hlc, device],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_views(&self, collection_id: Uuid) -> Result<Vec<CollectionView>> {
        self.get_collection(collection_id)?;
        let mut stmt = self.store().conn().prepare(
            "SELECT id, collection_id, name, position, options FROM collection_views
             WHERE collection_id = ?1 AND deleted_at IS NULL
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map([collection_id.to_string()], view_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_view(&self, id: Uuid) -> Result<CollectionView> {
        self.store()
            .conn()
            .query_row(
                "SELECT id, collection_id, name, position, options FROM collection_views
                 WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                view_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::InvalidInput("that view does not exist".into()))
    }

    pub fn create_view(
        &mut self,
        collection_id: Uuid,
        name: &str,
        options: ViewOptions,
    ) -> Result<CollectionView> {
        self.get_collection(collection_id)?;
        validate_view_options(self, collection_id, &options)?;
        let name = clean_name(name, MAX_FIELD_NAME_CHARS, "a view")?;
        let count: i64 = self.store().conn().query_row(
            "SELECT count(*) FROM collection_views
             WHERE collection_id = ?1 AND deleted_at IS NULL",
            [collection_id.to_string()],
            |row| row.get(0),
        )?;
        if count >= MAX_VIEWS as i64 {
            return Err(Error::InvalidInput(format!(
                "a collection can have at most {MAX_VIEWS} saved views"
            )));
        }
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "INSERT INTO collection_views
             (id, collection_id, name, position, options, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
            params![
                id.to_string(),
                collection_id.to_string(),
                name,
                count,
                serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_owned()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(CollectionView {
            id,
            collection_id,
            name,
            position: count,
            options,
        })
    }

    pub fn update_view(
        &mut self,
        id: Uuid,
        name: &str,
        options: ViewOptions,
    ) -> Result<CollectionView> {
        let view = self.get_view(id)?;
        validate_view_options(self, view.collection_id, &options)?;
        let name = clean_name(name, MAX_FIELD_NAME_CHARS, "a view")?;
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "UPDATE collection_views
             SET name = ?2, options = ?3, updated_at = ?4, hlc = ?5, device_id = ?6
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                name,
                serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_owned()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        self.get_view(id)
    }

    pub fn delete_view(&mut self, id: Uuid) -> Result<()> {
        self.get_view(id)?;
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "UPDATE collection_views SET deleted_at = ?2, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        Ok(())
    }
}

fn view_from_row(row: &Row<'_>) -> rusqlite::Result<CollectionView> {
    let id: String = row.get(0)?;
    let collection_id: String = row.get(1)?;
    let options: String = row.get(4)?;
    Ok(CollectionView {
        id: parse_uuid(0, &id)?,
        collection_id: parse_uuid(1, &collection_id)?,
        name: row.get(2)?,
        position: row.get(3)?,
        options: serde_json::from_str(&options).unwrap_or_default(),
    })
}

/// Everything a saved view names must exist in the collection, so a view
/// cannot be stored pointing at a page's field for another list.
pub fn validate_view_options(
    ws: &Workspace,
    collection_id: Uuid,
    options: &ViewOptions,
) -> Result<()> {
    let fields = ws.list_fields(collection_id)?;
    let known = |id: Uuid| fields.iter().any(|field| field.id == id);
    if let Some(filter) = &options.filter {
        for condition in filter.all_conditions() {
            if let Some(field_id) = condition.field_id {
                if !known(field_id) {
                    return Err(Error::InvalidInput(
                        "a filter names a field this collection does not have".into(),
                    ));
                }
            }
        }
    }
    for key in &options.sort {
        if let Some(field_id) = key.field_id {
            if !known(field_id) {
                return Err(Error::InvalidInput(
                    "a sort names a field this collection does not have".into(),
                ));
            }
        }
    }
    if let Some(group) = options.group_field_id {
        let field = fields
            .iter()
            .find(|field| field.id == group)
            .ok_or_else(|| Error::InvalidInput("the board groups by an unknown field".into()))?;
        if field.field_type != FieldType::Select {
            return Err(Error::InvalidInput(
                "a board groups by a select field".into(),
            ));
        }
    }
    Ok(())
}

/// A field type from text, for the CSV importer and the UI form.
pub fn parse_field_type(text: &str) -> Result<FieldType> {
    FieldType::parse(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;

    pub(crate) fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    #[test]
    fn collections_and_fields_round_trip_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws
            .create_collection(
                "Books",
                Some("book".into()),
                Some("What I read".into()),
                false,
            )
            .unwrap();
        assert_eq!(ws.resolve_collection("books").unwrap().id, books.id);
        let author = ws
            .create_field(
                books.id,
                "Author",
                FieldType::Text,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        let status = ws
            .create_field(
                books.id,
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
        let fields = ws.list_fields(books.id).unwrap();
        assert_eq!(
            fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["Author", "Status"]
        );

        ws.reorder_fields(books.id, &[status.id, author.id])
            .unwrap();
        assert_eq!(ws.list_fields(books.id).unwrap()[0].id, status.id);

        let renamed = ws
            .update_field(author.id, "Writer", FieldOptions::default(), None)
            .unwrap();
        assert_eq!(renamed.id, author.id);
        assert!(
            ws.update_collection(books.id, "Reading", None, None, true)
                .unwrap()
                .private
        );
        // Renaming the collection keeps its entries and their values.
        let entry = ws.create_entry(books.id, "Dune").unwrap();
        ws.set_entry_value(entry.id, author.id, "Frank Herbert".into())
            .unwrap();
        ws.update_collection(books.id, "Books 2026", None, None, false)
            .unwrap();
        let loaded = ws.get_entry(entry.id).unwrap();
        assert_eq!(loaded.values[&author.id], "Frank Herbert");
        assert_eq!(loaded.collection_id, books.id);
    }

    #[test]
    fn a_select_needs_choices_and_a_type_cannot_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let c = ws.create_collection("C", None, None, false).unwrap();
        assert!(ws
            .create_field(c.id, "S", FieldType::Select, FieldOptions::default(), None)
            .is_err());
        let field = ws
            .create_field(
                c.id,
                "S",
                FieldType::Select,
                FieldOptions {
                    choices: vec![Choice {
                        id: "a".into(),
                        name: "A".into(),
                        color: "grey".into(),
                    }],
                    include_time: false,
                },
                None,
            )
            .unwrap();
        // Updating choices keeps the type and the id.
        let updated = ws
            .update_field(
                field.id,
                "S",
                FieldOptions {
                    choices: vec![
                        Choice {
                            id: "a".into(),
                            name: "A".into(),
                            color: "grey".into(),
                        },
                        Choice {
                            id: "b".into(),
                            name: "B".into(),
                            color: "red".into(),
                        },
                    ],
                    include_time: false,
                },
                None,
            )
            .unwrap();
        assert_eq!(updated.field_type, FieldType::Select);
        assert_eq!(updated.options.choices.len(), 2);
    }

    #[test]
    fn a_built_in_collection_needs_confirmation_to_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let tasks = ws
            .resolve_collection("tasks")
            .expect("tasks is created for every vault");
        assert!(ws.delete_collection(tasks.id, false).is_err());
        ws.delete_collection(tasks.id, true).unwrap();
        assert!(ws.resolve_collection("tasks").is_err());
    }
}
