//! Documents through the door: names, metadata and extracted text. Never the
//! original bytes and never the file store's path.
//!
//! Every result passes through [`super::visibility`], so a Private document or
//! one outside the app's folder allow-list is `not_found`, and a name this app
//! may not know is redacted from a snippet the same way a page title is.

use serde_json::{json, Value};
use uuid::Uuid;

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::life::redact_titles;
use super::registry::{string_argument, HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::DOCUMENTS_READ;
use crate::domain::{DocumentSummary, MAX_DOOR_TEXT_CHARS};

fn document_json(document: &DocumentSummary) -> Value {
    json!({
        "id": document.id.to_string(),
        "name": document.name,
        "kind": document.kind,
        "mime": document.mime,
        "size": document.size,
        "current_version": document.current_version,
        "folder_id": document.folder_id.map(|id| id.to_string()),
        "updated_at": document.updated_at,
        "tags": document.tags,
        "preview": document.preview,
    })
}

fn list_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "folder": {
                "type": ["string", "null"],
                "description": "Only documents in this folder, by id or name. Leave out for every folder."
            }
        },
        "additionalProperties": false
    })
}

/// Document metadata only: no bytes, no path, no extracted text.
fn list_documents(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let folder = match input.get("folder") {
        None | Some(Value::Null) => None,
        Some(_) => Some(string_argument(&input, "folder")?.trim().to_owned()),
    };
    let documents = {
        let ws = ctx.workspace();
        ws.all_documents().map_err(DoorError::from)?
    };
    let folders = if folder.is_some() {
        let ws = ctx.workspace();
        ws.document_folders().map_err(DoorError::from)?
    } else {
        Vec::new()
    };
    let wanted: Vec<Uuid> = match &folder {
        None => Vec::new(),
        Some(folder) => folders
            .iter()
            .filter(|candidate| {
                candidate.id.to_string() == *folder
                    || candidate.name.to_lowercase() == folder.to_lowercase()
            })
            .map(|candidate| candidate.id)
            .collect(),
    };
    let visible: Vec<&DocumentSummary> = documents
        .iter()
        .filter(|document| ctx.can_read_document(document.id))
        .filter(|document| {
            folder.is_none() || document.folder_id.is_some_and(|id| wanted.contains(&id))
        })
        .collect();
    Ok(ToolOutput::new(Value::Array(
        visible
            .iter()
            .map(|document| document_json(document))
            .collect(),
    )))
}

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Words to look for in document names and extracted text. Every word must appear."
            }
        },
        "required": ["query"],
        "additionalProperties": false
    })
}

/// Documents whose name or extracted text matches, with a short snippet.
fn search_documents(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let query = string_argument(&input, "query")?;
    let (hits, hidden) = {
        let mut ws = ctx.workspace();
        let hits = ws.search_documents(query).map_err(DoorError::from)?;
        // A document's own text could name another document. Redact every name
        // this app may not read, exactly as the Life search does.
        let hidden: Vec<String> = ws
            .all_documents()
            .map_err(DoorError::from)?
            .into_iter()
            .filter(|document| !ctx.can_read_document(document.id))
            .map(|document| document.name.trim().to_owned())
            .filter(|name| name.chars().count() >= 3)
            .collect();
        (hits, hidden)
    };
    let visible: Vec<Value> = hits
        .into_iter()
        .filter(|hit| ctx.can_read_document(hit.document.id))
        .map(|hit| {
            json!({
                "id": hit.document.id.to_string(),
                "name": hit.document.name,
                "kind": hit.document.kind,
                "updated_at": hit.document.updated_at,
                "snippet": redact_titles(&snippet_text(&hit.snippet), &hidden),
            })
        })
        .collect();
    Ok(ToolOutput::new(Value::Array(visible)))
}

fn text_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "description": "The document's id, as list_documents returns it."
            }
        },
        "required": ["id"],
        "additionalProperties": false
    })
}

/// One document's extracted text, capped. Never the original bytes.
fn get_document_text(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let raw = string_argument(&input, "id")?;
    let id =
        Uuid::parse_str(raw).map_err(|_| DoorError::invalid_input("`id` is not a document id"))?;
    ctx.require_document(id)?;
    let (document, text) = {
        let mut ws = ctx.workspace();
        let document = ws.document(id).map_err(DoorError::from)?;
        let text = ws.document_text_now(id).map_err(DoorError::from)?;
        (document, text)
    };
    let total = text.text.chars().count();
    let capped: String = text.text.chars().take(MAX_DOOR_TEXT_CHARS).collect();
    let truncated = text.truncated || total > MAX_DOOR_TEXT_CHARS;
    Ok(ToolOutput::counted(
        json!({
            "id": document.id.to_string(),
            "name": document.name,
            "kind": document.kind,
            "text": capped,
            "chars": total,
            "truncated": truncated,
        }),
        1,
    ))
}

/// The Documents tools, registered beside the Life ones.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_documents",
            description: "List the owner's documents: name, kind, size, version and folder. Metadata only; never the file's bytes.",
            input_schema: list_schema,
            scope: DOCUMENTS_READ,
            section: Section::Documents,
            writes: false,
            handler: super::registry::Handler::Vault(list_documents),
        },
        Tool {
            name: "search_documents",
            description: "Search document names and extracted text. Returns matching documents with a short snippet.",
            input_schema: search_schema,
            scope: DOCUMENTS_READ,
            section: Section::Documents,
            writes: false,
            handler: super::registry::Handler::Vault(search_documents),
        },
        Tool {
            name: "get_document_text",
            description: "The extracted text of one document, capped. Not the original file.",
            input_schema: text_schema,
            scope: DOCUMENTS_READ,
            section: Section::Documents,
            writes: false,
            handler: super::registry::Handler::Vault(get_document_text),
        },
    ]
}

pub fn routes() -> Vec<HttpRoute> {
    vec![
        HttpRoute {
            method: HttpMethod::Get,
            path: "/documents",
            tool: "list_documents",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/documents/search",
            tool: "search_documents",
            query_aliases: &[("q", "query")],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/documents/{id}/text",
            tool: "get_document_text",
            query_aliases: &[],
        },
    ]
}

/// The same snippet rule as the Life search: the UI markers are dropped and
/// the words stay.
fn snippet_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\u{2}' | '\u{3}'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::{AppScopes, DoorErrorCode};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::io::Cursor;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn app_with(scopes: AppScopes) -> App {
        App {
            id: Uuid::now_v7(),
            name: "Claude".into(),
            token_hint: "horus_x".into(),
            scopes,
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn documents_app() -> App {
        app_with(AppScopes {
            sections: BTreeSet::from([DOCUMENTS_READ.to_owned()]),
            ..Default::default()
        })
    }

    fn call(ws: &mut Workspace, app: &App, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let visibility = Visibility::load(ws.store().conn(), app.scopes.clone()).unwrap();
        let ctx = crate::door::DoorContext::new(app, ws, visibility);
        let tool = tools()
            .into_iter()
            .find(|candidate| candidate.name == tool)
            .unwrap();
        match tool.handler {
            crate::door::registry::Handler::Vault(handler) => handler(&ctx, input),
            crate::door::registry::Handler::Projects(_) => unreachable!(),
        }
    }

    /// A DOCX whose one paragraph holds `text`, so extraction has words.
    fn docx(text: &str) -> Vec<u8> {
        use std::io::Write;
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            writer
                .start_file(
                    "word/document.xml",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            write!(
                writer,
                r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
            )
            .unwrap();
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn import(ws: &mut Workspace, name: &str, text: &str) -> crate::domain::DocumentSummary {
        ws.import_document(&mut Cursor::new(docx(text)), name, None)
            .unwrap()
    }

    #[test]
    fn metadata_and_text_are_served_but_private_and_scoped_ones_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let shared = import(
            &mut ws,
            "shared.docx",
            "the colorimeter measured absorbance",
        );
        let private = import(&mut ws, "diary.docx", "a private diary");
        ws.set_document_private(private.id, true).unwrap();
        let app = documents_app();

        let listed = call(&mut ws, &app, "list_documents", json!({})).unwrap();
        let names: Vec<&str> = listed
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["shared.docx"]);
        assert!(listed.value[0].get("text").is_none(), "no text in metadata");
        assert!(listed.value[0].get("path").is_none(), "no path at all");

        let hit = call(
            &mut ws,
            &app,
            "search_documents",
            json!({"query": "colorimeter"}),
        )
        .unwrap();
        assert_eq!(hit.value.as_array().unwrap().len(), 1);
        assert!(hit.value[0]["snippet"]
            .as_str()
            .unwrap()
            .contains("colorimeter"));

        let text = call(&mut ws, &app, "get_document_text", json!({"id": shared.id})).unwrap();
        assert!(text.value["text"].as_str().unwrap().contains("colorimeter"));
        assert_eq!(text.item_count, 1);

        // Private is not_found, and never searchable.
        let error = call(
            &mut ws,
            &app,
            "get_document_text",
            json!({"id": private.id}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::NotFound);
        let hit = call(&mut ws, &app, "search_documents", json!({"query": "diary"})).unwrap();
        assert!(hit.value.as_array().unwrap().is_empty());
    }

    #[test]
    fn a_life_only_app_gets_no_document_route() {
        // The scope gate runs before any handler, so a Life app cannot even
        // reach the tool.
        let tool = crate::door::registry::find("list_documents").unwrap();
        assert!(!crate::door::registry::scope_allows(
            &tool,
            &AppScopes::life_read()
        ));
        assert!(crate::door::registry::scope_allows(
            &tool,
            &documents_app().scopes
        ));
    }

    #[test]
    fn a_folder_allow_list_hides_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_document_folder("School", None).unwrap();
        let inside = ws
            .import_document(
                &mut Cursor::new(b"inside".to_vec()),
                "ia.pdf",
                Some(school.id),
            )
            .unwrap();
        let outside = ws
            .import_document(&mut Cursor::new(b"outside".to_vec()), "other.pdf", None)
            .unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([DOCUMENTS_READ.to_owned()]),
            document_folders: BTreeSet::from(["school".to_owned()]),
            ..Default::default()
        });
        let listed = call(&mut ws, &app, "list_documents", json!({})).unwrap();
        let ids: Vec<&str> = listed
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, [inside.id.to_string().as_str()]);
        let error = call(
            &mut ws,
            &app,
            "get_document_text",
            json!({"id": outside.id}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::NotFound);
    }

    #[test]
    fn a_private_document_name_is_redacted_from_a_search_snippet() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = import(&mut ws, "Secret diary.docx", "hidden words");
        ws.set_document_private(secret.id, true).unwrap();
        let public = import(
            &mut ws,
            "Reading list.docx",
            "see Secret diary.docx for the source",
        );
        let app = documents_app();
        // The public document's own text names the private one; the snippet
        // must not pass that name on.
        let hit = call(
            &mut ws,
            &app,
            "search_documents",
            json!({"query": "Secret"}),
        )
        .unwrap();
        for item in hit.value.as_array().unwrap() {
            assert_eq!(item["id"], public.id.to_string());
            let snippet = item["snippet"].as_str().unwrap();
            assert!(!snippet.contains("Secret diary"), "{snippet}");
        }
    }

    #[test]
    fn every_document_tool_names_the_documents_scope() {
        let all = tools();
        assert_eq!(all.len(), 3);
        for tool in all {
            assert_eq!(tool.scope, DOCUMENTS_READ);
            assert_eq!(tool.section, Section::Documents);
            assert!(!tool.writes);
        }
        let app = documents_app();
        assert!(app.scopes.allows(DOCUMENTS_READ));
    }
}
