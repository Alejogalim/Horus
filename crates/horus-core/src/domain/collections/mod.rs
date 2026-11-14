//! Collections: structured life data whose entries are ordinary pages.
//!
//! | Module | What it owns |
//! |---|---|
//! | [`schema`] | Collections, fields, saved views, and their stored shape |
//! | [`values`] | Per-type validation of one cell |
//! | [`entries`] | Entry pages, their values and their relations |
//! | [`views`] | Filters, sorting and the table/board choice |
//! | [`builtins`] | Tasks, People, Journal, Reading and Money, created once |
//! | [`csv`] | CSV parsing, importing and exporting |
//!
//! A field is always referenced by id, so renaming a field or a collection
//! never rewrites a stored value.

mod builtins;
mod csv;
mod entries;
mod relations;
mod schema;
mod values;
mod views;

pub use csv::{
    collection_csv, guess_field_type, import_csv, parse_csv, CsvImportSummary, ImportMapping,
    ImportTarget, ParsedCsv, MAX_CSV_BYTES,
};
pub use entries::CollectionEntry;
pub use relations::Relation;
pub use schema::{
    parse_field_type, Choice, Collection, CollectionField, CollectionView, FieldOptions, FieldType,
    ViewOptions,
};
pub use values::{valid_date, validate_value, MAX_TEXT_CHARS};
pub use views::{
    apply, matches, Filter, FilterCondition, FilterMatch, SortDirection, SortKey, ViewKind,
};
