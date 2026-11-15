//! Connector mail through the door, for an app holding `mail:read`.
//!
//! Only `messages` rows are served: the Inbox's `inbox_*` tools stay separate,
//! and `notifications` never leave through here. A message body is capped at
//! [`MAX_DOOR_TEXT_CHARS`] and says so with `body_truncated`; the message's
//! `url` and the connector's `external_id` are never sent. Sources the owner
//! hid from apps contribute nothing.

use serde_json::{json, Value};

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::registry::{HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::MAIL_READ;
use crate::domain::{MailMessage, MAX_DOOR_TEXT_CHARS};

/// How many messages one call returns when the app names no limit.
pub const DEFAULT_LIMIT: usize = 20;
/// The most one call may return.
pub const MAX_LIMIT: usize = 50;

fn list_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source": {
                "type": ["string", "null"],
                "description": "Only messages from this source, by id or name. Leave out for every source the owner shares."
            },
            "unread_only": {
                "type": "boolean",
                "description": "Only messages still unread. Default false."
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIMIT,
                "description": "How many messages to return, newest first. Default 20."
            }
        },
        "additionalProperties": false
    })
}

fn message_json(message: &MailMessage) -> Value {
    let body = message.body.as_deref().map(|body| {
        let capped: String = body.chars().take(MAX_DOOR_TEXT_CHARS).collect();
        let truncated = capped.chars().count() < body.chars().count();
        (capped, truncated)
    });
    json!({
        "id": message.id,
        "source": message.source_name,
        "sender": message.sender,
        "subject": message.subject,
        "sent_at": message.sent_at,
        "unread": message.unread,
        "has_attachments": message.has_attachments,
        "body": body.as_ref().map(|(text, _)| text.clone()),
        "body_truncated": body.as_ref().map(|(_, truncated)| *truncated).unwrap_or(false),
    })
}

/// Messages from every source the owner shares, newest first.
fn list_mail(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let source = match input.get("source") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let raw = super::registry::string_argument(&input, "source")?.trim();
            if raw.is_empty() {
                return Err(DoorError::invalid_input("`source` is empty"));
            }
            Some(raw.to_owned())
        }
    };
    let unread_only = match input.get("unread_only") {
        None | Some(Value::Null) => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| DoorError::invalid_input("`unread_only` must be true or false"))?,
    };
    let limit = match input.get("limit") {
        None | Some(Value::Null) => DEFAULT_LIMIT,
        Some(value) => value
            .as_u64()
            .map(|n| (n as usize).clamp(1, MAX_LIMIT))
            .ok_or_else(|| DoorError::invalid_input("`limit` must be a number"))?,
    };
    let messages = {
        let ws = ctx.workspace();
        ws.list_messages_visible(source.as_deref(), unread_only, limit)
            .map_err(DoorError::from)?
    };
    let count = messages.len();
    Ok(ToolOutput::counted(
        Value::Array(messages.iter().map(message_json).collect()),
        count,
    ))
}

/// The mail tool, registered beside the calendar one.
pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "list_mail",
        description: "List connector mail: sender, subject, time and a capped body, newest first. Never attachments, links or the Inbox's own notices.",
        input_schema: list_schema,
        scope: MAIL_READ,
        section: Section::Mail,
        writes: false,
        handler: super::registry::Handler::Vault(list_mail),
    }]
}

/// The friendly route: `GET /v1/mail?source=&unread_only=&limit=`.
pub fn routes() -> Vec<HttpRoute> {
    vec![HttpRoute {
        method: HttpMethod::Get,
        path: "/mail",
        tool: "list_mail",
        query_aliases: &[],
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{ConnectorMessage, ConnectorNotification};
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

    fn mail_app() -> App {
        App {
            id: uuid::Uuid::now_v7(),
            name: "Claude".into(),
            token_hint: "horus_x".into(),
            scopes: AppScopes {
                sections: BTreeSet::from([MAIL_READ.to_owned()]),
                ..Default::default()
            },
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn message(id: &str, sender: &str, sent_at: &str, unread: bool) -> ConnectorMessage {
        ConnectorMessage {
            external_id: id.to_owned(),
            thread_id: Some(id.to_owned()),
            sender: Some(sender.to_owned()),
            subject: Some(format!("Subject {id}")),
            body: Some("Body".to_owned()),
            sent_at: sent_at.to_owned(),
            url: Some("https://example.invalid/secret".to_owned()),
            unread,
            has_attachments: false,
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
        let gmail = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        ws.upsert_messages(
            &gmail.id,
            &[
                message("g1", "Teacher", "2026-11-13T14:03:00+01:00", true),
                message("g2", "Friend", "2026-11-12T08:00:00+01:00", false),
            ],
        )
        .unwrap();
        let vklass = ws.ensure_source("vklass", "vklass", "Vklass").unwrap();
        ws.upsert_messages(
            &vklass.id,
            &[message("v1", "School", "2026-11-11T09:00:00+01:00", true)],
        )
        .unwrap();
        // A notification is not mail for these tools.
        ws.upsert_notifications(
            &vklass.id,
            &[ConnectorNotification {
                external_id: "n1".into(),
                title: "Notice".into(),
                body: None,
                url: None,
                posted_at: "2026-11-10T07:51:00+01:00".into(),
            }],
        )
        .unwrap();
    }

    #[test]
    fn lists_messages_newest_first_with_no_url_or_external_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let app = mail_app();

        let out = call(&mut ws, &app, "list_mail", json!({})).unwrap();
        assert_eq!(out.item_count, 3, "notifications are never mail");
        let items = out.value.as_array().unwrap();
        assert_eq!(items[0]["source"], "Gmail");
        assert_eq!(items[0]["sender"], "Teacher");
        for item in items {
            assert!(item.get("url").is_none());
            assert!(item.get("external_id").is_none());
            assert!(item.get("title").is_none(), "an update is not a message");
            assert_eq!(item["body_truncated"], false);
            assert_eq!(item["body"], "Body");
        }
    }

    #[test]
    fn source_unread_and_limit_all_narrow_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let app = mail_app();

        let unread = call(&mut ws, &app, "list_mail", json!({"unread_only": true})).unwrap();
        assert_eq!(unread.item_count, 2);
        assert!(unread
            .value
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["unread"] == true));

        let by_id = call(&mut ws, &app, "list_mail", json!({"source": "vklass"})).unwrap();
        assert_eq!(by_id.item_count, 1);
        assert_eq!(by_id.value[0]["sender"], "School");

        let by_name = call(&mut ws, &app, "list_mail", json!({"source": "Gmail"})).unwrap();
        assert_eq!(by_name.item_count, 2);

        let capped = call(&mut ws, &app, "list_mail", json!({"limit": 1})).unwrap();
        assert_eq!(capped.item_count, 1);
        assert_eq!(capped.value[0]["sender"], "Teacher");
    }

    #[test]
    fn a_hidden_source_disappears_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        seed(&mut ws);
        let app = mail_app();
        ws.set_source_hidden("gmail", true).unwrap();

        let out = call(&mut ws, &app, "list_mail", json!({})).unwrap();
        let senders: Vec<&str> = out
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["sender"].as_str().unwrap())
            .collect();
        assert_eq!(senders, ["School"]);

        // Naming the hidden source explicitly finds nothing either.
        let out = call(&mut ws, &app, "list_mail", json!({"source": "gmail"})).unwrap();
        assert_eq!(out.item_count, 0);
    }

    #[test]
    fn a_long_body_is_capped_and_flagged() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let source = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        let long = "x".repeat(MAX_DOOR_TEXT_CHARS + 25);
        let mut mail = message("g1", "Teacher", "2026-11-13T14:03:00+01:00", true);
        mail.body = Some(long);
        ws.upsert_messages(&source.id, &[mail]).unwrap();

        let app = mail_app();
        let out = call(&mut ws, &app, "list_mail", json!({})).unwrap();
        let item = &out.value[0];
        assert_eq!(
            item["body"].as_str().unwrap().chars().count(),
            MAX_DOOR_TEXT_CHARS
        );
        assert_eq!(item["body_truncated"], true);
    }

    #[test]
    fn bad_arguments_are_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = mail_app();
        for input in [
            json!({"unread_only": "yes"}),
            json!({"limit": "many"}),
            json!({"source": "  "}),
        ] {
            let error = call(&mut ws, &app, "list_mail", input).unwrap_err();
            assert_eq!(error.code, DoorErrorCode::InvalidInput);
        }
    }

    #[test]
    fn a_calendar_only_app_cannot_reach_mail() {
        let tool = crate::door::registry::find("list_mail").unwrap();
        assert_eq!(tool.scope, MAIL_READ);
        assert_eq!(tool.section, Section::Mail);
        assert!(!tool.writes);
        let calendar_only = AppScopes {
            sections: BTreeSet::from([crate::door::scopes::CALENDAR_READ.to_owned()]),
            ..Default::default()
        };
        assert!(!crate::door::registry::scope_allows(&tool, &calendar_only));
        assert!(crate::door::registry::scope_allows(
            &tool,
            &mail_app().scopes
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
            sections: BTreeSet::from([MAIL_READ.to_owned()]),
            ..Default::default()
        };
        let (app, token) =
            crate::door::apps::create(ws.store().conn(), "Mail", scopes, false, 1).unwrap();

        let error = crate::door::respond(&mut ws, &life_token, "list_mail", json!({})).unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Forbidden);

        let out = crate::door::respond(&mut ws, &token, "list_mail", json!({})).unwrap();
        assert_eq!(out.item_count, 3);
        let entries = crate::door::log::for_app(ws.store().conn(), app.id, 10).unwrap();
        assert_eq!(entries[0].name, "list_mail");
        assert_eq!(entries[0].result_code, "ok");
        assert_eq!(entries[0].item_count, 3, "the log counts what came back");
    }
}
