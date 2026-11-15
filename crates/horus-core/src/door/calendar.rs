//! Calendar through the door: events from the connector sources, for an app
//! holding `calendar:read`.
//!
//! What comes out is deliberately smaller than the vault's row: never the
//! connector's own `external_id`, never the event's `url`, and never anything
//! from a source the owner hid from apps. The two bounds in [`MAX_WINDOW_DAYS`]
//! keep one call from walking years of events.

use chrono::NaiveDate;
use serde_json::{json, Value};

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::registry::{string_argument, HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::CALENDAR_READ;
use crate::domain::VisibleEvent;

/// The widest window one call may ask for, in days.
pub const MAX_WINDOW_DAYS: i64 = 400;

fn list_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": {
                "type": "string",
                "description": "First day of the window, as YYYY-MM-DD."
            },
            "to": {
                "type": "string",
                "description": "Last day of the window, as YYYY-MM-DD. At most 400 days after `from`."
            }
        },
        "required": ["from", "to"],
        "additionalProperties": false
    })
}

fn event_json(event: &VisibleEvent) -> Value {
    json!({
        "id": event.id,
        "title": event.title,
        "all_day": event.all_day,
        "start": event.start,
        "end": event.end,
        "kind": event.kind,
        "cancelled": event.cancelled,
        "location": event.location,
        "description": event.description,
        "source": event.source,
    })
}

/// A required `YYYY-MM-DD` argument.
fn date_argument(input: &Value, key: &str) -> DoorResult<NaiveDate> {
    let raw = string_argument(input, key)?.trim();
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| DoorError::invalid_input(format!("`{key}` is not a date (YYYY-MM-DD)")))
}

/// Events between two days, from every source the owner has not hidden.
fn list_events(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let from = date_argument(&input, "from")?;
    let to = date_argument(&input, "to")?;
    if from > to {
        return Err(DoorError::invalid_input("the window is reversed"));
    }
    if (to - from).num_days() > MAX_WINDOW_DAYS {
        return Err(DoorError::invalid_input(format!(
            "the window is longer than {MAX_WINDOW_DAYS} days"
        )));
    }
    let events = {
        let ws = ctx.workspace();
        ws.list_events_visible(
            &from.format("%Y-%m-%d").to_string(),
            &to.format("%Y-%m-%d").to_string(),
        )
        .map_err(DoorError::from)?
    };
    let count = events.len();
    Ok(ToolOutput::counted(
        Value::Array(events.iter().map(event_json).collect()),
        count,
    ))
}

/// The calendar tool, registered beside the Documents ones.
pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "list_events",
        description: "List calendar events between two days, across every source the owner shares. Titles, times, kind and place; never links.",
        input_schema: list_schema,
        scope: CALENDAR_READ,
        section: Section::Calendar,
        writes: false,
        handler: super::registry::Handler::Vault(list_events),
    }]
}

/// The friendly route: `GET /v1/events?from=&to=`.
pub fn routes() -> Vec<HttpRoute> {
    vec![HttpRoute {
        method: HttpMethod::Get,
        path: "/events",
        tool: "list_events",
        query_aliases: &[],
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{ConnectorEvent, CoveredWindow};
    use crate::domain::Workspace;
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::{AppScopes, DoorErrorCode};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn calendar_app() -> App {
        App {
            id: uuid::Uuid::now_v7(),
            name: "Claude".into(),
            token_hint: "horus_x".into(),
            scopes: AppScopes {
                sections: BTreeSet::from([CALENDAR_READ.to_owned()]),
                ..Default::default()
            },
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn event(id: &str, title: &str, start: &str) -> ConnectorEvent {
        ConnectorEvent {
            external_id: id.to_owned(),
            title: title.to_owned(),
            all_day: false,
            start: start.to_owned(),
            end: None,
            kind: "class".to_owned(),
            cancelled: false,
            location: Some("Room 12".to_owned()),
            description: None,
            url: Some("https://example.invalid/secret".to_owned()),
            updated_at: None,
        }
    }

    fn covered(from: &str, to: &str) -> CoveredWindow {
        CoveredWindow {
            from: from.to_owned(),
            to: to.to_owned(),
        }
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

    fn seed(ws: &mut Workspace) {
        let school = ws.ensure_source("vklass", "vklass", "Vklass").unwrap();
        ws.upsert_events(
            &school.id,
            &[event("a", "Math", "2026-11-13T09:00:00+01:00")],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
        let mail = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        ws.upsert_events(
            &mail.id,
            &[event("b", "Dentist", "2026-11-14T10:00:00+01:00")],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
    }

    #[test]
    fn lists_events_across_sources_with_no_url_or_external_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let app = calendar_app();

        let out = call(
            &mut ws,
            &app,
            "list_events",
            json!({"from": "2026-11-01", "to": "2026-11-30"}),
        )
        .unwrap();
        assert_eq!(out.item_count, 2, "the log counts what was returned");
        let items = out.value.as_array().unwrap();
        assert_eq!(items[0]["title"], "Math");
        assert_eq!(items[0]["source"], "Vklass");
        assert_eq!(items[1]["source"], "Gmail");
        for item in items {
            assert!(item.get("url").is_none(), "no link leaves");
            assert!(item.get("external_id").is_none(), "no connector id leaves");
        }
    }

    #[test]
    fn a_hidden_source_disappears_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let app = calendar_app();
        ws.set_source_hidden("vklass", true).unwrap();

        let out = call(
            &mut ws,
            &app,
            "list_events",
            json!({"from": "2026-11-01", "to": "2026-11-30"}),
        )
        .unwrap();
        let titles: Vec<&str> = out
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["Dentist"]);
    }

    #[test]
    fn the_window_must_be_ordered_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = calendar_app();

        let error = call(
            &mut ws,
            &app,
            "list_events",
            json!({"from": "2026-11-30", "to": "2026-11-01"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::InvalidInput);

        let error = call(
            &mut ws,
            &app,
            "list_events",
            json!({"from": "2024-01-01", "to": "2026-11-01"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::InvalidInput);
        assert!(error.message.contains("400"), "{}", error.message);

        let error = call(
            &mut ws,
            &app,
            "list_events",
            json!({"from": "yesterday", "to": "2026-11-01"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::InvalidInput);

        let error = call(&mut ws, &app, "list_events", json!({"from": "2026-11-01"})).unwrap_err();
        assert_eq!(error.code, DoorErrorCode::InvalidInput);
    }

    #[test]
    fn a_mail_only_app_cannot_reach_the_calendar() {
        let tool = crate::door::registry::find("list_events").unwrap();
        assert_eq!(tool.scope, CALENDAR_READ);
        assert_eq!(tool.section, Section::Calendar);
        assert!(!tool.writes);
        let mail_only = AppScopes {
            sections: BTreeSet::from([crate::door::scopes::MAIL_READ.to_owned()]),
            ..Default::default()
        };
        assert!(!crate::door::registry::scope_allows(&tool, &mail_only));
        assert!(crate::door::registry::scope_allows(
            &tool,
            &calendar_app().scopes
        ));
    }

    #[test]
    fn the_pipeline_refuses_a_missing_scope_and_logs_the_count() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let (_, life_token) =
            crate::door::apps::create(ws.store().conn(), "Life", AppScopes::life_read(), false, 1)
                .unwrap();
        let scopes = AppScopes {
            sections: BTreeSet::from([CALENDAR_READ.to_owned()]),
            ..Default::default()
        };
        let (app, token) =
            crate::door::apps::create(ws.store().conn(), "Calendar", scopes, false, 1).unwrap();

        let error = crate::door::respond(
            &mut ws,
            &life_token,
            "list_events",
            json!({"from": "2026-11-01", "to": "2026-11-30"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Forbidden);

        let out = crate::door::respond(
            &mut ws,
            &token,
            "list_events",
            json!({"from": "2026-11-01", "to": "2026-11-30"}),
        )
        .unwrap();
        assert_eq!(out.item_count, 2);
        let entries = crate::door::log::for_app(ws.store().conn(), app.id, 10).unwrap();
        assert_eq!(entries[0].name, "list_events");
        assert_eq!(entries[0].result_code, "ok");
        assert_eq!(entries[0].item_count, 2, "the log counts what came back");

        // A locked vault refuses it before the handler runs.
        let backend = LockedBackend;
        let error = crate::door::service::handle(
            &backend,
            &token,
            "list_events",
            json!({"from": "2026-11-01", "to": "2026-11-30"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Locked);
    }

    struct LockedBackend;

    impl crate::door::service::Backend for LockedBackend {
        fn is_unlocked(&self) -> bool {
            false
        }
        fn call(
            &self,
            _token: &str,
            _tool: &str,
            _input: Value,
            _kind: &'static str,
        ) -> Option<DoorResult<ToolOutput>> {
            None
        }
        fn described_tools(&self, _token: &str) -> Option<DoorResult<Value>> {
            None
        }
        fn active_app_count(&self) -> Option<i64> {
            None
        }
        fn token_is_valid(&self, _token: &str) -> bool {
            false
        }
    }
}
