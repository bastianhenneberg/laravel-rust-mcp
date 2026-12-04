use std::collections::HashMap;
use std::sync::Arc;

use laravel::axum::http::request::Parts;
use laravel::db;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::InvalidInput;
use rmcp::model::{
    CallToolResult, ContentBlock, DiscoverResult, ErrorCode, ErrorData, Implementation, InitializeResult,
    ListToolsResult, ProtocolVersion, ServerCapabilities, Tool as ListedTool, ToolAnnotations, ToolsCapability,
};
use serde_json::{Map, Value};

use crate::area::{Areas, McpHolder};
use crate::audit::{self, Outcome, SecretFields};
use crate::settings::{AreaState, McpSettings};
use crate::token::{Client, McpToken};
use crate::tool::{McpRequest, Tool, Tools};

/// The versions that carry their version in every request, in order of preference.
const STATELESS: [ProtocolVersion; 1] = [ProtocolVersion::V_2026_07_28];
/// The versions that begin with `initialize`, newest first.
const INITIALIZED: [ProtocolVersion; 2] = [ProtocolVersion::V_2025_11_25, ProtocolVersion::V_2025_06_18];
const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_META: &str = "io.modelcontextprotocol/clientInfo";

/// Answers every MCP request at the route [`routes`](crate::routes) gives it.
pub(crate) async fn serve<U: McpHolder + 'static>(parts: Parts, request: Request) -> laravel::Result<Response> {
    // Switched off, the endpoint is as missing as any unknown path, before it says anything about a token...
    let settings = McpSettings::current().await?;
    if !settings.enabled {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    if !same_origin(&request) {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }

    let Some((token, user)) = authenticate::<U>(&request).await? else {
        return Ok(unauthenticated());
    };
    let holder = format!("{}:{}", user.holder_kind(), user.mcp_holder_id());
    rate_limit::attempt(&format!("mcp:{holder}:minute"), Limit::per_minute(120)).await??;
    rate_limit::attempt(&format!("mcp:{holder}:hour"), Limit::per_hour(3_000)).await??;
    let message = serde_json::from_slice::<Value>(request.content().map_or(&[][..], |body| body.as_ref())).ok();
    token.mark_used(client(&request, message.as_ref())).await?;

    let session = Session {
        user,
        settings,
        tools: Tools::clone(&*laravel::resolve::<Tools<U>>().await?),
        areas: Areas::clone(&*laravel::resolve::<Areas>().await?),
        secrets: SecretFields::clone(&*laravel::resolve::<SecretFields>().await?),
        request: McpRequest::new(parts, token),
    };

    Ok(session.user.speaking(session.respond(&request, message)).await)
}

struct Session<U: McpHolder + 'static> {
    user: U,
    settings: McpSettings,
    tools: Tools<U>,
    areas: Areas,
    secrets: SecretFields,
    request: McpRequest,
}

impl<U: McpHolder + 'static> Session<U> {
    async fn respond(&self, request: &Request, message: Option<Value>) -> Response {
        let Some(message) = message else {
            return error(
                None,
                &Value::Null,
                &ErrorData::new(ErrorCode::PARSE_ERROR, "Parse error", None),
            );
        };
        let Some(message) = message.as_object() else {
            // Batches are gone from the protocol since 2025-06-18...
            return error(None, &Value::Null, &invalid_request());
        };
        let Some(id) = message.get("id").cloned() else {
            return StatusCode::ACCEPTED.into_response();
        };
        // A request's id is text or a number, never null...
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return error(None, &Value::Null, &invalid_request());
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return error(None, &id, &invalid_request());
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);

        let version = match params.pointer(&format!("/_meta/{}", VERSION_META.replace('/', "~1"))) {
            Some(asked) => {
                let Some(version) = STATELESS
                    .into_iter()
                    .find(|version| Some(version.as_str()) == asked.as_str())
                else {
                    return error(Some(&STATELESS[0]), &id, &unsupported_version());
                };
                if !headers_match(request, method, &params) {
                    let mismatch = ErrorData::new(ErrorCode::HEADER_MISMATCH, "Header mismatch", None);
                    return error(Some(&version), &id, &mismatch);
                }
                Some(version)
            }
            None => None,
        };

        let answer = match method {
            "initialize" => Ok(initialize(&params)),
            "server/discover" => Ok(to_value(
                &DiscoverResult::new(STATELESS.into_iter().chain(INITIALIZED).collect(), capabilities())
                    .with_server_info(implementation()),
            )),
            "ping" => Ok(Value::Object(Map::new())),
            "tools/list" => self
                .list()
                .await
                .map(|tools| to_value(&ListToolsResult::with_all_items(tools))),
            "tools/call" => self.call(&params).await,
            _ => Err(ErrorData::new(ErrorCode::METHOD_NOT_FOUND, "Method not found", None)),
        };

        match answer {
            Ok(result) => success(version.is_some(), &id, result),
            Err(data) => error(version.as_ref(), &id, &data),
        }
    }

    /// The tools this token may use: within its areas, which its user still reaches and which are switched on, and
    /// only reading when it or the area may only read.
    async fn usable(&self) -> Result<Vec<Arc<dyn Tool<U>>>, ErrorData> {
        let mut reached = HashMap::new();
        for area in self.areas.iter() {
            let state = self.settings.area(area);
            if state != AreaState::Off
                && self.request.token().reaches(area)
                && self.user.reaches(area).await.map_err(internal)?
            {
                reached.insert(
                    area.name,
                    state == AreaState::ReadOnly || self.request.token().read_only,
                );
            }
        }

        Ok(self
            .tools
            .iter()
            .filter(|tool| {
                reached
                    .get(tool.area().name)
                    .is_some_and(|&reading_only| !(tool.writes() && reading_only))
            })
            .cloned()
            .collect())
    }

    async fn list(&self) -> Result<Vec<ListedTool>, ErrorData> {
        Ok(self
            .usable()
            .await?
            .iter()
            .map(|tool| {
                let schema = match tool.input_schema() {
                    Value::Object(schema) => schema,
                    _ => Map::new(),
                };
                ListedTool::new(tool.name(), tool.description(&self.user), schema).with_annotations(
                    ToolAnnotations::new()
                        .read_only(!tool.writes())
                        .destructive(tool.writes())
                        .open_world(false),
                )
            })
            .collect())
    }

    async fn call(&self, params: &Value) -> Result<Value, ErrorData> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
        // A tool this token may not use answers like one that doesn't exist...
        let Some(tool) = self.usable().await?.into_iter().find(|tool| tool.name() == name) else {
            return Err(ErrorData::invalid_params(format!("Unknown tool: {name}"), None));
        };

        if !tool.writes() {
            return Ok(self.answer(tool.call(&self.user, arguments, &self.request).await).0);
        }

        let logged = audit::loggable(&tool.input_schema(), &arguments, &self.secrets);
        // The action and its entry in the log are written together, or neither is...
        let done = db::transaction(async |_| {
            let value = tool.call(&self.user, arguments.clone(), &self.request).await?;
            audit::record(&self.user, self.request.token(), name, &logged, Outcome::Done).await?;
            Ok(value)
        })
        .await;
        let failed = done.is_err();
        let (result, outcome) = self.answer(done);
        if failed {
            audit::record(&self.user, self.request.token(), name, &logged, outcome)
                .await
                .map_err(internal)?;
        }

        Ok(result)
    }

    /// The client's answer to a tool's result, and how the call ended.
    fn answer(&self, done: laravel::Result<Value>) -> (Value, Outcome) {
        let error = match done {
            Ok(value) => return (to_value(&called(value)), Outcome::Done),
            Err(error) => error,
        };

        if let Some(errors) = error.downcast_ref::<InvalidInput>() {
            let errors = self.user.translate_errors(errors.clone());
            let text = errors
                .errors()
                .iter()
                .flat_map(|(field, messages)| messages.iter().map(move |message| format!("{field}: {message}")))
                .collect::<Vec<_>>()
                .join("\n");
            let mut result = CallToolResult::error(vec![ContentBlock::text(text)]);
            result.structured_content = Some(serde_json::json!({ "errors": errors.errors() }));
            return (to_value(&result), Outcome::Invalid);
        }

        let (key, english, outcome) = match error.status().as_u16() {
            404 => ("mcp.not_found", "Not found.", Outcome::Denied),
            403 => ("mcp.forbidden", "You may not do that.", Outcome::Denied),
            429 => (
                "mcp.too_many_attempts",
                "Too many attempts. Try again in a moment.",
                Outcome::Denied,
            ),
            _ => {
                laravel::report(error);
                ("mcp.failed", "Something went wrong.", Outcome::Failed)
            }
        };
        let text = self.user.translate(key, english);

        (
            to_value(&CallToolResult::error(vec![ContentBlock::text(text)])),
            outcome,
        )
    }
}

/// Who sends the request: the client named in `initialize`, or since 2026-07-28 in every request's `_meta`, else
/// its `User-Agent`.
fn client<'a>(request: &'a Request, message: Option<&'a Value>) -> Client<'a> {
    let params = message.and_then(|message| message.get("params"));
    let introduced = params
        .and_then(|params| params.get("clientInfo"))
        .or_else(|| params.and_then(|params| params.get("_meta")?.get(CLIENT_META)));
    let named = introduced.and_then(|info| info.get("name")?.as_str());

    match (named, introduced.and_then(|info| info.get("version")?.as_str())) {
        (Some(name), Some(version)) => Client::Introduced(format!("{name} {version}")),
        (Some(name), None) => Client::Introduced(name.to_owned()),
        (None, _) => request.header("user-agent").map_or(Client::Unknown, Client::Agent),
    }
}

/// The token the request carries and its user, while both may still use MCP.
async fn authenticate<U: McpHolder>(request: &Request) -> laravel::Result<Option<(McpToken, U)>> {
    let token = match request.bearer_token() {
        Some(plain) => McpToken::presented(plain).await?,
        None => None,
    };
    let user = match &token {
        // A holder deleted without its tokens is no holder, and the token as wrong as a guess...
        Some(token) => U::mcp_holder(&token.holder_type, token.holder_id).await?,
        None => None,
    };
    if let (Some(token), Some(user)) = (token, user)
        && user.may_use_mcp().await?
    {
        return Ok(Some((token, user)));
    }

    // Only failures count, per address: the limit slows guessing down, which a secret of 40 random characters
    // resists anyway, and costs a working client nothing. Each guess still costs the lookup of its token...
    rate_limit::attempt(&format!("mcp-auth:{}", request.ip()), Limit::per_minute(30)).await??;

    Ok(None)
}

fn unauthenticated() -> Response {
    StatusCode::UNAUTHORIZED
        .into_response()
        .with_header("www-authenticate", r#"Bearer realm="mcp""#)
}

/// Whether a browser's request comes from the application's own pages; clients other than browsers send no origin.
fn same_origin(request: &Request) -> bool {
    request
        .header("origin")
        .is_none_or(|origin| origin == laravel::url::to("/").trim_end_matches('/'))
}

/// Whether the `Mcp-Method` and `Mcp-Name` headers, when sent, say what the body says.
fn headers_match(request: &Request, method: &str, params: &Value) -> bool {
    let named = params.get("name").and_then(Value::as_str);
    request.header("mcp-method").is_none_or(|header| header == method)
        && (method != "tools/call" || request.header("mcp-name").is_none_or(|header| Some(header) == named))
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = INITIALIZED
        .into_iter()
        .find(|version| Some(version.as_str()) == asked)
        .unwrap_or(ProtocolVersion::LATEST_WITH_INITIALIZE);

    to_value(
        &InitializeResult::new(capabilities())
            .with_protocol_version(version)
            .with_server_info(implementation()),
    )
}

fn capabilities() -> ServerCapabilities {
    let mut capabilities = ServerCapabilities::default();
    capabilities.tools = Some(ToolsCapability::default());
    capabilities
}

fn implementation() -> Implementation {
    Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
}

fn called(value: Value) -> CallToolResult {
    let text = value.to_string();
    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    if value.is_object() {
        result.structured_content = Some(value);
    }
    result
}

fn success(stateless: bool, id: &Value, mut result: Value) -> Response {
    // Only the newest version knows this field...
    if !stateless && let Some(result) = result.as_object_mut() {
        result.remove("resultType");
    }

    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn error(stateless: Option<&ProtocolVersion>, id: &Value, data: &ErrorData) -> Response {
    let status = match data.code {
        ErrorCode::PARSE_ERROR | ErrorCode::INVALID_REQUEST => StatusCode::BAD_REQUEST,
        ErrorCode::UNSUPPORTED_PROTOCOL_VERSION | ErrorCode::HEADER_MISMATCH if stateless.is_some() => {
            StatusCode::BAD_REQUEST
        }
        ErrorCode::METHOD_NOT_FOUND if stateless.is_some() => StatusCode::NOT_FOUND,
        _ => StatusCode::OK,
    };

    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": data }))
        .into_response()
        .with_status(status)
}

fn invalid_request() -> ErrorData {
    ErrorData::new(ErrorCode::INVALID_REQUEST, "Invalid request", None)
}

fn unsupported_version() -> ErrorData {
    let supported: Vec<&str> = STATELESS
        .iter()
        .chain(&INITIALIZED)
        .map(ProtocolVersion::as_str)
        .collect();
    ErrorData::new(
        ErrorCode::UNSUPPORTED_PROTOCOL_VERSION,
        "Unsupported protocol version",
        Some(serde_json::json!({ "supported": supported })),
    )
}

fn internal(error: laravel::Error) -> ErrorData {
    laravel::report(error);
    ErrorData::internal_error("Internal error", None)
}

fn to_value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}
