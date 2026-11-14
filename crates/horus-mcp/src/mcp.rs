//! The MCP server half of `horus-mcp`: MCP over stdio on one side, the local
//! socket on the other.
//!
//! Both `tools/list` and `tools/call` are forwarded to the running Horus, so
//! this process holds no vault data and no tool-specific code. The tool list
//! comes from the same registry the app and the HTTP API use; the arguments go
//! through untouched.
//!
//! Tool errors are returned as `CallToolResult::error`, not as protocol errors:
//! MCP clients hide protocol errors behind "internal error", while the model can
//! read and pass on a tool-level error. So "Horus is locked" reaches the person
//! who asked the question.

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use crate::client::DoorClient;

/// The server an MCP client launches.
pub struct HorusMcp {
    client: DoorClient,
}

impl HorusMcp {
    pub fn new(client: DoorClient) -> Self {
        Self { client }
    }
}

impl ServerHandler for HorusMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("horus", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Horus is the user's local, encrypted life database. \
                 Use `search` to find notes, `list_pages` to walk the tree, \
                 `page_links` for a page's links and tags. \
                 Horus must be running and unlocked: if a call says it is locked, \
                 ask the user to unlock Horus and try again.",
            )
    }

    /// The tool list comes from the running Horus, so it grows as Horus does
    /// without this binary changing.
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        match self.client.tools_list() {
            Ok(value) => Ok(ListToolsResult::with_all_items(parse_tools(value))),
            Err(error) => Err(McpError::internal_error(error.message(), None)),
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let input = request
            .arguments
            .map(serde_json::Value::Object)
            .unwrap_or_else(|| serde_json::json!({}));
        match self.client.call(&request.name, input) {
            Ok(value) => Ok(CallToolResponse::Complete(result_ok(value))),
            // A tool-level error the model can read and relay.
            Err(error) => Ok(CallToolResponse::Complete(result_error(format!(
                "{} ({})",
                error.message(),
                error.code()
            )))),
        }
    }
}

/// The tools in the JSON the socket returned. A malformed entry is skipped
/// rather than failing the whole list, so one bad tool cannot hide the rest.
fn parse_tools(value: serde_json::Value) -> Vec<Tool> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_owned();
            let description = item
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_owned();
            let schema = item
                .get("inputSchema")
                .and_then(|s| s.as_object())
                .cloned()
                .unwrap_or_else(|| {
                    let mut object = serde_json::Map::new();
                    object.insert("type".to_owned(), serde_json::json!("object"));
                    object
                });
            let mut tool = Tool::new(name, description, schema);
            tool.annotations = Some(
                rmcp::model::ToolAnnotations::new().read_only(
                    item.get("annotations")
                        .and_then(|a| a.get("readOnlyHint"))
                        .and_then(|r| r.as_bool())
                        .unwrap_or(true),
                ),
            );
            Some(tool)
        })
        .collect()
}

/// A successful result: the JSON as text, and as structured content, so a
/// client that understands either shape can use it.
fn result_ok(value: serde_json::Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    result.structured_content = Some(value);
    result
}

fn result_error(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_tool_becomes_an_mcp_tool() {
        let value = serde_json::json!([{
            "name": "search",
            "description": "Search Life",
            "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}},
            "annotations": {"readOnlyHint": true}
        }]);
        let tools = parse_tools(value);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "search");
        assert_eq!(tools[0].description.as_deref(), Some("Search Life"));
        assert_eq!(tools[0].input_schema["type"], "object");
    }

    #[test]
    fn a_malformed_tool_is_skipped_not_fatal() {
        let value = serde_json::json!([
            {"description": "no name"},
            {"name": "search", "description": "ok", "inputSchema": {"type": "object"}}
        ]);
        let tools = parse_tools(value);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "search");
    }

    #[test]
    fn results_carry_text_and_structured_content() {
        let result = result_ok(serde_json::json!([{"id": "a"}]));
        assert_eq!(result.is_error, Some(false));
        assert!(result.content[0]
            .as_text()
            .unwrap()
            .text
            .contains("\"id\": \"a\""));
        assert_eq!(result.structured_content.unwrap()[0]["id"], "a");
    }

    #[test]
    fn a_locked_answer_is_a_readable_error_result() {
        let result = result_error("Horus is locked. Unlock Horus, then try again. (locked)".into());
        assert_eq!(result.is_error, Some(true));
        let text = result.content[0].as_text().unwrap().text.clone();
        assert!(text.contains("Horus is locked"), "{text}");
        assert!(text.contains("locked"), "{text}");
    }
}
