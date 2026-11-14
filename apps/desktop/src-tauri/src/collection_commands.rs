//! The collection commands: lists, fields, entries, saved views and CSV.
//!
//! Every command here is the owner's own screen, so it sees everything. The
//! door's checks (Private, scopes) live in `horus-core::door` and are not
//! repeated here. A CSV file is chosen by a dialog in Rust, parsed in Rust and
//! kept in memory under a one-time token; the webview never sends a path and
//! never holds the file's bytes.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use horus_core::domain::{
    self, Collection, CollectionEntry, CollectionField, Filter, ParsedCsv, SortKey, ViewOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::commands::AppState;
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

/// How many parsed files wait for an import at once. A preview that is never
/// imported is forgotten when the next few arrive.
const MAX_PENDING_CSV: usize = 4;
/// Rows the preview screen shows before "…and N more".
const PREVIEW_ROWS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FieldOptionsDto {
    #[serde(default)]
    pub choices: Vec<ChoiceDtoInput>,
    #[serde(default)]
    pub include_time: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ChoiceDtoInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Serialize, Type)]
pub struct FieldDto {
    pub id: String,
    pub collection_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    pub position: f64,
    pub options: FieldOptionsDto,
    pub link_collection_id: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct CollectionDto {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub built_in: Option<String>,
    pub private: bool,
    pub created_at: f64,
    pub updated_at: f64,
    pub field_count: f64,
    pub entry_count: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct RelationDto {
    pub field_id: String,
    pub field_name: String,
    pub collection_id: String,
    pub entry_id: String,
    pub title: String,
}

#[derive(Debug, Serialize, Type)]
pub struct EntryDto {
    pub id: String,
    pub collection_id: String,
    pub title: String,
    pub created_at: f64,
    pub updated_at: f64,
    /// A JSON object keyed by field id, holding each typed value.
    pub values_json: String,
    pub linked_from: Vec<RelationDto>,
}

#[derive(Debug, Serialize, Type)]
pub struct CollectionViewDto {
    pub id: String,
    pub collection_id: String,
    pub name: String,
    pub position: f64,
    /// A JSON object: `{"filter":…,"sort":…,"kind":"table"|"board","group_field_id":…}`.
    pub options_json: String,
}

#[derive(Debug, Serialize, Type)]
pub struct CsvPreviewDto {
    /// The handle `collection_csv_import` takes. One use only.
    pub token: String,
    pub file_name: String,
    /// The delimiter the parser found, as a character.
    pub delimiter: String,
    pub has_header: bool,
    pub headers: Vec<String>,
    /// The first rows, already split into cells.
    pub rows: Vec<Vec<String>>,
    pub total_rows: f64,
    pub errors: Vec<String>,
    /// A collection name guessed from the file name.
    pub suggested_name: String,
}

#[derive(Debug, Serialize, Type)]
pub struct CsvImportSummaryDto {
    pub collection_id: String,
    pub collection_name: String,
    pub entries_created: f64,
    pub fields_created: f64,
    pub skipped_cells: f64,
}

impl From<Collection> for CollectionDto {
    fn from(collection: Collection) -> Self {
        Self {
            id: collection.id.to_string(),
            name: collection.name,
            icon: collection.icon,
            description: collection.description,
            built_in: collection.built_in,
            private: collection.private,
            created_at: collection.created_at as f64,
            updated_at: collection.updated_at as f64,
            field_count: 0.0,
            entry_count: 0.0,
        }
    }
}

impl From<CollectionField> for FieldDto {
    fn from(field: CollectionField) -> Self {
        Self {
            id: field.id.to_string(),
            collection_id: field.collection_id.to_string(),
            name: field.name,
            field_type: field.field_type.as_str().to_owned(),
            position: field.position as f64,
            options: FieldOptionsDto {
                choices: field
                    .options
                    .choices
                    .into_iter()
                    .map(|choice| ChoiceDtoInput {
                        id: choice.id,
                        name: choice.name,
                        color: choice.color,
                    })
                    .collect(),
                include_time: field.options.include_time,
            },
            link_collection_id: field.link_collection_id.map(|id| id.to_string()),
        }
    }
}

fn to_field_options(options: FieldOptionsDto) -> domain::FieldOptions {
    domain::FieldOptions {
        choices: options
            .choices
            .into_iter()
            .map(|choice| domain::Choice {
                id: choice.id,
                name: choice.name,
                color: if choice.color.trim().is_empty() {
                    "stone".to_owned()
                } else {
                    choice.color
                },
            })
            .collect(),
        include_time: options.include_time,
    }
}

fn values_json(entry: &CollectionEntry) -> String {
    let mut map = serde_json::Map::new();
    for (field_id, value) in &entry.values {
        map.insert(field_id.to_string(), value.clone());
    }
    serde_json::to_string(&Value::Object(map)).unwrap_or_else(|_| "{}".to_owned())
}

fn relations_of(ws: &domain::Workspace, entry_id: Uuid) -> horus_core::Result<Vec<RelationDto>> {
    Ok(ws
        .collection_relations(entry_id)?
        .into_iter()
        .map(|relation| RelationDto {
            field_id: relation.field_id.to_string(),
            field_name: relation.field_name,
            collection_id: relation.collection_id.to_string(),
            entry_id: relation.entry_id.to_string(),
            title: relation.title,
        })
        .collect())
}

fn entry_dto(ws: &domain::Workspace, entry: CollectionEntry) -> horus_core::Result<EntryDto> {
    let linked_from = relations_of(ws, entry.id)?;
    let values = values_json(&entry);
    Ok(EntryDto {
        id: entry.id.to_string(),
        collection_id: entry.collection_id.to_string(),
        title: entry.title,
        created_at: entry.created_at as f64,
        updated_at: entry.updated_at as f64,
        values_json: values,
        linked_from,
    })
}

fn parse_id(text: &str, what: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(text)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, format!("invalid {what} id")))
}

fn parse_json<T: serde::de::DeserializeOwned>(text: &str, what: &str) -> IpcResult<T> {
    serde_json::from_str(text)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, format!("{what} is not valid JSON")))
}

/// Parsed files waiting for an import, keyed by a one-time token.
fn pending_csv() -> &'static Mutex<HashMap<String, (ParsedCsv, String)>> {
    static PENDING: OnceLock<Mutex<HashMap<String, (ParsedCsv, String)>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_pending() -> std::sync::MutexGuard<'static, HashMap<String, (ParsedCsv, String)>> {
    pending_csv()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Forget every parsed file. Called on lock, so nothing read from disk stays in
/// memory while the vault is closed.
pub(crate) fn clear_csv_cache() {
    lock_pending().clear();
}

#[tauri::command]
#[specta::specta]
pub async fn collection_list(state: tauri::State<'_, AppState>) -> IpcResult<Vec<CollectionDto>> {
    state.with_workspace(|ws| {
        let mut out = Vec::new();
        for collection in ws.list_collections()? {
            let fields = ws.list_fields(collection.id)?;
            let entries = ws.collection_entries(collection.id)?;
            let mut dto = CollectionDto::from(collection);
            dto.field_count = fields.len() as f64;
            dto.entry_count = entries.len() as f64;
            out.push(dto);
        }
        Ok(out)
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_create(
    state: tauri::State<'_, AppState>,
    name: String,
    icon: Option<String>,
    description: Option<String>,
    is_private: bool,
) -> IpcResult<CollectionDto> {
    state.with_workspace(|ws| {
        Ok(CollectionDto::from(ws.create_collection(
            &name,
            icon,
            description,
            is_private,
        )?))
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_update(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    name: String,
    icon: Option<String>,
    description: Option<String>,
    is_private: bool,
) -> IpcResult<CollectionDto> {
    let id = parse_id(&collection_id, "collection")?;
    state.with_workspace(|ws| {
        Ok(CollectionDto::from(ws.update_collection(
            id,
            &name,
            icon,
            description,
            is_private,
        )?))
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_delete(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    confirmed: bool,
) -> IpcResult<()> {
    let id = parse_id(&collection_id, "collection")?;
    state.with_workspace(|ws| ws.delete_collection(id, confirmed))
}

#[tauri::command]
#[specta::specta]
pub async fn collection_field_list(
    state: tauri::State<'_, AppState>,
    collection_id: String,
) -> IpcResult<Vec<FieldDto>> {
    let id = parse_id(&collection_id, "collection")?;
    state.with_workspace(|ws| {
        Ok(ws
            .list_fields(id)?
            .into_iter()
            .map(FieldDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_field_create(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    name: String,
    field_type: String,
    options: FieldOptionsDto,
    link_collection_id: Option<String>,
) -> IpcResult<FieldDto> {
    let collection = parse_id(&collection_id, "collection")?;
    let field_type = domain::parse_field_type(&field_type)?;
    let link = link_collection_id
        .as_deref()
        .map(|id| parse_id(id, "collection"))
        .transpose()?;
    state.with_workspace(|ws| {
        Ok(FieldDto::from(ws.create_field(
            collection,
            &name,
            field_type,
            to_field_options(options),
            link,
        )?))
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_field_update(
    state: tauri::State<'_, AppState>,
    field_id: String,
    name: String,
    options: FieldOptionsDto,
    link_collection_id: Option<String>,
) -> IpcResult<FieldDto> {
    let id = parse_id(&field_id, "field")?;
    let link = link_collection_id
        .as_deref()
        .map(|id| parse_id(id, "collection"))
        .transpose()?;
    state.with_workspace(|ws| {
        Ok(FieldDto::from(ws.update_field(
            id,
            &name,
            to_field_options(options),
            link,
        )?))
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_field_reorder(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    field_ids: Vec<String>,
) -> IpcResult<()> {
    let collection = parse_id(&collection_id, "collection")?;
    let ids = field_ids
        .iter()
        .map(|id| parse_id(id, "field"))
        .collect::<IpcResult<Vec<_>>>()?;
    state.with_workspace(|ws| ws.reorder_fields(collection, &ids))
}

#[tauri::command]
#[specta::specta]
pub async fn collection_field_delete(
    state: tauri::State<'_, AppState>,
    field_id: String,
) -> IpcResult<()> {
    let id = parse_id(&field_id, "field")?;
    state.with_workspace(|ws| ws.delete_field(id))
}

#[tauri::command]
#[specta::specta]
pub async fn collection_entry_create(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    title: String,
) -> IpcResult<EntryDto> {
    let collection = parse_id(&collection_id, "collection")?;
    state.with_workspace(|ws| {
        let entry = ws.create_entry(collection, &title)?;
        entry_dto(ws, entry)
    })
}

/// Entries after a saved view, or after the filter and sort JSON the screen is
/// showing. Both are optional; with neither, all entries are returned.
#[tauri::command]
#[specta::specta]
pub async fn collection_entry_list(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    view_id: Option<String>,
    filter_json: Option<String>,
    sort_json: Option<String>,
) -> IpcResult<Vec<EntryDto>> {
    let collection = parse_id(&collection_id, "collection")?;
    let view = view_id
        .as_deref()
        .map(|id| parse_id(id, "view"))
        .transpose()?;
    // The screen sends the same filter and sort JSON the door accepts.
    let supplied_filter = filter_json
        .as_deref()
        .map(|text| parse_json::<Filter>(text, "the filter"))
        .transpose()?;
    let supplied_sort = sort_json
        .as_deref()
        .map(|text| parse_json::<Vec<SortKey>>(text, "the sort"))
        .transpose()?
        .unwrap_or_default();
    state.with_workspace(move |ws| {
        let (filter, sort) = match view {
            Some(view) => {
                let view = ws.get_view(view)?;
                if view.collection_id != collection {
                    return Err(horus_core::Error::InvalidInput(
                        "that view belongs to another collection".into(),
                    ));
                }
                (view.options.filter, view.options.sort)
            }
            None => (supplied_filter, supplied_sort),
        };
        let entries = ws.list_entries(collection, filter.as_ref(), &sort)?;
        entries
            .into_iter()
            .map(|entry| entry_dto(ws, entry))
            .collect::<horus_core::Result<Vec<_>>>()
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_entry_get(
    state: tauri::State<'_, AppState>,
    entry_id: String,
) -> IpcResult<EntryDto> {
    let id = parse_id(&entry_id, "entry")?;
    state.with_workspace(|ws| {
        let entry = ws.get_entry(id)?;
        entry_dto(ws, entry)
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_entry_set_value(
    state: tauri::State<'_, AppState>,
    entry_id: String,
    field_id: String,
    value_json: String,
) -> IpcResult<()> {
    let entry = parse_id(&entry_id, "entry")?;
    let field = parse_id(&field_id, "field")?;
    let value: Value = parse_json(&value_json, "the value")?;
    state.with_workspace(|ws| {
        ws.set_entry_value(entry, field, value)?;
        Ok(())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_entry_set_values(
    state: tauri::State<'_, AppState>,
    entry_id: String,
    values_json: String,
) -> IpcResult<()> {
    let entry = parse_id(&entry_id, "entry")?;
    let values: BTreeMap<Uuid, Value> = parse_json(&values_json, "the values")?;
    state.with_workspace(|ws| {
        ws.set_entry_values(entry, &values)?;
        Ok(())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_entry_delete(
    state: tauri::State<'_, AppState>,
    entry_id: String,
) -> IpcResult<()> {
    let id = parse_id(&entry_id, "entry")?;
    state.with_workspace(|ws| ws.delete_entry(id))
}

#[tauri::command]
#[specta::specta]
pub async fn collection_relations(
    state: tauri::State<'_, AppState>,
    entry_id: String,
) -> IpcResult<Vec<RelationDto>> {
    let id = parse_id(&entry_id, "entry")?;
    state.with_workspace(|ws| relations_of(ws, id))
}

#[tauri::command]
#[specta::specta]
pub async fn collection_view_list(
    state: tauri::State<'_, AppState>,
    collection_id: String,
) -> IpcResult<Vec<CollectionViewDto>> {
    let id = parse_id(&collection_id, "collection")?;
    state.with_workspace(|ws| {
        Ok(ws
            .list_views(id)?
            .into_iter()
            .map(|view| CollectionViewDto {
                id: view.id.to_string(),
                collection_id: view.collection_id.to_string(),
                name: view.name,
                position: view.position as f64,
                options_json: serde_json::to_string(&view.options)
                    .unwrap_or_else(|_| "{}".to_owned()),
            })
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_view_create(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    name: String,
    options_json: String,
) -> IpcResult<CollectionViewDto> {
    let collection = parse_id(&collection_id, "collection")?;
    let options: ViewOptions = parse_json(&options_json, "the view")?;
    state.with_workspace(|ws| {
        let view = ws.create_view(collection, &name, options)?;
        Ok(CollectionViewDto {
            id: view.id.to_string(),
            collection_id: view.collection_id.to_string(),
            name: view.name,
            position: view.position as f64,
            options_json: serde_json::to_string(&view.options).unwrap_or_else(|_| "{}".to_owned()),
        })
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_view_update(
    state: tauri::State<'_, AppState>,
    view_id: String,
    name: String,
    options_json: String,
) -> IpcResult<CollectionViewDto> {
    let id = parse_id(&view_id, "view")?;
    let options: ViewOptions = parse_json(&options_json, "the view")?;
    state.with_workspace(|ws| {
        let view = ws.update_view(id, &name, options)?;
        Ok(CollectionViewDto {
            id: view.id.to_string(),
            collection_id: view.collection_id.to_string(),
            name: view.name,
            position: view.position as f64,
            options_json: serde_json::to_string(&view.options).unwrap_or_else(|_| "{}".to_owned()),
        })
    })
}

#[tauri::command]
#[specta::specta]
pub async fn collection_view_delete(
    state: tauri::State<'_, AppState>,
    view_id: String,
) -> IpcResult<()> {
    let id = parse_id(&view_id, "view")?;
    state.with_workspace(|ws| ws.delete_view(id))
}

/// Read a chosen CSV file, refusing an oversized one from its metadata first so
/// a huge file is never loaded just to discover that it is too large.
fn read_csv_file(path: &std::path::Path) -> IpcResult<String> {
    let size = std::fs::metadata(path)
        .map_err(|_| IpcError::new(ErrorCode::Unavailable, "that file could not be read"))?
        .len();
    if size > domain::MAX_CSV_BYTES as u64 {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "that file is larger than 20 MB",
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|_| IpcError::new(ErrorCode::Unavailable, "that file could not be read"))?;
    // The file may have grown between the check and the read.
    if bytes.len() > domain::MAX_CSV_BYTES {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "that file is larger than 20 MB",
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Choose a CSV file with the system dialog and parse it for a preview. The
/// parsed file waits in memory under `token` until the import or the next pick.
#[tauri::command]
#[specta::specta]
pub async fn collection_csv_pick(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> IpcResult<Option<CsvPreviewDto>> {
    state.with_workspace(|_| Ok(()))?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(debug_assertions)]
        if let Some(path) = std::env::var_os("HORUS_PICK_CSV") {
            return Some(std::path::PathBuf::from(path));
        }
        app.dialog()
            .file()
            .set_title("Choose a CSV file")
            .add_filter("CSV", &["csv", "txt"])
            .blocking_pick_file()
            .and_then(|file| file.into_path().ok())
    })
    .await
    .map_err(|_| IpcError::internal())?;
    let Some(path) = picked else { return Ok(None) };
    let text = read_csv_file(&path)?;
    let parsed = domain::parse_csv(&text);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "import.csv".to_owned());
    let suggested_name = path
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Imported list".to_owned());
    let token = Uuid::now_v7().to_string();
    {
        let mut pending = lock_pending();
        while pending.len() >= MAX_PENDING_CSV {
            let Some(oldest) = pending.keys().next().cloned() else {
                break;
            };
            pending.remove(&oldest);
        }
        pending.insert(token.clone(), (parsed.clone(), suggested_name.clone()));
    }
    Ok(Some(CsvPreviewDto {
        token,
        file_name,
        delimiter: parsed.delimiter.to_string(),
        has_header: parsed.has_header,
        headers: parsed.headers.clone(),
        rows: parsed.rows.iter().take(PREVIEW_ROWS).cloned().collect(),
        total_rows: parsed.total_rows() as f64,
        errors: parsed.errors.clone(),
        suggested_name,
    }))
}

/// Import the previewed file into a collection, or into a new one when
/// `collection_id` is null. `mapping_json` is an array of
/// `{column, target:"skip"|"title"|"existing"|"new", field_id?, name?, field_type?}`.
#[tauri::command]
#[specta::specta]
pub async fn collection_csv_import(
    state: tauri::State<'_, AppState>,
    token: String,
    collection_id: Option<String>,
    mapping_json: String,
) -> IpcResult<CsvImportSummaryDto> {
    let (parsed, suggested_name) = lock_pending().remove(&token).ok_or_else(|| {
        IpcError::new(
            ErrorCode::InvalidInput,
            "that preview has expired; choose the file again",
        )
    })?;
    let mapping: Vec<domain::ImportMapping> = parse_json(&mapping_json, "the column mapping")?;
    let collection = collection_id
        .as_deref()
        .map(|id| parse_id(id, "collection"))
        .transpose()?;
    state.with_workspace(|ws| {
        let summary = domain::import_csv(ws, &parsed, collection, &suggested_name, &mapping)?;
        Ok(CsvImportSummaryDto {
            collection_id: summary.collection_id.to_string(),
            collection_name: summary.collection_name,
            entries_created: summary.entries_created as f64,
            fields_created: summary.fields_created as f64,
            skipped_cells: summary.skipped_cells as f64,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use horus_core::domain::FieldType;
    use horus_core::vault::KdfParams;
    use secrecy::SecretString;

    #[test]
    fn field_options_round_trip_through_the_dto() {
        let dto = FieldOptionsDto {
            choices: vec![ChoiceDtoInput {
                id: "to-read".into(),
                name: "To read".into(),
                color: String::new(),
            }],
            include_time: true,
        };
        let options = to_field_options(dto);
        assert_eq!(options.choices[0].id, "to-read");
        assert_eq!(
            options.choices[0].color, "stone",
            "a blank colour is replaced"
        );
        assert!(options.include_time);
    }

    #[test]
    fn values_are_exported_as_a_json_object_keyed_by_field_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = domain::Workspace::create_with_params(
            dir.path(),
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        let collection = ws.create_collection("Books", None, None, false).unwrap();
        let rating = ws
            .create_field(
                collection.id,
                "Rating",
                FieldType::Number,
                domain::FieldOptions::default(),
                None,
            )
            .unwrap();
        let entry = ws.create_entry(collection.id, "Dune").unwrap();
        ws.set_entry_value(entry.id, rating.id, 5.into()).unwrap();
        let loaded = ws.get_entry(entry.id).unwrap();
        let json: Value = serde_json::from_str(&values_json(&loaded)).unwrap();
        assert_eq!(json[rating.id.to_string()], 5);
    }

    #[test]
    fn an_oversized_csv_is_refused_from_its_size_before_being_read() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.csv");
        // A sparse file is larger than the cap without writing 20 MB to disk.
        std::fs::File::create(&big)
            .unwrap()
            .set_len(domain::MAX_CSV_BYTES as u64 + 1)
            .unwrap();
        let error = read_csv_file(&big).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(error.message.contains("20 MB"), "{}", error.message);

        let small = dir.path().join("small.csv");
        std::fs::write(&small, "Title,Author\nDune,Frank Herbert\n").unwrap();
        let text = read_csv_file(&small).unwrap();
        assert_eq!(domain::parse_csv(&text).rows.len(), 1);
    }

    #[test]
    fn clearing_the_cache_forgets_previews() {
        lock_pending().insert(
            "token".into(),
            (domain::parse_csv("Title\nA"), "Books".into()),
        );
        clear_csv_cache();
        assert!(lock_pending().is_empty());
    }
}
