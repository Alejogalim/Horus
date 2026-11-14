//! The collections Horus prepares for a new vault.
//!
//! Tasks, People, Journal, Reading and Expenses are ready from the first
//! minute, with sensible fields, and are created once: opening the vault again
//! never duplicates them. The owner may add fields and save views; deleting a
//! built-in needs an explicit confirmation. Journal, People and Expenses start
//! Private, so no paired app can read them until the owner says otherwise.

use serde_json::Value;
use uuid::Uuid;

use super::schema::{Choice, FieldOptions, FieldType, ViewOptions};
use super::views::{Filter, FilterCondition, FilterMatch, SortDirection, SortKey, ViewKind};
use crate::domain::Workspace;
use crate::Result;

/// A stable id for a built-in thing, so re-running this module recognises what
/// it made and two devices agree without storing a table of ids.
fn builtin_id(n: u128) -> Uuid {
    Uuid::from_u128(0x0190_a000_0000_7000_8000_0000_0000_0000 + n)
}

struct FieldSpec {
    name: &'static str,
    field_type: FieldType,
    choices: &'static [(&'static str, &'static str, &'static str)],
    include_time: bool,
}

const NONE: &[(&str, &str, &str)] = &[];

const STATUS: &[(&str, &str, &str)] = &[
    ("todo", "Todo", "stone"),
    ("doing", "In progress", "amber"),
    ("done", "Done", "green"),
];

const READING_STATUS: &[(&str, &str, &str)] = &[
    ("to-read", "To read", "amber"),
    ("reading", "Reading", "blue"),
    ("finished", "Finished", "green"),
];

struct CollectionSpec {
    built_in: &'static str,
    name: &'static str,
    icon: &'static str,
    description: &'static str,
    private: bool,
    fields: &'static [FieldSpec],
}

const BUILT_INS: &[CollectionSpec] = &[
    CollectionSpec {
        built_in: "tasks",
        name: "Tasks",
        icon: "check",
        description: "Things to do, with a status, a due date and a done box.",
        private: false,
        fields: &[
            FieldSpec {
                name: "Status",
                field_type: FieldType::Select,
                choices: STATUS,
                include_time: false,
            },
            FieldSpec {
                name: "Due",
                field_type: FieldType::Date,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Done",
                field_type: FieldType::Checkbox,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Priority",
                field_type: FieldType::Select,
                choices: &[
                    ("low", "Low", "stone"),
                    ("medium", "Medium", "amber"),
                    ("high", "High", "red"),
                ],
                include_time: false,
            },
            FieldSpec {
                name: "Project",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
        ],
    },
    CollectionSpec {
        built_in: "people",
        name: "People",
        icon: "apps",
        description: "The people in your life: how to reach them and when you met.",
        private: true,
        fields: &[
            FieldSpec {
                name: "Email",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Phone",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Birthday",
                field_type: FieldType::Date,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Relation",
                field_type: FieldType::Select,
                choices: &[
                    ("family", "Family", "red"),
                    ("friend", "Friend", "amber"),
                    ("work", "Work", "blue"),
                    ("other", "Other", "stone"),
                ],
                include_time: false,
            },
            FieldSpec {
                name: "Notes",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
        ],
    },
    CollectionSpec {
        built_in: "journal",
        name: "Journal",
        icon: "life",
        description: "One entry a day, Private until you say otherwise.",
        private: true,
        fields: &[
            FieldSpec {
                name: "Date",
                field_type: FieldType::Date,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Mood",
                field_type: FieldType::Select,
                choices: &[
                    ("calm", "Calm", "blue"),
                    ("good", "Good", "green"),
                    ("low", "Low", "stone"),
                    ("energised", "Energised", "amber"),
                ],
                include_time: false,
            },
        ],
    },
    CollectionSpec {
        built_in: "reading",
        name: "Reading",
        icon: "life",
        description: "What you are reading, and what you thought of it.",
        private: false,
        fields: &[
            FieldSpec {
                name: "Author",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Status",
                field_type: FieldType::Select,
                choices: READING_STATUS,
                include_time: false,
            },
            FieldSpec {
                name: "Rating",
                field_type: FieldType::Number,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Finished",
                field_type: FieldType::Date,
                choices: NONE,
                include_time: false,
            },
        ],
    },
    CollectionSpec {
        built_in: "expenses",
        name: "Expenses",
        icon: "shield",
        description: "What you spend, in one Private list.",
        private: true,
        fields: &[
            FieldSpec {
                name: "Amount",
                field_type: FieldType::Number,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Currency",
                field_type: FieldType::Select,
                choices: &[
                    ("sek", "SEK", "blue"),
                    ("eur", "EUR", "amber"),
                    ("usd", "USD", "green"),
                    ("gbp", "GBP", "red"),
                ],
                include_time: false,
            },
            FieldSpec {
                name: "Date",
                field_type: FieldType::Date,
                choices: NONE,
                include_time: false,
            },
            FieldSpec {
                name: "Category",
                field_type: FieldType::Select,
                choices: &[
                    ("food", "Food", "amber"),
                    ("transport", "Transport", "blue"),
                    ("home", "Home", "stone"),
                    ("study", "Study", "green"),
                    ("fun", "Fun", "red"),
                    ("other", "Other", "stone"),
                ],
                include_time: false,
            },
            FieldSpec {
                name: "Description",
                field_type: FieldType::Text,
                choices: NONE,
                include_time: false,
            },
        ],
    },
];

impl Workspace {
    /// Create any built-in collection that is missing. Safe to call on every
    /// open: one kind exists at most once.
    pub fn ensure_builtin_collections(&mut self) -> Result<()> {
        for (index, spec) in BUILT_INS.iter().enumerate() {
            let exists: bool = self.store().conn().query_row(
                "SELECT EXISTS (SELECT 1 FROM collections
                 WHERE built_in = ?1 AND deleted_at IS NULL)",
                [spec.built_in],
                |row| row.get(0),
            )?;
            if exists {
                continue;
            }
            self.install_builtin(index, spec)?;
        }
        Ok(())
    }

    fn install_builtin(&mut self, index: usize, spec: &CollectionSpec) -> Result<()> {
        let collection_id = builtin_id(index as u128 + 1);
        let (now, hlc) = self.clock.tick();
        self.store().conn().execute(
            "INSERT INTO collections
             (id, name, icon, description, built_in, private, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9)",
            rusqlite::params![
                collection_id.to_string(),
                spec.name,
                spec.icon,
                spec.description,
                spec.built_in,
                spec.private as i64,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        let mut field_ids: Vec<(String, Uuid)> = Vec::new();
        for (position, field) in spec.fields.iter().enumerate() {
            let field_id = builtin_id(1000 + (index as u128 * 100) + position as u128);
            let options = FieldOptions {
                choices: field
                    .choices
                    .iter()
                    .map(|(id, name, color)| Choice {
                        id: (*id).to_owned(),
                        name: (*name).to_owned(),
                        color: (*color).to_owned(),
                    })
                    .collect(),
                include_time: field.include_time,
            };
            self.store().conn().execute(
                "INSERT INTO collection_fields
                 (id, collection_id, name, type, position, options, link_collection_id,
                  created_at, updated_at, hlc, device_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?7, ?8, ?9)",
                rusqlite::params![
                    field_id.to_string(),
                    collection_id.to_string(),
                    field.name,
                    field.field_type.as_str(),
                    position as i64,
                    serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_owned()),
                    now,
                    hlc,
                    self.device_id.to_string()
                ],
            )?;
            field_ids.push((field.name.to_owned(), field_id));
        }
        // A first saved view, so the two example views from the plan exist out
        // of the box: open tasks and books still to read.
        match spec.built_in {
            "tasks" => {
                let done = field_ids
                    .iter()
                    .find(|(name, _)| name == "Done")
                    .map(|(_, id)| *id);
                if let Some(done) = done {
                    self.create_view(
                        collection_id,
                        "Open",
                        ViewOptions {
                            filter: Some(Filter {
                                logic: FilterMatch::And,
                                conditions: vec![FilterCondition {
                                    field_id: Some(done),
                                    op: "unchecked".into(),
                                    value: Value::Null,
                                }],
                            }),
                            sort: Vec::new(),
                            kind: ViewKind::Table,
                            group_field_id: None,
                        },
                    )?;
                }
            }
            "reading" => {
                let status = field_ids
                    .iter()
                    .find(|(name, _)| name == "Status")
                    .map(|(_, id)| *id);
                if let Some(status) = status {
                    self.create_view(
                        collection_id,
                        "To read",
                        ViewOptions {
                            filter: Some(Filter {
                                logic: FilterMatch::And,
                                conditions: vec![FilterCondition {
                                    field_id: Some(status),
                                    op: "is".into(),
                                    value: Value::String("to-read".into()),
                                }],
                            }),
                            sort: vec![SortKey {
                                field_id: None,
                                direction: SortDirection::Asc,
                            }],
                            kind: ViewKind::Table,
                            group_field_id: None,
                        },
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn built_ins_are_created_once_with_their_fields_and_views() {
        let dir = tempfile::tempdir().unwrap();
        let ws = open(dir.path());
        let names: Vec<String> = ws
            .list_collections()
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["Tasks", "People", "Journal", "Reading", "Expenses"]);

        // Opening the vault again does not duplicate anything.
        drop(ws);
        let ws = open(dir.path());
        assert_eq!(ws.list_collections().unwrap().len(), 5);

        let reading = ws.resolve_collection("Reading").unwrap();
        let fields = ws.list_fields(reading.id).unwrap();
        assert_eq!(
            fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["Author", "Status", "Rating", "Finished"]
        );
        assert_eq!(ws.list_views(reading.id).unwrap()[0].name, "To read");

        // Journal, People and Money start Private.
        for name in ["Journal", "People", "Expenses"] {
            assert!(ws.resolve_collection(name).unwrap().private, "{name}");
        }
        assert!(!ws.resolve_collection("Tasks").unwrap().private);
        assert_eq!(
            ws.resolve_collection("Tasks").unwrap().built_in.as_deref(),
            Some("tasks")
        );
    }
}
