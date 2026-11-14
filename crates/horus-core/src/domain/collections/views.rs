//! Filters, sorting and the shape of a saved view.
//!
//! A filter is a small JSON object: a list of conditions combined with `and` or
//! `or`. Each condition names a field (or no field, which means the entry's
//! title), an operator and a value. A sort is a list of keys; the first decides,
//! the next breaks ties. The door accepts the same JSON as a saved view id, so
//! an app can ask for "To read" by name or by reproducing its filter.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::entries::CollectionEntry;
use super::schema::{CollectionField, FieldType};
use super::values::is_empty;

/// How conditions combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FilterMatch {
    #[default]
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterCondition {
    /// The field to test. Left out for the entry's title.
    #[serde(default)]
    pub field_id: Option<Uuid>,
    /// `contains`, `is`, `is_not`, `is_empty`, `before`, `after`, `gt`, `gte`,
    /// `lt`, `lte`, `checked`, `unchecked`, `has`, `has_not`.
    pub op: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    #[serde(rename = "match", default)]
    pub logic: FilterMatch,
    #[serde(default)]
    pub conditions: Vec<FilterCondition>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            logic: FilterMatch::And,
            conditions: Vec::new(),
        }
    }
}

impl Filter {
    pub fn all_conditions(&self) -> &[FilterCondition] {
        &self.conditions
    }

    fn matches(&self, entry: &CollectionEntry, fields: &[CollectionField]) -> bool {
        if self.conditions.is_empty() {
            return true;
        }
        match self.logic {
            FilterMatch::And => self
                .conditions
                .iter()
                .all(|condition| condition.matches(entry, fields)),
            FilterMatch::Or => self
                .conditions
                .iter()
                .any(|condition| condition.matches(entry, fields)),
        }
    }
}

impl FilterCondition {
    fn matches(&self, entry: &CollectionEntry, fields: &[CollectionField]) -> bool {
        let field = self
            .field_id
            .and_then(|id| fields.iter().find(|field| field.id == id));
        let stored = match self.field_id {
            None => Value::String(entry.title.clone()),
            Some(id) => entry.values.get(&id).cloned().unwrap_or(Value::Null),
        };
        match self.op.as_str() {
            "is_empty" => is_empty(&stored),
            "checked" => stored.as_bool() == Some(true),
            "unchecked" => stored.as_bool() == Some(false),
            "contains" => {
                let Some(haystack) = stored.as_str() else {
                    return false;
                };
                let Some(needle) = self.value.as_str() else {
                    return false;
                };
                haystack.to_lowercase().contains(&needle.to_lowercase())
            }
            "is" => equal_scalar(&stored, &self.value, field),
            "is_not" => !equal_scalar(&stored, &self.value, field),
            "before" | "after" => {
                let (Some(left), Some(right)) = (stored.as_str(), self.value.as_str()) else {
                    return false;
                };
                let ordering = left.cmp(right);
                if self.op == "before" {
                    ordering == Ordering::Less
                } else {
                    ordering == Ordering::Greater
                }
            }
            "gt" | "gte" | "lt" | "lte" => {
                let (Some(left), Some(right)) = (stored.as_f64(), self.value.as_f64()) else {
                    return false;
                };
                match self.op.as_str() {
                    "gt" => left > right,
                    "gte" => left >= right,
                    "lt" => left < right,
                    _ => left <= right,
                }
            }
            "has" | "has_not" => {
                let wanted = self.value.as_str().map(str::to_owned).or_else(|| {
                    self.value
                        .as_array()
                        .and_then(|items| items.first()?.as_str().map(str::to_owned))
                });
                let Some(wanted) = wanted else { return false };
                let has = stored.as_array().is_some_and(|items| {
                    items
                        .iter()
                        .any(|item| item.as_str() == Some(wanted.as_str()))
                });
                if self.op == "has" {
                    has
                } else {
                    !has
                }
            }
            _ => false,
        }
    }
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// `is` compares text without case and numbers as numbers, so a filter reads
/// naturally in both the UI and a JSON client.
fn equal_scalar(stored: &Value, wanted: &Value, field: Option<&CollectionField>) -> bool {
    match (stored, wanted) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::String(left), Value::String(right)) => {
            let choices = field.map(|field| &field.options);
            if let Some(options) = choices {
                // A choice filter may name the choice's id or its human name.
                if let (Some(left_name), Some(right_name)) =
                    (options.choice_name(left), options.choice_name(right))
                {
                    return left_name.eq_ignore_ascii_case(right_name);
                }
            }
            left.eq_ignore_ascii_case(right)
        }
        _ => scalar_text(stored) == scalar_text(wanted),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortKey {
    /// The field to sort by. Left out for the entry's title.
    #[serde(default)]
    pub field_id: Option<Uuid>,
    #[serde(default)]
    pub direction: SortDirection,
}

/// Draw a collection as a table or as a board grouped by a select field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    #[default]
    Table,
    Board,
}

/// Keep the entries a filter allows, then order them. The order is stable: a
/// tie falls back to the id, so two reads of unchanged data agree.
pub fn apply(
    entries: Vec<CollectionEntry>,
    fields: &[CollectionField],
    filter: Option<&Filter>,
    sort: &[SortKey],
) -> Vec<CollectionEntry> {
    let mut kept: Vec<CollectionEntry> = match filter {
        Some(filter) => entries
            .into_iter()
            .filter(|entry| filter.matches(entry, fields))
            .collect(),
        None => entries,
    };
    if !sort.is_empty() {
        kept.sort_by(|left, right| compare_entries(left, right, fields, sort));
    }
    kept
}

fn compare_entries(
    left: &CollectionEntry,
    right: &CollectionEntry,
    fields: &[CollectionField],
    sort: &[SortKey],
) -> Ordering {
    for key in sort {
        let field = key
            .field_id
            .and_then(|id| fields.iter().find(|field| field.id == id));
        let left_value = key
            .field_id
            .and_then(|id| left.values.get(&id).cloned())
            .map(|value| (value, field));
        let right_value = key
            .field_id
            .and_then(|id| right.values.get(&id).cloned())
            .map(|value| (value, field));
        let left_value = match key.field_id {
            None => Some((Value::String(left.title.clone()), None)),
            Some(_) => left_value,
        };
        let right_value = match key.field_id {
            None => Some((Value::String(right.title.clone()), None)),
            Some(_) => right_value,
        };
        let ordering = match (present(&left_value), present(&right_value)) {
            (false, false) => Ordering::Equal,
            // A missing value always sits last, whichever way the sort runs.
            (false, true) => return Ordering::Greater,
            (true, false) => return Ordering::Less,
            (true, true) => compare_values(
                left_value.as_ref().map(|(value, _)| value).unwrap(),
                right_value.as_ref().map(|(value, _)| value).unwrap(),
                field,
            ),
        };
        if ordering != Ordering::Equal {
            return match key.direction {
                SortDirection::Asc => ordering,
                SortDirection::Desc => ordering.reverse(),
            };
        }
    }
    left.id.cmp(&right.id)
}

fn present(value: &Option<(Value, Option<&CollectionField>)>) -> bool {
    value.as_ref().is_some_and(|(value, _)| !is_empty(value))
}

fn compare_values(left: &Value, right: &Value, field: Option<&CollectionField>) -> Ordering {
    let field_type = field
        .map(|field| field.field_type)
        .unwrap_or(FieldType::Text);
    match field_type {
        FieldType::Number => left
            .as_f64()
            .partial_cmp(&right.as_f64())
            .unwrap_or(Ordering::Equal),
        FieldType::Checkbox => left.as_bool().cmp(&right.as_bool()),
        FieldType::Select | FieldType::MultiSelect => {
            let options = field.map(|field| &field.options);
            let rank = |value: &Value| -> usize {
                let id = match value {
                    Value::Array(items) => items.first().and_then(Value::as_str),
                    other => other.as_str(),
                };
                id.and_then(|id| options.and_then(|options| options.choice_index(id)))
                    .unwrap_or(usize::MAX)
            };
            rank(left).cmp(&rank(right))
        }
        _ => scalar_text(left)
            .unwrap_or_default()
            .to_lowercase()
            .cmp(&scalar_text(right).unwrap_or_default().to_lowercase()),
    }
}

/// A filter chosen by name against an entry, for tests and the UI's preview.
pub fn matches(entry: &CollectionEntry, fields: &[CollectionField], filter: &Filter) -> bool {
    filter.matches(entry, fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collections::schema::{Choice, FieldOptions};

    fn field(id: u128, field_type: FieldType) -> CollectionField {
        CollectionField {
            id: Uuid::from_u128(id),
            collection_id: Uuid::from_u128(1),
            name: format!("F{id}"),
            field_type,
            position: id as i64,
            options: FieldOptions::default(),
            link_collection_id: None,
        }
    }

    fn entry(title: &str, values: &[(u128, Value)]) -> CollectionEntry {
        CollectionEntry {
            id: Uuid::now_v7(),
            collection_id: Uuid::from_u128(1),
            title: title.to_owned(),
            created_at: 0,
            updated_at: 0,
            values: values
                .iter()
                .map(|(id, value)| (Uuid::from_u128(*id), value.clone()))
                .collect(),
        }
    }

    #[test]
    fn conditions_of_every_family_combine_with_and() {
        let fields = vec![
            field(10, FieldType::Text),
            field(11, FieldType::Number),
            field(12, FieldType::Checkbox),
        ];
        let filter = Filter {
            logic: FilterMatch::And,
            conditions: vec![
                FilterCondition {
                    field_id: Some(Uuid::from_u128(10)),
                    op: "contains".into(),
                    value: "read".into(),
                },
                FilterCondition {
                    field_id: Some(Uuid::from_u128(11)),
                    op: "gte".into(),
                    value: 4.into(),
                },
                FilterCondition {
                    field_id: Some(Uuid::from_u128(12)),
                    op: "checked".into(),
                    value: Value::Null,
                },
            ],
        };
        let pass = entry(
            "Reading list",
            &[(10, "to read".into()), (11, 4.into()), (12, true.into())],
        );
        let fail = entry(
            "Reading list",
            &[(10, "to read".into()), (11, 3.into()), (12, true.into())],
        );
        assert!(matches(&pass, &fields, &filter));
        assert!(!matches(&fail, &fields, &filter));
    }

    #[test]
    fn empty_and_or_conditions_and_title_filters_work() {
        let fields = vec![field(10, FieldType::Date)];
        let empty = entry("Alpha", &[]);
        assert!(matches(&empty, &fields, &Filter::default()));
        let by_title = Filter {
            logic: FilterMatch::Or,
            conditions: vec![
                FilterCondition {
                    field_id: None,
                    op: "contains".into(),
                    value: "alp".into(),
                },
                FilterCondition {
                    field_id: Some(Uuid::from_u128(10)),
                    op: "is_empty".into(),
                    value: Value::Null,
                },
            ],
        };
        assert!(matches(&empty, &fields, &by_title));
        let before = Filter {
            logic: FilterMatch::And,
            conditions: vec![FilterCondition {
                field_id: Some(Uuid::from_u128(10)),
                op: "before".into(),
                value: "2026-01-01".into(),
            }],
        };
        let dated = entry("x", &[(10, "2025-12-31".into())]);
        assert!(matches(&dated, &fields, &before));
    }

    #[test]
    fn sorting_is_multi_key_stable_and_puts_empty_last() {
        let fields = vec![field(10, FieldType::Number)];
        let mut entries = vec![
            entry("b", &[(10, 2.into())]),
            entry("a", &[(10, 1.into())]),
            entry("c", &[]),
            entry("d", &[(10, 1.into())]),
        ];
        let sorted = apply(
            std::mem::take(&mut entries),
            &fields,
            None,
            &[
                SortKey {
                    field_id: Some(Uuid::from_u128(10)),
                    direction: SortDirection::Asc,
                },
                SortKey {
                    field_id: None,
                    direction: SortDirection::Desc,
                },
            ],
        );
        let titles: Vec<&str> = sorted.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            ["d", "a", "b", "c"],
            "1s by title desc, then 2, then empty"
        );
    }

    #[test]
    fn a_choice_sorts_by_its_position_not_its_id() {
        let mut status = field(10, FieldType::Select);
        status.options.choices = vec![
            Choice {
                id: "done".into(),
                name: "Done".into(),
                color: "green".into(),
            },
            Choice {
                id: "todo".into(),
                name: "Todo".into(),
                color: "grey".into(),
            },
        ];
        let fields = vec![status];
        let sorted = apply(
            vec![
                entry("a", &[(10, "done".into())]),
                entry("b", &[(10, "todo".into())]),
            ],
            &fields,
            None,
            &[SortKey {
                field_id: Some(Uuid::from_u128(10)),
                direction: SortDirection::Asc,
            }],
        );
        assert_eq!(sorted[0].title, "a", "Done is the first choice");
    }
}
