//! The tool registry: one list that both the MCP helper and the HTTP API are
//! generated from.
//!
//! A [`Tool`] is a name, a description, a JSON Schema for its input, the scope
//! it needs, the section of Horus it reads, whether it writes, and a handler.
//! Neither transport holds tool-specific code: MCP turns the registry into
//! `tools/list` and `tools/call`; HTTP turns it into `GET /v1/tools`, `POST
//! /v1/tools/<name>` and the friendly `GET /v1/...` routes declared in
//! [`routes`].
//!
//! # Adding a tool from another part of Horus
//!
//! 1. Add `door/<part>.rs` with its tools and one `pub fn tools() ->
//!    Vec<Tool>`, plus `pub fn routes() -> Vec<HttpRoute>` if it wants friendly
//!    HTTP routes.
//! 2. Add one registration line in [`tools`] and, if it has routes, one in
//!    [`routes`].
//!
//! Nothing else changes: both transports pick the new tools up, and the
//! per-request pipeline (token, lock, scope, Private filter, log) wraps them
//! without the tool knowing.

use serde_json::{json, Value};
use uuid::Uuid;

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::scopes::AppScopes;

/// Which part of Horus a tool reads. Named so the log and a future settings
/// screen can group requests by section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Life,
    Collections,
    Semantic,
    /// Projects need no unlocked vault, so these tools answer while locked.
    Projects,
    /// Documents: names and extracted text, never the original bytes.
    Documents,
    /// Calendar: events from the connector sources, minus hidden ones.
    Calendar,
    /// Mail: connector messages, minus hidden ones and never notifications.
    Mail,
}

impl Section {
    pub fn as_str(self) -> &'static str {
        match self {
            Section::Life => "life",
            Section::Collections => "collections",
            Section::Semantic => "semantic",
            Section::Projects => "projects",
            Section::Documents => "documents",
            Section::Calendar => "calendar",
            Section::Mail => "mail",
        }
    }

    /// Whether a tool of this section answers while the vault is locked.
    pub fn answers_locked(self) -> bool {
        matches!(self, Section::Projects)
    }
}

/// What one call returned, before the access log turns it into a count.
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub value: Value,
    /// How many items the result holds, for the log.
    pub item_count: usize,
}

impl ToolOutput {
    pub fn new(value: Value) -> Self {
        let item_count = match &value {
            Value::Array(items) => items.len(),
            _ => 1,
        };
        Self { value, item_count }
    }

    pub fn empty(value: Value) -> Self {
        Self {
            value,
            item_count: 0,
        }
    }

    /// A result whose item count is not the array length, e.g. a page of
    /// changes wrapped in an object.
    pub fn counted(value: Value, item_count: usize) -> Self {
        Self { value, item_count }
    }
}

/// The handler signature every Life, collection and semantic tool implements.
/// It receives the authenticated request context (app, scopes, visibility,
/// unlocked workspace) and its input.
pub type VaultHandler = fn(&DoorContext, Value) -> DoorResult<ToolOutput>;

/// The handler signature every Projects tool implements. It needs no vault,
/// only the plain project store, which is why it answers while locked.
pub type ProjectsHandler =
    fn(&mut super::projects::ProjectContext, Value) -> DoorResult<ToolOutput>;

/// The two handler shapes a tool can have.
#[derive(Clone, Copy)]
pub enum Handler {
    Vault(VaultHandler),
    Projects(ProjectsHandler),
}

/// One friendly HTTP route under `/v1`, so `curl /v1/search?q=…` works without
/// knowing the tool-call shape. The transport builds the tool's input from the
/// path captures and query string using the mapping declared here; it has no
/// knowledge of any particular tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpRoute {
    pub method: HttpMethod,
    /// The template under `/v1`, e.g. `/pages/{id}/links`.
    pub path: &'static str,
    /// The tool this route calls.
    pub tool: &'static str,
    /// Query-string keys accepted with another name as the tool's input key.
    /// A query key that is already the tool's input name needs no entry.
    pub query_aliases: &'static [(&'static str, &'static str)],
}

impl HttpRoute {
    /// The template's `{name}` captures, which map to input keys of that name.
    pub fn path_params(&self) -> Vec<&'static str> {
        let mut params = Vec::new();
        let mut rest = self.path;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            params.push(&after[..close]);
            rest = &after[close + 1..];
        }
        params
    }

    /// How many path segments the template has.
    pub fn segments(&self) -> Vec<&'static str> {
        self.path.split('/').filter(|s| !s.is_empty()).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
        }
    }
}

/// One tool: its contract with the client and its handler.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// A JSON Schema object describing the tool's arguments.
    pub input_schema: fn() -> Value,
    /// The scope an app must hold to call this.
    pub scope: &'static str,
    pub section: Section,
    /// True when calling it changes the vault. Nothing writes yet; the flag
    /// exists so a later part and the HTTP layer can tell them apart.
    pub writes: bool,
    pub handler: Handler,
}

impl Tool {
    pub fn input(&self) -> Value {
        (self.input_schema)()
    }

    pub fn to_mcp_json(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input(),
            "annotations": {
                "readOnlyHint": !self.writes,
            },
        })
    }
}

/// Every tool the door serves, in the order a client sees them.
///
/// Registering a part's tools is one line. Life tools live in
/// [`super::life`]; later parts add their own module and their own line here.
pub fn tools() -> Vec<Tool> {
    let mut all = Vec::new();
    all.extend(super::life::tools());
    all.extend(super::inbox::tools());
    all.extend(super::collections::tools());
    all.extend(super::semantic::tools());
    all.extend(super::projects::tools());
    all.extend(super::documents::tools());
    all.extend(super::calendar::tools());
    all.extend(super::mail::tools());
    all
}

/// The friendly `/v1/...` routes, from every part that declares any.
pub fn routes() -> Vec<HttpRoute> {
    let mut all = Vec::new();
    all.extend(super::life::routes());
    all.extend(super::inbox::routes());
    all.extend(super::collections::routes());
    all.extend(super::semantic::routes());
    all.extend(super::projects::routes());
    all.extend(super::documents::routes());
    all.extend(super::calendar::routes());
    all.extend(super::mail::routes());
    all
}

/// Look a tool up by name.
pub fn find(name: &str) -> Option<Tool> {
    tools().into_iter().find(|tool| tool.name == name)
}

/// Every tool's public contract, ready for `tools/list` or `GET /v1/tools`.
pub fn describe() -> Vec<Value> {
    tools().iter().map(Tool::to_mcp_json).collect()
}

/// Whether an app may call this tool, before the vault is unlocked.
pub fn scope_allows(tool: &Tool, scopes: &AppScopes) -> bool {
    scopes.allows(tool.scope)
}

/// The id of a page argument, as handlers need it. Shared so the error message
/// is the same everywhere.
pub fn page_argument(input: &Value, key: &str) -> DoorResult<Uuid> {
    let raw = input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input(format!("`{key}` is required")))?;
    Uuid::parse_str(raw).map_err(|_| DoorError::invalid_input(format!("`{key}` is not a page id")))
}

/// A required string argument.
pub fn string_argument<'a>(input: &'a Value, key: &str) -> DoorResult<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input(format!("`{key}` is required")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_the_door_can_reach_keys() {
        // Keys are not pages and have no door (decision 0005). This walks the
        // whole registry — every tool, every friendly route and every scope —
        // so a later tool cannot quietly expose the `keys` table.
        //
        // Descriptions are prose ("sort keys, first wins" is about a sort
        // option, not the section), so they are checked only for the words
        // that would name a secret or a key row.
        let forbidden_description = ["password", "passwd", "secret", "key id", "reveal"];
        for tool in tools() {
            let name = tool.name.to_lowercase();
            assert!(
                !name.contains("key") && !name.contains("password") && !name.contains("secret"),
                "tool {} names Keys",
                tool.name
            );
            let description = tool.description.to_lowercase();
            for word in forbidden_description {
                assert!(
                    !description.contains(word),
                    "tool {} mentions {word:?}",
                    tool.name
                );
            }
            let schema = tool.input();
            for property in schema["properties"].as_object().unwrap().keys() {
                assert!(
                    !matches!(
                        property.as_str(),
                        "key" | "keys" | "key_id" | "secret" | "password"
                    ),
                    "tool {} takes a Keys argument {property}",
                    tool.name
                );
            }
            assert!(
                !schema.to_string().to_lowercase().contains("key_id"),
                "tool {} takes a key id",
                tool.name
            );
        }

        for route in routes() {
            for segment in route.segments() {
                assert!(
                    !matches!(segment, "key" | "keys" | "password" | "secret"),
                    "route {} reaches Keys",
                    route.path
                );
            }
            assert!(
                !route.tool.to_lowercase().contains("key"),
                "route {} calls a Keys tool",
                route.path
            );
        }

        for scope in super::super::scopes::KNOWN_SCOPES {
            let scope = scope.to_lowercase();
            assert!(
                !scope.contains("key") && !scope.contains("secret"),
                "scope {scope} opens Keys"
            );
        }

        // There is no Keys section and no Keys handler shape: every registered
        // tool belongs to one of the sections that may answer apps.
        let sections: std::collections::BTreeSet<&str> =
            tools().iter().map(|tool| tool.section.as_str()).collect();
        assert_eq!(
            sections,
            std::collections::BTreeSet::from([
                "life",
                "collections",
                "semantic",
                "projects",
                "documents",
                "calendar",
                "mail"
            ])
        );
        let rendered = serde_json::to_string(&describe()).unwrap().to_lowercase();
        for word in ["password", "secret", "key_id", "keys\""] {
            assert!(!rendered.contains(word), "the tool list mentions {word:?}");
        }
    }

    #[test]
    fn every_tool_is_well_formed_and_unique() {
        let all = tools();
        assert!(!all.is_empty());
        let mut names = std::collections::HashSet::new();
        for tool in &all {
            assert!(names.insert(tool.name), "duplicate tool {}", tool.name);
            assert!(!tool.description.is_empty());
            let schema = tool.input();
            assert_eq!(
                schema.get("type").and_then(Value::as_str),
                Some("object"),
                "{} must declare an object schema",
                tool.name
            );
            assert!(schema.get("properties").is_some(), "{}", tool.name);
            assert!(super::super::scopes::KNOWN_SCOPES.contains(&tool.scope));
        }
    }

    #[test]
    fn every_route_names_a_registered_tool_and_a_unique_signature() {
        let mut signatures = std::collections::HashSet::new();
        for route in routes() {
            let tool = find(route.tool).unwrap_or_else(|| {
                panic!(
                    "route {} names {} which is not registered",
                    route.path, route.tool
                )
            });
            let signature = format!("{} {}", route.method.as_str(), route.path);
            assert!(
                signatures.insert(signature.clone()),
                "duplicate route {signature}"
            );
            // Every `{name}` capture must be an input the tool accepts.
            let schema = tool.input();
            for param in route.path_params() {
                assert!(
                    schema["properties"].get(param).is_some(),
                    "{} captures {{{param}}} but {} has no such input",
                    route.path,
                    route.tool
                );
            }
            // Every alias target must be an input the tool accepts.
            for (_, target) in route.query_aliases {
                assert!(
                    schema["properties"].get(*target).is_some(),
                    "{} aliases to `{target}` but {} has no such input",
                    route.path,
                    route.tool
                );
            }
        }
    }

    #[test]
    fn the_mcp_description_has_the_shape_clients_expect() {
        let described = describe();
        let search = described
            .iter()
            .find(|tool| tool["name"] == "search")
            .expect("search is registered");
        assert!(search["description"].is_string());
        assert_eq!(search["inputSchema"]["type"], "object");
        assert_eq!(search["annotations"]["readOnlyHint"], true);
    }

    #[test]
    fn route_templates_expose_their_captures() {
        let route = HttpRoute {
            method: HttpMethod::Get,
            path: "/pages/{id}/links",
            tool: "page_links",
            query_aliases: &[],
        };
        assert_eq!(route.path_params(), ["id"]);
        assert_eq!(route.segments(), ["pages", "{id}", "links"]);
    }

    #[test]
    fn a_missing_or_malformed_page_id_is_invalid_input() {
        let error = page_argument(&json!({}), "id").unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::InvalidInput);
        let error = page_argument(&json!({ "id": "nope" }), "id").unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::InvalidInput);
        let id = Uuid::now_v7();
        assert_eq!(
            page_argument(&json!({ "id": id.to_string() }), "id").unwrap(),
            id
        );
    }
}
