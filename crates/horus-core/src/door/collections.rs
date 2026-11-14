//! The collection tools: the lists an app may read, and their entries.
//!
//! Two questions, one shape each. `list_collections` says which collections
//! exist; `list_entries` returns one collection's fields and entries with typed
//! values. Every read goes through [`DoorContext`], so a Private collection, an
//! entry of one, or a collection outside an app's allow-list never appears.
//! A link value that points at an entry the app may not see is null, not the
//! target's id, so a relation cannot disclose an entry either.

use serde_json::{json, Map, Value};
use uuid::Uuid;

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::registry::{HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::COLLECTIONS_READ;
use crate::domain::{
    Collection, CollectionEntry, CollectionField, FieldType, Filter, SortKey, ViewKind,
};

/// A collection argument: `collection` is the documented name, `id` is the
/// path capture the friendly HTTP route supplies.
fn collection_argument(input: &Value) -> DoorResult<String> {
    let raw = input
        .get("collection")
        .or_else(|| input.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| DoorError::invalid_input("`collection` is required"))?;
    Ok(raw.to_owned())
}

fn field_json(ctx: &DoorContext, field: &CollectionField) -> Value {
    // A link target the app cannot read is not named: the field says "any
    // entry" rather than disclosing a hidden collection's id.
    let link_collection_id = field
        .link_collection_id
        .filter(|id| ctx.can_read_collection(*id))
        .map(|id| id.to_string());
    json!({
        "id": field.id.to_string(),
        "name": field.name,
        "type": field.field_type.as_str(),
        "position": field.position,
        "options": {
            "choices": field.options.choices.iter().map(|choice| json!({
                "id": choice.id,
                "name": choice.name,
                "color": choice.color,
            })).collect::<Vec<_>>(),
            "include_time": field.options.include_time,
        },
        "link_collection_id": link_collection_id,
    })
}

/// A link cell becomes `{"id", "title"}` only when the target is an entry the
/// app may read. Otherwise it is null, never the id alone.
fn link_value(ctx: &DoorContext, entry_id: Uuid) -> Value {
    if !ctx.can_read_page(entry_id) {
        return Value::Null;
    }
    let title = {
        let ws = ctx.workspace();
        ws.entry_title(entry_id)
    };
    match title {
        Some(title) => json!({ "id": entry_id.to_string(), "title": title }),
        None => Value::Null,
    }
}

fn values_json(ctx: &DoorContext, entry: &CollectionEntry, fields: &[CollectionField]) -> Value {
    let mut out = Map::new();
    for field in fields {
        let Some(value) = entry.values.get(&field.id) else {
            continue;
        };
        let value = if field.field_type == FieldType::Link {
            value
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok())
                .map(|id| link_value(ctx, id))
                .unwrap_or(Value::Null)
        } else {
            value.clone()
        };
        if !value.is_null() {
            out.insert(field.id.to_string(), value);
        }
    }
    Value::Object(out)
}

fn linked_from_json(ctx: &DoorContext, entry_id: Uuid) -> DoorResult<Vec<Value>> {
    let relations = {
        let ws = ctx.workspace();
        ws.collection_relations(entry_id).map_err(DoorError::from)?
    };
    Ok(relations
        .into_iter()
        .filter(|relation| ctx.can_read_page(relation.entry_id))
        .filter(|relation| ctx.can_read_collection(relation.collection_id))
        .map(|relation| {
            json!({
                "field_id": relation.field_id.to_string(),
                "field_name": relation.field_name,
                "entry_id": relation.entry_id.to_string(),
                "title": relation.title,
            })
        })
        .collect())
}

fn entry_json(
    ctx: &DoorContext,
    entry: &CollectionEntry,
    fields: &[CollectionField],
) -> DoorResult<Value> {
    Ok(json!({
        "id": entry.id.to_string(),
        "title": entry.title,
        "collection_id": entry.collection_id.to_string(),
        "created_at": entry.created_at,
        "updated_at": entry.updated_at,
        "values": values_json(ctx, entry, fields),
        "linked_from": linked_from_json(ctx, entry.id)?,
    }))
}

fn list_collections_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

/// Every collection this app may read, with how many fields and entries it has.
fn list_collections(ctx: &DoorContext, _input: Value) -> DoorResult<ToolOutput> {
    let collections: Vec<Collection> = {
        let ws = ctx.workspace();
        ws.list_collections().map_err(DoorError::from)?
    };
    let mut out = Vec::new();
    for collection in collections {
        if !ctx.can_read_collection(collection.id) {
            continue;
        }
        let (fields, entries) = {
            let ws = ctx.workspace();
            (
                ws.list_fields(collection.id).map_err(DoorError::from)?,
                ws.collection_entries(collection.id)
                    .map_err(DoorError::from)?,
            )
        };
        let entry_count = entries
            .iter()
            .filter(|entry| ctx.can_read_page(entry.id))
            .count();
        out.push(json!({
            "id": collection.id.to_string(),
            "name": collection.name,
            "icon": collection.icon,
            "description": collection.description,
            "built_in": collection.built_in,
            "field_count": fields.len(),
            "entry_count": entry_count,
        }));
    }
    Ok(ToolOutput::new(Value::Array(out)))
}

fn list_entries_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "collection": {
                "type": "string",
                "description": "The collection's id, as `list_collections` returns it, or its name."
            },
            "id": {
                "type": "string",
                "description": "Alias for `collection`, used by the HTTP route."
            },
            "view": {
                "type": "string",
                "description": "A saved view id. Its filter, sort and grouping are used instead of the arguments below."
            },
            "filter": {
                "type": "object",
                "description": "A filter: {\"match\":\"and\"|\"or\",\"conditions\":[{\"field_id\":\"…\",\"op\":\"contains\",\"value\":\"…\"}]}. Leave field_id out to test the title. Operators: contains, is, is_not, is_empty, before, after, gt, gte, lt, lte, checked, unchecked, has, has_not."
            },
            "sort": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "field_id": {"type": "string"},
                        "direction": {"type": "string", "enum": ["asc", "desc"]}
                    },
                    "additionalProperties": false
                },
                "description": "Sort keys, first wins. Leave field_id out to sort by title."
            }
        },
        "additionalProperties": false
    })
}

/// One collection's fields and the entries the app may read, after a saved
/// view's filter and sort or the filter and sort given here.
fn list_entries(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let wanted = collection_argument(&input)?;
    let collection = {
        let ws = ctx.workspace();
        ws.resolve_collection(&wanted)
            .map_err(|_| DoorError::not_found("that collection does not exist"))?
    };
    if !ctx.can_read_collection(collection.id) {
        return Err(DoorError::not_found("that collection does not exist"));
    }
    let fields = {
        let ws = ctx.workspace();
        ws.list_fields(collection.id).map_err(DoorError::from)?
    };

    let (filter, sort, kind, group_field_id) = match input.get("view").and_then(Value::as_str) {
        Some(view_id) => {
            let view = Uuid::parse_str(view_id)
                .ok()
                .and_then(|id| {
                    let ws = ctx.workspace();
                    ws.get_view(id).ok()
                })
                .ok_or_else(|| DoorError::not_found("that view does not exist"))?;
            if view.collection_id != collection.id {
                return Err(DoorError::not_found("that view does not exist"));
            }
            (
                view.options.filter,
                view.options.sort,
                view.options.kind,
                view.options.group_field_id,
            )
        }
        None => {
            let filter = match input.get("filter") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    serde_json::from_value::<Filter>(value.clone())
                        .map_err(|_| DoorError::invalid_input("`filter` is not a valid filter"))?,
                ),
            };
            let sort = match input.get("sort") {
                None | Some(Value::Null) => Vec::new(),
                Some(value) => serde_json::from_value::<Vec<SortKey>>(value.clone())
                    .map_err(|_| DoorError::invalid_input("`sort` is not a valid sort"))?,
            };
            (filter, sort, ViewKind::Table, None)
        }
    };

    let entries = {
        let ws = ctx.workspace();
        ws.list_entries(collection.id, filter.as_ref(), &sort)
            .map_err(DoorError::from)?
    };
    let entries = ctx.filter_pages(entries, |entry| entry.id);
    let entries: Vec<Value> = entries
        .iter()
        .map(|entry| entry_json(ctx, entry, &fields))
        .collect::<DoorResult<Vec<_>>>()?;

    Ok(ToolOutput::new(json!({
        "collection": {
            "id": collection.id.to_string(),
            "name": collection.name,
            "built_in": collection.built_in,
        },
        "view": {
            "kind": match kind { ViewKind::Table => "table", ViewKind::Board => "board" },
            "group_field_id": group_field_id.map(|id| id.to_string()),
        },
        "fields": fields
            .iter()
            .map(|field| field_json(ctx, field))
            .collect::<Vec<_>>(),
        "entries": entries,
        "count": entries.len(),
    })))
}

/// The collection tools. Registered beside the Life tools.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_collections",
            description: "List the collections this app may read (for example Books, Tasks, Reading), with how many fields and entries each has.",
            input_schema: list_collections_schema,
            scope: COLLECTIONS_READ,
            section: Section::Collections,
            writes: false,
            handler: crate::door::registry::Handler::Vault(list_collections),
        },
        Tool {
            name: "list_entries",
            description: "One collection's fields and entries, with typed values. Accepts a saved view id, or a filter and sort in the documented JSON shape.",
            input_schema: list_entries_schema,
            scope: COLLECTIONS_READ,
            section: Section::Collections,
            writes: false,
            handler: crate::door::registry::Handler::Vault(list_entries),
        },
    ]
}

/// Friendly HTTP routes for the collection tools.
pub fn routes() -> Vec<HttpRoute> {
    vec![
        HttpRoute {
            method: HttpMethod::Get,
            path: "/collections",
            tool: "list_collections",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/collections/{id}/entries",
            tool: "list_entries",
            query_aliases: &[],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::domain::{Choice, FieldOptions};
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::AppScopes;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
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

    fn collections_read() -> App {
        app_with(AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            ..Default::default()
        })
    }

    fn call(ws: &mut Workspace, app: &App, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let visibility = Visibility::load(ws.store().conn(), app.scopes.clone()).unwrap();
        let ctx = super::super::context::DoorContext::new(app, ws, visibility);
        let tool = if tool == "search"
            || tool == "get_page"
            || tool == "list_pages"
            || tool == "page_links"
        {
            super::super::registry::find(tool).unwrap()
        } else {
            tools()
                .into_iter()
                .find(|candidate| candidate.name == tool)
                .unwrap()
        };
        match tool.handler {
            crate::door::registry::Handler::Vault(handler) => handler(&ctx, input),
            crate::door::registry::Handler::Projects(_) => {
                unreachable!("collections have no Projects tool")
            }
        }
    }

    fn insert_text(ws: &mut Workspace, page: Uuid, text: &str) {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new(text));
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page, &update).unwrap();
    }

    fn books(dir: &Path) -> (Workspace, Uuid, Uuid) {
        let mut ws = workspace(dir);
        let collection = ws.create_collection("Books", None, None, false).unwrap();
        let rating = ws
            .create_field(
                collection.id,
                "Rating",
                FieldType::Number,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        ws.create_entry(collection.id, "Dune").unwrap();
        (ws, collection.id, rating.id)
    }

    #[test]
    fn entries_are_listed_with_fields_and_typed_values() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, collection, rating) = books(dir.path());
        let entry = ws.collection_entries(collection).unwrap()[0].id;
        ws.set_entry_value(entry, rating, 5.into()).unwrap();
        let app = collections_read();

        let listed = call(&mut ws, &app, "list_collections", json!({})).unwrap();
        let names: Vec<&str> = listed
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|collection| collection["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"Books"));

        let out = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": "Books" }),
        )
        .unwrap();
        assert_eq!(out.value["count"], 1);
        assert_eq!(out.value["fields"][0]["type"], "number");
        assert_eq!(out.value["fields"][0]["id"], rating.to_string());
        assert_eq!(out.value["entries"][0]["title"], "Dune");
        assert_eq!(
            out.value["entries"][0]["values"][rating.to_string()],
            5,
            "a number stays a number"
        );
    }

    #[test]
    fn a_private_collection_never_leaks_through_any_tool() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let diary = ws.create_collection("Diary", None, None, true).unwrap();
        let entry = ws.create_entry(diary.id, "Secret diary").unwrap();
        insert_text(&mut ws, entry.id, "the private words");
        let child = ws.create_page("Child", None, Some(entry.id)).unwrap();
        insert_text(&mut ws, child.id, "private child words");
        ws.refresh_index().unwrap();
        let app = collections_read();

        // Collections: neither the list nor its entries.
        let listed = call(&mut ws, &app, "list_collections", json!({})).unwrap();
        assert!(
            !listed.value.to_string().contains("Diary"),
            "{}",
            listed.value
        );
        let error = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": "Diary" }),
        )
        .unwrap_err();
        assert_eq!(
            error.code,
            super::super::DoorErrorCode::NotFound,
            "the list itself is hidden"
        );

        // Life tools: the entry is not found, and never named by search.
        let error = call(&mut ws, &app, "get_page", json!({ "id": entry.id })).unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
        let error = call(&mut ws, &app, "get_page", json!({ "id": child.id })).unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
        let error = call(&mut ws, &app, "page_links", json!({ "id": entry.id })).unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
        let top = call(&mut ws, &app, "list_pages", json!({})).unwrap();
        assert!(
            !top.value.to_string().contains("Secret diary"),
            "{}",
            top.value
        );
        let found = call(&mut ws, &app, "search", json!({ "query": "private" })).unwrap();
        assert!(
            found.value.as_array().unwrap().is_empty(),
            "{}",
            found.value
        );
        for hit in found.value.as_array().unwrap() {
            assert!(!hit.to_string().contains("Secret diary"));
        }
    }

    #[test]
    fn a_collection_allow_list_limits_what_the_app_sees() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let films = ws.create_collection("Films", None, None, false).unwrap();
        let book = ws.create_entry(books.id, "Dune").unwrap();
        let film = ws.create_entry(films.id, "Arrival").unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            collections: BTreeSet::from(["books".to_owned()]),
            ..Default::default()
        });

        let listed = call(&mut ws, &app, "list_collections", json!({})).unwrap();
        let names: Vec<&str> = listed
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|collection| collection["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Books"]);

        assert_eq!(
            call(
                &mut ws,
                &app,
                "list_entries",
                json!({ "collection": books.id })
            )
            .unwrap()
            .value["count"],
            1
        );
        let error = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": films.id }),
        )
        .unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);

        // The Life tools obey the same rule: no film entry can be read by id.
        let error = call(&mut ws, &app, "get_page", json!({ "id": film.id })).unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
        let found = call(&mut ws, &app, "search", json!({ "query": "Arrival" })).unwrap();
        let ids: Vec<&str> = found
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit["id"].as_str().unwrap())
            .collect();
        assert!(!ids.contains(&film.id.to_string().as_str()));
        let top = call(&mut ws, &app, "list_pages", json!({})).unwrap();
        assert!(!top.value.to_string().contains(&film.id.to_string()));
        let _ = book;
    }

    #[test]
    fn filters_sorting_and_saved_views_are_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let rating = ws
            .create_field(
                books.id,
                "Rating",
                FieldType::Number,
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
                    choices: vec![
                        Choice {
                            id: "to-read".into(),
                            name: "To read".into(),
                            color: "amber".into(),
                        },
                        Choice {
                            id: "done".into(),
                            name: "Done".into(),
                            color: "green".into(),
                        },
                    ],
                    include_time: false,
                },
                None,
            )
            .unwrap();
        for (title, rating_value, status_value) in [("Dune", 5, "to-read"), ("Emma", 4, "done")] {
            let entry = ws.create_entry(books.id, title).unwrap();
            ws.set_entry_value(entry.id, rating.id, rating_value.into())
                .unwrap();
            ws.set_entry_value(entry.id, status.id, status_value.into())
                .unwrap();
        }
        let view = ws
            .create_view(
                books.id,
                "To read",
                crate::domain::ViewOptions {
                    filter: Some(
                        serde_json::from_value(json!({
                            "match": "and",
                            "conditions": [{"field_id": status.id, "op": "is", "value": "to-read"}]
                        }))
                        .unwrap(),
                    ),
                    sort: vec![serde_json::from_value(
                        json!({"field_id": rating.id, "direction": "desc"}),
                    )
                    .unwrap()],
                    kind: crate::domain::ViewKind::Table,
                    group_field_id: None,
                },
            )
            .unwrap();
        let app = collections_read();

        // By saved view id.
        let by_view = call(
            &mut ws,
            &app,
            "list_entries",
            json!({
                "collection": books.id, "view": view.id
            }),
        )
        .unwrap();
        assert_eq!(by_view.value["count"], 1);
        assert_eq!(by_view.value["entries"][0]["title"], "Dune");

        // By the same filter and sort JSON.
        let by_json = call(
            &mut ws,
            &app,
            "list_entries",
            json!({
                "collection": books.id,
                "filter": {"match":"and","conditions":[
                    {"field_id": status.id, "op": "is_not", "value": "to-read"}
                ]},
                "sort": [{"field_id": rating.id, "direction": "asc"}]
            }),
        )
        .unwrap();
        assert_eq!(by_json.value["count"], 1);
        assert_eq!(by_json.value["entries"][0]["title"], "Emma");

        // An unknown view is not found, not silently ignored.
        let error = call(
            &mut ws,
            &app,
            "list_entries",
            json!({
                "collection": books.id, "view": Uuid::now_v7()
            }),
        )
        .unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
    }

    #[test]
    fn relations_are_returned_both_ways_and_respect_privacy() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let private = ws.create_collection("Diary", None, None, true).unwrap();
        let related = ws
            .create_field(
                books.id,
                "Sequel of",
                FieldType::Link,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        let dune = ws.create_entry(books.id, "Dune").unwrap();
        let messiah = ws.create_entry(books.id, "Dune Messiah").unwrap();
        ws.set_entry_value(messiah.id, related.id, dune.id.to_string().into())
            .unwrap();
        // A private entry also points at Dune; it must not appear.
        let secret = ws.create_entry(private.id, "Secret note").unwrap();
        let secret_field = ws
            .create_field(
                private.id,
                "About",
                FieldType::Link,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        ws.set_entry_value(secret.id, secret_field.id, dune.id.to_string().into())
            .unwrap();
        let app = collections_read();

        let out = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": books.id }),
        )
        .unwrap();
        let dune_json = out.value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["title"] == "Dune")
            .unwrap();
        let linked = dune_json["linked_from"].as_array().unwrap();
        assert_eq!(linked.len(), 1, "the private link is not named: {linked:?}");
        assert_eq!(linked[0]["entry_id"], messiah.id.to_string());
        assert_eq!(linked[0]["field_name"], "Sequel of");

        // The forward value is an entry id and its title.
        let messiah_json = out.value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["title"] == "Dune Messiah")
            .unwrap();
        assert_eq!(
            messiah_json["values"][related.id.to_string()],
            json!({ "id": dune.id.to_string(), "title": "Dune" })
        );
    }

    #[test]
    fn a_link_to_an_entry_the_app_may_not_see_is_null() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let films = ws.create_collection("Films", None, None, false).unwrap();
        let related = ws
            .create_field(
                books.id,
                "Film",
                FieldType::Link,
                FieldOptions::default(),
                None,
            )
            .unwrap();
        let film = ws.create_entry(films.id, "Arrival").unwrap();
        let book = ws.create_entry(books.id, "Story of your life").unwrap();
        ws.set_entry_value(book.id, related.id, film.id.to_string().into())
            .unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            collections: BTreeSet::from(["books".to_owned()]),
            ..Default::default()
        });

        let out = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": "Books" }),
        )
        .unwrap();
        let values = &out.value["entries"][0]["values"];
        assert!(
            values.get(related.id.to_string()).is_none(),
            "the hidden target is null and omitted: {values}"
        );
        assert!(!out.value.to_string().contains(&film.id.to_string()));
    }

    #[test]
    fn the_registry_pipeline_serves_a_public_entry_and_hides_a_private_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let public = ws.create_entry(books.id, "Dune").unwrap();
        insert_text(&mut ws, public.id, "the desert planet");
        let diary = ws.create_collection("Diary", None, None, true).unwrap();
        let secret = ws.create_entry(diary.id, "A secret").unwrap();
        insert_text(&mut ws, secret.id, "the private words");
        ws.refresh_index().unwrap();

        // A real pairing with only the collections scope, through `respond`.
        let (_app, token) = super::super::apps::create(
            ws.store().conn(),
            "Claude",
            AppScopes {
                sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
                ..Default::default()
            },
            false,
            1,
        )
        .unwrap();

        let listed = super::super::respond(&mut ws, &token, "list_collections", json!({})).unwrap();
        let names: Vec<&str> = listed
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|collection| collection["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"Books"));
        assert!(!names.contains(&"Diary"));

        // The entry is a page, so the Life tools find it too when it is public.
        let page = super::super::respond(&mut ws, &token, "get_page", json!({ "id": public.id }));
        // This app has no life:read scope, so the pipeline refuses before the handler.
        assert_eq!(
            page.unwrap_err().code,
            super::super::DoorErrorCode::Forbidden
        );

        let found = super::super::respond(
            &mut ws,
            &token,
            "list_entries",
            json!({
                "collection": books.id
            }),
        )
        .unwrap();
        assert_eq!(found.value["entries"][0]["title"], "Dune");

        // A private collection, or one outside the scope, is not found.
        let error = super::super::respond(
            &mut ws,
            &token,
            "list_entries",
            json!({
                "collection": diary.id
            }),
        )
        .unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::NotFound);
    }

    #[test]
    fn a_public_entry_is_found_by_search_but_a_private_ones_collection_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let public = ws.create_entry(books.id, "Dune").unwrap();
        insert_text(&mut ws, public.id, "the desert planet");
        let diary = ws.create_collection("Diary", None, None, true).unwrap();
        let secret = ws.create_entry(diary.id, "A secret").unwrap();
        insert_text(&mut ws, secret.id, "the private words");
        ws.refresh_index().unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([
                COLLECTIONS_READ.to_owned(),
                crate::door::scopes::LIFE_READ.to_owned(),
            ]),
            ..Default::default()
        });

        let found = call(&mut ws, &app, "search", json!({ "query": "desert" })).unwrap();
        assert!(found
            .value
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["id"] == public.id.to_string()));
        let hidden = call(&mut ws, &app, "get_page", json!({ "id": secret.id })).unwrap_err();
        assert_eq!(hidden.code, super::super::DoorErrorCode::NotFound);
    }

    #[test]
    fn an_entry_needs_the_collections_scope_through_the_life_tools() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let entry = ws.create_entry(books.id, "Dune").unwrap();
        insert_text(&mut ws, entry.id, "the desert planet");
        // An ordinary page mentions the entry's title in its text.
        let reading = ws.create_page("Reading list", None, None).unwrap();
        insert_text(&mut ws, reading.id, "I read Dune last week");
        ws.refresh_index().unwrap();

        let (_life, life_token) = super::super::apps::create(
            ws.store().conn(),
            "Life only",
            AppScopes::life_read(),
            false,
            1,
        )
        .unwrap();

        // Every Life tool refuses the entry, because the app lacks collections.
        for (tool, input) in [
            ("get_page", json!({ "id": entry.id })),
            ("page_links", json!({ "id": entry.id })),
        ] {
            let error = super::super::respond(&mut ws, &life_token, tool, input).unwrap_err();
            assert_eq!(
                error.code,
                super::super::DoorErrorCode::NotFound,
                "{tool} must not read an entry without the collections scope"
            );
        }
        let top = super::super::respond(&mut ws, &life_token, "list_pages", json!({})).unwrap();
        assert!(
            !top.value.to_string().contains(&entry.id.to_string()),
            "{}",
            top.value
        );
        assert!(!top.value.to_string().contains("Dune"), "{}", top.value);

        let found =
            super::super::respond(&mut ws, &life_token, "search", json!({ "query": "Dune" }))
                .unwrap();
        let hits = found.value.as_array().unwrap();
        assert_eq!(hits.len(), 1, "only the ordinary page matches: {hits:?}");
        assert_eq!(hits[0]["id"], reading.id.to_string());
        let snippet = hits[0]["snippet"].as_str().unwrap();
        assert!(
            !snippet.contains("Dune"),
            "the hidden entry's title is redacted from the snippet: {snippet}"
        );
        assert!(
            snippet.contains(crate::domain::HIDDEN_PAGE_TEXT),
            "{snippet}"
        );

        // With the collections scope as well, the same entry is readable.
        let (_both, both_token) = super::super::apps::create(
            ws.store().conn(),
            "Life and collections",
            AppScopes {
                sections: BTreeSet::from([
                    crate::door::scopes::LIFE_READ.to_owned(),
                    COLLECTIONS_READ.to_owned(),
                ]),
                ..Default::default()
            },
            false,
            2,
        )
        .unwrap();
        let page =
            super::super::respond(&mut ws, &both_token, "get_page", json!({ "id": entry.id }))
                .unwrap();
        assert_eq!(page.value["title"], "Dune");
        let found =
            super::super::respond(&mut ws, &both_token, "search", json!({ "query": "desert" }))
                .unwrap();
        assert!(found
            .value
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["id"] == entry.id.to_string()));
        let top = super::super::respond(&mut ws, &both_token, "list_pages", json!({})).unwrap();
        assert!(top.value.to_string().contains(&entry.id.to_string()));
        super::super::respond(
            &mut ws,
            &both_token,
            "page_links",
            json!({ "id": entry.id }),
        )
        .unwrap();
    }

    #[test]
    fn a_link_fields_target_collection_is_null_when_the_app_cannot_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let private_films = ws
            .create_collection("Private films", None, None, true)
            .unwrap();
        let other_films = ws
            .create_collection("Other films", None, None, false)
            .unwrap();
        let hidden_private = ws
            .create_field(
                books.id,
                "Private film",
                FieldType::Link,
                FieldOptions::default(),
                Some(private_films.id),
            )
            .unwrap();
        let hidden_other = ws
            .create_field(
                books.id,
                "Other film",
                FieldType::Link,
                FieldOptions::default(),
                Some(other_films.id),
            )
            .unwrap();
        let visible = ws
            .create_field(
                books.id,
                "Sequel",
                FieldType::Link,
                FieldOptions::default(),
                Some(books.id),
            )
            .unwrap();
        ws.create_entry(books.id, "Dune").unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            collections: BTreeSet::from(["books".to_owned()]),
            ..Default::default()
        });

        let out = call(
            &mut ws,
            &app,
            "list_entries",
            json!({ "collection": books.id }),
        )
        .unwrap();
        let field = |id: Uuid| {
            out.value["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["id"] == id.to_string())
                .unwrap()
                .clone()
        };
        assert_eq!(field(hidden_private.id)["link_collection_id"], Value::Null);
        assert_eq!(field(hidden_other.id)["link_collection_id"], Value::Null);
        assert_eq!(
            field(visible.id)["link_collection_id"],
            books.id.to_string()
        );
        // The hidden collection's id is nowhere in the answer.
        assert!(!out
            .value
            .to_string()
            .contains(&private_films.id.to_string()));
        assert!(!out.value.to_string().contains(&other_films.id.to_string()));
    }

    #[test]
    fn every_collection_tool_names_its_scope_and_route() {
        for tool in tools() {
            assert_eq!(tool.scope, COLLECTIONS_READ);
            assert_eq!(tool.section, Section::Collections);
            assert!(!tool.writes);
        }
        let routes = routes();
        assert!(
            routes
                .iter()
                .any(|route| route.tool == "list_entries"
                    && route.path == "/collections/{id}/entries")
        );
    }
}
