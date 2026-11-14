//! The reverse side of a link field.
//!
//! A relation is stored once, in the source entry's cell. The target's
//! "linked from" list is a query over every link value that names it, so both
//! sides read the same row: clearing either side clears the link, and no
//! second copy can drift.

use uuid::Uuid;

use crate::domain::Workspace;
use crate::Result;

/// One "linked from" line: the source entry and the field it points through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub field_id: Uuid,
    pub field_name: String,
    /// The collection that owns the field (and the source entry).
    pub collection_id: Uuid,
    pub entry_id: Uuid,
    pub title: String,
}

impl Workspace {
    /// Every entry pointing at `entry_id` through a link field.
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
}
