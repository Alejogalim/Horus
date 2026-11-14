//! CSV out of and into a collection.
//!
//! The parser is deliberately forgiving: it detects the delimiter, skips empty
//! rows, handles quoted cells with commas and newlines, strips a byte-order
//! mark and reports a bad row instead of abandoning the file. Import maps
//! columns to fields (or creates fields with a guessed type) and validates every
//! cell through the same rules as the editor, so a bad cell is skipped with a
//! count rather than stored wrongly.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::entries::CollectionEntry;
use super::schema::{Choice, CollectionField, FieldOptions, FieldType};
use super::values::{valid_date, valid_url};
use crate::domain::Workspace;
use crate::{Error, Result};

pub const MAX_CSV_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCsv {
    pub delimiter: char,
    pub has_header: bool,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// One sentence per row that could not be read cleanly.
    pub errors: Vec<String>,
}

impl ParsedCsv {
    pub fn total_rows(&self) -> usize {
        self.rows.len()
    }
}

/// Parse CSV text. Never fails: a broken row becomes an error line and the rest
/// is still usable.
pub fn parse_csv(text: &str) -> ParsedCsv {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delimiter = detect_delimiter(text);
    let (records, mut errors) = split_records(text, delimiter);
    let mut rows: Vec<Vec<String>> = records
        .into_iter()
        .filter(|row| !row.iter().all(|cell| cell.trim().is_empty()))
        .collect();
    if rows.is_empty() {
        return ParsedCsv {
            delimiter,
            has_header: false,
            headers: Vec::new(),
            rows: Vec::new(),
            errors,
        };
    }
    let has_header = looks_like_header(&rows);
    let headers = if has_header {
        let header = rows.remove(0);
        let mut headers = normalise_headers(header);
        // Duplicate header names get a number, so mapping stays unambiguous.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for header in &mut headers {
            let key = header.to_lowercase();
            let count = seen.entry(key).or_insert(0);
            *count += 1;
            if *count > 1 {
                *header = format!("{header} {}", *count);
            }
        }
        headers
    } else {
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        (1..=width).map(|n| format!("Column {n}")).collect()
    };

    // Every row has one cell per header; a longer row is an error and is cut,
    // a shorter one is padded.
    let width = headers.len();
    for (index, row) in rows.iter_mut().enumerate() {
        if row.len() > width {
            errors.push(format!(
                "Row {} has {} cells but the header has {width}; the extra cells were ignored",
                index + 1,
                row.len()
            ));
            row.truncate(width);
        }
        while row.len() < width {
            row.push(String::new());
        }
    }

    ParsedCsv {
        delimiter,
        has_header,
        headers,
        rows,
        errors,
    }
}

fn detect_delimiter(text: &str) -> char {
    let mut counts = [0usize; 3];
    let candidates = [',', ';', '\t'];
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            '\n' if !quoted => break,
            _ if !quoted => {
                if let Some(index) = candidates.iter().position(|candidate| *candidate == ch) {
                    counts[index] += 1;
                }
            }
            _ => {}
        }
    }
    let best = counts
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| **count)
        .map(|(index, _)| index)
        .unwrap_or(0);
    candidates[best]
}

/// Split into records, honouring quotes. Inside a quoted cell a doubled quote is
/// one quote, and commas and newlines are data. Line endings become `\n`.
fn split_records(text: &str, delimiter: char) -> (Vec<Vec<String>>, Vec<String>) {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut quote_open_at_line = 0usize;
    let mut line = 1usize;
    let mut errors = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            match ch {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        cell.push('"');
                    } else {
                        quoted = false;
                    }
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    cell.push('\n');
                    line += 1;
                }
                other => cell.push(other),
            }
            continue;
        }
        match ch {
            '"' if cell.is_empty() => {
                quoted = true;
                quote_open_at_line = line;
            }
            '"' => {
                // A quote in the middle of an unquoted cell is literal.
                cell.push('"');
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line += 1;
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            '\n' => {
                line += 1;
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            c if c == delimiter => record.push(std::mem::take(&mut cell)),
            other => cell.push(other),
        }
    }
    if quoted {
        errors.push(format!(
            "A quoted cell starting on line {quote_open_at_line} was never closed"
        ));
    }
    if !cell.is_empty() || !record.is_empty() {
        record.push(cell);
        records.push(record);
    }
    (records, errors)
}

const HEADER_WORDS: &[&str] = &[
    "title",
    "name",
    "author",
    "status",
    "date",
    "amount",
    "currency",
    "category",
    "email",
    "phone",
    "rating",
    "finished",
    "due",
    "done",
    "notes",
    "description",
    "project",
    "priority",
    "mood",
    "relation",
    "birthday",
];

fn looks_like_header(rows: &[Vec<String>]) -> bool {
    let Some(first) = rows.first() else {
        return false;
    };
    if first.iter().all(|cell| cell.trim().is_empty()) {
        return false;
    }
    let known = first.iter().any(|cell| {
        HEADER_WORDS
            .iter()
            .any(|word| cell.trim().eq_ignore_ascii_case(word))
    });
    if known {
        return true;
    }
    let Some(second) = rows.get(1) else {
        // A single row of words is more useful as a header than as one entry.
        return first
            .iter()
            .filter(|cell| !cell.trim().is_empty())
            .any(|cell| cell_kind(cell) == CellKind::Text);
    };
    // A label row usually differs in shape from the data under it; two rows of
    // the same shape are data.
    first.iter().zip(second.iter()).any(|(left, right)| {
        !left.trim().is_empty()
            && cell_kind(left) == CellKind::Text
            && cell_kind(right) != CellKind::Text
    })
}

fn normalise_headers(header: Vec<String>) -> Vec<String> {
    header
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let name = name.trim().to_owned();
            if name.is_empty() {
                format!("Column {}", index + 1)
            } else {
                name
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellKind {
    Empty,
    Number,
    Bool,
    Date,
    Url,
    Text,
}

fn cell_kind(cell: &str) -> CellKind {
    let cell = cell.trim();
    if cell.is_empty() {
        CellKind::Empty
    } else if cell.parse::<f64>().is_ok() {
        CellKind::Number
    } else if parse_bool(cell).is_some() {
        CellKind::Bool
    } else if valid_date(cell) {
        CellKind::Date
    } else if valid_url(cell) {
        CellKind::Url
    } else {
        CellKind::Text
    }
}

fn parse_bool(cell: &str) -> Option<bool> {
    match cell.trim().to_lowercase().as_str() {
        "true" | "yes" | "y" | "x" | "checked" => Some(true),
        "false" | "no" | "n" | "" | "unchecked" => Some(false),
        _ => None,
    }
}

/// The best type for a column, so a new field created by an import is not all
/// text.
pub fn guess_field_type(values: &[String]) -> FieldType {
    let mut kind = CellKind::Empty;
    for value in values {
        let this = cell_kind(value);
        if this == CellKind::Empty {
            continue;
        }
        kind = match (kind, this) {
            (CellKind::Empty, first) => first,
            (current, next) if current == next => current,
            (CellKind::Number, CellKind::Text) | (CellKind::Text, CellKind::Number) => {
                CellKind::Text
            }
            // Anything mixed that is not plainly text falls back to text.
            _ => CellKind::Text,
        };
    }
    match kind {
        CellKind::Number => FieldType::Number,
        CellKind::Bool => FieldType::Checkbox,
        CellKind::Date => FieldType::Date,
        CellKind::Url => FieldType::Url,
        _ => FieldType::Text,
    }
}

/// One CSV column's destination during an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum ImportTarget {
    Skip,
    Title,
    Existing {
        field_id: Uuid,
    },
    New {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        field_type: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportMapping {
    pub column: usize,
    #[serde(flatten)]
    pub target: ImportTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CsvImportSummary {
    pub collection_id: Uuid,
    pub collection_name: String,
    pub entries_created: usize,
    pub fields_created: usize,
    pub skipped_cells: usize,
}

/// Import parsed rows into a new collection (when `collection_id` is null) or an
/// existing one. A cell that cannot be converted is counted and left empty.
pub fn import_csv(
    ws: &mut Workspace,
    parsed: &ParsedCsv,
    collection_id: Option<Uuid>,
    suggested_name: &str,
    mapping: &[ImportMapping],
) -> Result<CsvImportSummary> {
    if parsed.headers.is_empty() {
        return Err(Error::InvalidInput("the file has no columns".into()));
    }
    let (collection_id, collection_name) = match collection_id {
        Some(id) => (id, ws.get_collection(id)?.name),
        None => {
            let name = if suggested_name.trim().is_empty() {
                "Imported list"
            } else {
                suggested_name.trim()
            };
            let created = ws.create_collection(name, None, None, false)?;
            (created.id, created.name)
        }
    };

    // Map each column to a field, creating the new ones first.
    let mut column_field: HashMap<usize, Uuid> = HashMap::new();
    let mut title_column: Option<usize> = None;
    let mut fields_created = 0usize;
    for entry in mapping {
        if entry.column >= parsed.headers.len() {
            continue;
        }
        match &entry.target {
            ImportTarget::Skip => {}
            ImportTarget::Title => title_column = Some(entry.column),
            ImportTarget::Existing { field_id } => {
                column_field.insert(entry.column, *field_id);
            }
            ImportTarget::New { name, field_type } => {
                let values: Vec<String> = parsed
                    .rows
                    .iter()
                    .filter_map(|row| row.get(entry.column).cloned())
                    .collect();
                let field_type = match field_type {
                    Some(text) => FieldType::parse(text)?,
                    None => guess_field_type(&values),
                };
                let name = name
                    .clone()
                    .unwrap_or_else(|| parsed.headers[entry.column].clone());
                // A new select gets one choice per distinct value, so the
                // column's words become the list's vocabulary instead of being
                // dropped.
                let options = if field_type.has_choices() {
                    FieldOptions {
                        choices: choices_from(&values),
                        include_time: false,
                    }
                } else {
                    FieldOptions::default()
                };
                let field = ws.create_field(collection_id, &name, field_type, options, None)?;
                column_field.insert(entry.column, field.id);
                fields_created += 1;
            }
        }
    }
    // No column was named as the title: use one called "Title" or "Name", else
    // the first mapped column.
    if title_column.is_none() {
        title_column = parsed
            .headers
            .iter()
            .position(|header| {
                header.eq_ignore_ascii_case("title") || header.eq_ignore_ascii_case("name")
            })
            .or_else(|| column_field.keys().min().copied());
    }

    // Field metadata is needed to convert each cell.
    let fields: HashMap<Uuid, CollectionField> = ws
        .list_fields(collection_id)?
        .into_iter()
        .map(|field| (field.id, field))
        .collect();
    // Link cells resolve by title. Each collection has its own map, and a
    // global one serves fields that may link to any entry.
    let mut titles_by_collection: HashMap<Uuid, HashMap<String, Uuid>> = HashMap::new();
    let mut global_titles: HashMap<String, Uuid> = HashMap::new();
    for collection in ws.list_collections()? {
        let mut titles = HashMap::new();
        for entry in ws.collection_entries(collection.id)? {
            let title = entry.title.trim().to_lowercase();
            titles.entry(title.clone()).or_insert(entry.id);
            global_titles.entry(title).or_insert(entry.id);
        }
        titles_by_collection.insert(collection.id, titles);
    }

    let mut entries_created = 0usize;
    let mut skipped_cells = 0usize;
    for row in &parsed.rows {
        let title = title_column
            .and_then(|column| row.get(column))
            .map(|cell| cell.trim().to_owned())
            .filter(|cell| !cell.is_empty())
            .or_else(|| {
                row.iter()
                    .map(|cell| cell.trim())
                    .find(|cell| !cell.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Untitled".to_owned());
        let entry = ws.create_entry(collection_id, &title)?;
        for (column, field_id) in &column_field {
            let Some(raw) = row.get(*column) else {
                continue;
            };
            if raw.trim().is_empty() {
                continue;
            }
            let Some(field) = fields.get(field_id) else {
                continue;
            };
            let titles = field
                .link_collection_id
                .and_then(|target| titles_by_collection.get(&target))
                .unwrap_or(&global_titles);
            match cell_value(field, raw, titles) {
                Some(value) => {
                    if ws.set_entry_value(entry.id, *field_id, value).is_err() {
                        skipped_cells += 1;
                    }
                }
                None => skipped_cells += 1,
            }
        }
        // A later row may link to this one by its title.
        let title = entry.title.trim().to_lowercase();
        titles_by_collection
            .entry(collection_id)
            .or_default()
            .entry(title.clone())
            .or_insert(entry.id);
        global_titles.entry(title).or_insert(entry.id);
        entries_created += 1;
    }
    Ok(CsvImportSummary {
        collection_id,
        collection_name,
        entries_created,
        fields_created,
        skipped_cells,
    })
}

/// The distinct non-empty values of a column, as choices with stable slugs.
fn choices_from(values: &[String]) -> Vec<Choice> {
    let mut choices: Vec<Choice> = Vec::new();
    for value in values {
        let name = value.trim();
        if name.is_empty()
            || choices
                .iter()
                .any(|choice| choice.name.eq_ignore_ascii_case(name))
        {
            continue;
        }
        let mut id: String = name
            .to_lowercase()
            .chars()
            .map(|ch| if ch.is_alphanumeric() { ch } else { '-' })
            .collect();
        id = id.trim_matches('-').to_owned();
        if id.is_empty() {
            id = format!("choice-{}", choices.len() + 1);
        }
        while choices.iter().any(|choice| choice.id == id) {
            id.push('-');
        }
        choices.push(Choice {
            id,
            name: name.to_owned(),
            color: "stone".to_owned(),
        });
    }
    choices
}

/// Convert one CSV cell to the JSON a field expects, or `None` when it cannot.
fn cell_value(field: &CollectionField, raw: &str, titles: &HashMap<String, Uuid>) -> Option<Value> {
    let text = raw.trim();
    match field.field_type {
        FieldType::Text => Some(Value::String(text.to_owned())),
        FieldType::Number => text.parse::<f64>().ok().map(|number| {
            serde_json::Number::from_f64(number)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }),
        FieldType::Date => {
            if valid_date(text) {
                Some(Value::String(text.to_owned()))
            } else {
                None
            }
        }
        FieldType::Checkbox => parse_bool(text).map(Value::Bool),
        FieldType::Select => {
            let choice = field.options.choices.iter().find(|choice| {
                choice.id.eq_ignore_ascii_case(text) || choice.name.eq_ignore_ascii_case(text)
            })?;
            Some(Value::String(choice.id.clone()))
        }
        FieldType::MultiSelect => {
            let mut ids = Vec::new();
            for part in text
                .split([';', '|'])
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                let choice = field.options.choices.iter().find(|choice| {
                    choice.id.eq_ignore_ascii_case(part) || choice.name.eq_ignore_ascii_case(part)
                })?;
                if !ids.contains(&choice.id) {
                    ids.push(choice.id.clone());
                }
            }
            (!ids.is_empty()).then(|| Value::Array(ids.into_iter().map(Value::String).collect()))
        }
        FieldType::Link => titles
            .get(&text.to_lowercase())
            .map(|id| Value::String(id.to_string())),
        FieldType::Url => valid_url(text).then(|| Value::String(text.to_owned())),
    }
}

/// The CSV for one collection: a Title column, then one column per field.
pub fn collection_csv(
    fields: &[CollectionField],
    entries: &[CollectionEntry],
    titles: &HashMap<Uuid, String>,
) -> String {
    let mut lines = Vec::new();
    let mut header = vec!["Title".to_owned()];
    header.extend(fields.iter().map(|field| field.name.clone()));
    lines.push(write_row(&header));
    for entry in entries {
        let mut row = vec![entry.title.clone()];
        for field in fields {
            let value = entry.values.get(&field.id);
            row.push(
                value
                    .map(|value| format_value(field, value, titles))
                    .unwrap_or_default(),
            );
        }
        lines.push(write_row(&row));
    }
    lines.join("\n") + "\n"
}

fn format_value(field: &CollectionField, value: &Value, titles: &HashMap<Uuid, String>) -> String {
    match field.field_type {
        FieldType::Checkbox => value.as_bool().unwrap_or(false).to_string(),
        FieldType::Select => value
            .as_str()
            .map(|id| {
                field
                    .options
                    .choice_name(id)
                    .map(str::to_owned)
                    .unwrap_or_else(|| id.to_owned())
            })
            .unwrap_or_default(),
        FieldType::MultiSelect => value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|id| {
                        field
                            .options
                            .choice_name(id)
                            .map(str::to_owned)
                            .unwrap_or_else(|| id.to_owned())
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default(),
        FieldType::Link => value
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .and_then(|id| titles.get(&id).cloned())
            .or_else(|| value.as_str().map(str::to_owned))
            .unwrap_or_default(),
        _ => match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            Value::Null => String::new(),
            other => other.to_string(),
        },
    }
}

fn write_row(cells: &[String]) -> String {
    cells
        .iter()
        .map(|cell| {
            let needs_quotes = cell.contains([',', '"', '\n', '\r']);
            if needs_quotes {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl Workspace {
    /// Write one CSV per collection beside the exported pages, returning how
    /// many were written. Called from the Markdown export.
    pub fn export_collection_csvs(&self, root: &Path) -> Result<usize> {
        let titles: HashMap<Uuid, String> = self
            .list_pages()?
            .into_iter()
            .map(|page| (page.id, page.title))
            .collect();
        let mut written = 0usize;
        let mut used = std::collections::HashSet::new();
        for collection in self.list_collections()? {
            let fields = self.list_fields(collection.id)?;
            if fields.is_empty() {
                continue;
            }
            let entries = self.collection_entries(collection.id)?;
            let csv = collection_csv(&fields, &entries, &titles);
            let stem = format!("Collection - {}", safe_file_name(&collection.name));
            let mut name = format!("{stem}.csv");
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{stem} {n}.csv");
                n += 1;
            }
            std::fs::create_dir_all(root)?;
            std::fs::write(root.join(name), csv)?;
            written += 1;
        }
        Ok(written)
    }
}

fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem: String = cleaned
        .trim_matches(|ch: char| ch == '.' || ch == ' ')
        .chars()
        .take(80)
        .collect();
    if stem.is_empty() {
        "Untitled".to_owned()
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collections::schema::FieldOptions;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn field(id: Uuid, name: &str, field_type: FieldType) -> CollectionField {
        CollectionField {
            id,
            collection_id: Uuid::now_v7(),
            name: name.into(),
            field_type,
            position: 0,
            options: FieldOptions::default(),
            link_collection_id: None,
        }
    }

    #[test]
    fn quotes_commas_and_newlines_inside_cells_survive() {
        let parsed = parse_csv(
            "Title,Notes\nDune,\"He said, \"\"hello\"\"\"\nEmma,\"line one\nline two\"\n",
        );
        assert_eq!(parsed.headers, ["Title", "Notes"]);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.rows[0][1], "He said, \"hello\"");
        assert_eq!(parsed.rows[1][1], "line one\nline two");
    }

    #[test]
    fn a_byte_order_mark_crlf_and_empty_rows_are_handled() {
        let parsed = parse_csv("\u{feff}Title,Author\r\nDune,Frank\r\n\r\n,,\r\nEmma,Jane\r\n");
        assert_eq!(parsed.headers, ["Title", "Author"]);
        assert_eq!(parsed.rows.len(), 2, "the empty row is dropped");
        assert_eq!(parsed.rows[0], ["Dune", "Frank"]);
    }

    #[test]
    fn delimiters_and_headers_are_detected() {
        let semi = parse_csv("Title;Amount\nBook;12\n");
        assert_eq!(semi.delimiter, ';');
        assert!(semi.has_header);
        let tab = parse_csv("Title\tAmount\nBook\t12\n");
        assert_eq!(tab.delimiter, '\t');
        // Two data rows of the same shape are not a header.
        let data = parse_csv("Dune,Frank,5\nEmma,Jane,4\n");
        assert!(!data.has_header);
        assert_eq!(data.headers, ["Column 1", "Column 2", "Column 3"]);
        assert_eq!(data.rows.len(), 2);
    }

    #[test]
    fn a_broken_row_is_reported_and_the_rest_is_read() {
        let parsed = parse_csv("Title,Notes\nDune,ok\nEmma,too,many\n");
        assert_eq!(parsed.rows.len(), 2);
        assert!(
            parsed
                .errors
                .iter()
                .any(|error| error.contains("extra cells")),
            "{:?}",
            parsed.errors
        );
        let unclosed = parse_csv("Title,Notes\n\"never closed");
        assert!(
            unclosed.errors[0].contains("never closed"),
            "{:?}",
            unclosed.errors
        );
    }

    #[test]
    fn field_types_are_guessed_from_the_column() {
        assert_eq!(
            guess_field_type(&["1".into(), "2.5".into()]),
            FieldType::Number
        );
        assert_eq!(
            guess_field_type(&["true".into(), "no".into()]),
            FieldType::Checkbox
        );
        assert_eq!(
            guess_field_type(&["2026-01-02".into(), "2025-12-31".into()]),
            FieldType::Date
        );
        assert_eq!(guess_field_type(&["https://a.b".into()]), FieldType::Url);
        assert_eq!(
            guess_field_type(&["Dune".into(), "Emma".into()]),
            FieldType::Text
        );
        assert_eq!(guess_field_type(&["".into(), "".into()]), FieldType::Text);
    }

    #[test]
    fn import_creates_a_collection_fields_and_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let parsed = parse_csv(
            "Title,Author,Rating,Status\nDune,Frank Herbert,5,To read\nEmma,Jane Austen,4,Finished\n",
        );
        let name_mapping: Vec<ImportMapping> = parsed
            .headers
            .iter()
            .enumerate()
            .map(|(column, header)| ImportMapping {
                column,
                target: match header.as_str() {
                    "Title" => ImportTarget::Title,
                    "Status" => ImportTarget::New {
                        name: Some("Status".into()),
                        field_type: Some("select".into()),
                    },
                    _ => ImportTarget::New {
                        name: None,
                        field_type: None,
                    },
                },
            })
            .collect();
        let summary = import_csv(&mut ws, &parsed, None, "Books", &name_mapping).unwrap();
        assert_eq!(summary.entries_created, 2);
        assert_eq!(summary.fields_created, 3);
        // The new select gets one choice per distinct status word.
        assert_eq!(summary.skipped_cells, 0);
        let entries = ws.list_entries(summary.collection_id, None, &[]).unwrap();
        assert_eq!(entries.len(), 2);
        let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["Dune", "Emma"]);
        let status = ws
            .list_fields(summary.collection_id)
            .unwrap()
            .into_iter()
            .find(|field| field.name == "Status")
            .unwrap();
        assert_eq!(status.options.choices.len(), 2);
        let dune = entries.iter().find(|entry| entry.title == "Dune").unwrap();
        assert_eq!(dune.values[&status.id], "to-read");
    }

    #[test]
    fn csv_round_trips_through_parse() {
        let collection = Uuid::now_v7();
        let title = Uuid::now_v7();
        let notes = Uuid::now_v7();
        let fields = vec![
            field(title, "Title?", FieldType::Text),
            field(notes, "Notes", FieldType::Text),
        ];
        let mut values = std::collections::BTreeMap::new();
        values.insert(
            notes,
            Value::String("comma, quote \" here\nand a newline".into()),
        );
        let entry = CollectionEntry {
            id: Uuid::now_v7(),
            collection_id: collection,
            title: "A, B".into(),
            created_at: 0,
            updated_at: 0,
            values,
        };
        let csv = collection_csv(&fields, &[entry], &HashMap::new());
        let parsed = parse_csv(&csv);
        assert_eq!(parsed.rows[0][0], "A, B");
        assert_eq!(parsed.rows[0][2], "comma, quote \" here\nand a newline");
        assert_eq!(parsed.rows[0][1], "", "an empty value stays empty");
    }
}
