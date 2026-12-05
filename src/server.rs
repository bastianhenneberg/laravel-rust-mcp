use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::axum::body::Body;
use laravel::axum::http::HeaderMap;
use laravel::axum::http::header::AUTHORIZATION;
use laravel::axum::http::request::Parts;
use laravel::cache;
use laravel::context::Context;
use laravel::db;
use laravel::feature;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::task;
use laravel::validation::InvalidInput;
use laravel_cache::rate_limit::Bucket;
use rmcp::model::{
    CacheScope, CallToolResult, ContentBlock, DiscoverResult, ErrorCode, ErrorData, Implementation, InitializeResult,
    ListToolsResult, ProtocolVersion, ServerCapabilities, Tool as ListedTool, ToolAnnotations, ToolsCapability,
};
use serde_json::{Map, Value};

use crate::area::{Areas, McpHolder};
use crate::audit::{self, Outcome, SecretFields};
use crate::settings::{self, AreaState, McpSettings};
use crate::token::{Client, McpToken};
use crate::tool::{McpRequest, Tool, Tools};

/// The versions that carry their version in every request, in order of preference.
const STATELESS: [ProtocolVersion; 1] = [ProtocolVersion::V_2026_07_28];
/// The versions that begin with `initialize`, newest first.
const INITIALIZED: [ProtocolVersion; 2] = [ProtocolVersion::V_2025_11_25, ProtocolVersion::V_2025_06_18];
const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_META: &str = "io.modelcontextprotocol/clientInfo";
const CAPABILITIES_META: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_META: &str = "io.modelcontextprotocol/serverInfo";
/// Failed tokens an address may send in a minute: no secret of 40 random characters is guessed at that pace.
const FAILED_ATTEMPTS: u32 = 30;

/// Answers every MCP request at the route [`routes`](crate::routes) gives it.
pub(crate) async fn serve<U: McpHolder + 'static>(
    parts: Parts,
    read: Result<Request, laravel::Error>,
) -> laravel::Result<Response> {
    // A body that isn't JSON is the protocol's parse error, which the framework would answer in its own words...
    let (request, message) = match read {
        Ok(request) => {
            let message = serde_json::from_slice::<Value>(request.content().map_or(&[][..], |body| body.as_ref())).ok();
            (request, message)
        }
        Err(error) if error.status() == StatusCode::BAD_REQUEST => (
            Request::from_http(laravel::axum::http::Request::from_parts(parts.clone(), Body::empty())),
            None,
        ),
        Err(error) => return Err(error),
    };
    if !same_origin(request.headers(), laravel::url::to("/").trim_end_matches('/')) {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }

    let Some((token, user)) = authenticate::<U>(&request).await? else {
        return Ok(unauthenticated());
    };
    let holder = format!("{}:{}", user.holder_kind(), user.mcp_holder_id());
    rate_limit::attempt(&format!("mcp:{holder}"), Limit::per_minute(50)).await??;
    token.mark_used(client(&request, message.as_ref())).await?;
    // Only for a real token: one query reads every switch, the areas' among them, and stores the defaults of those
    // never set. A request without a token reads the endpoint's own switch alone...
    // ...and switches nobody can read close their areas below, rather than failing the request...
    if let Err(error) = feature::all().await
        && !settings::is_unreadable(&error)
    {
        return Err(error);
    }
    let settings = McpSettings::current().await?;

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
                StatusCode::BAD_REQUEST,
                &Value::Null,
                &ErrorData::new(ErrorCode::PARSE_ERROR, "Parse error", None),
            );
        };
        let Some(message) = message.as_object() else {
            // Batches are gone from the protocol since 2025-06-18...
            return error(StatusCode::BAD_REQUEST, &Value::Null, &invalid_request());
        };
        let Some(id) = message.get("id").cloned() else {
            return StatusCode::ACCEPTED.into_response();
        };
        // A request's id is text or a number, never null...
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return error(StatusCode::BAD_REQUEST, &Value::Null, &invalid_request());
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return error(StatusCode::BAD_REQUEST, &id, &invalid_request());
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);

        let stateless = match is_stateless(request, method, &params) {
            Ok(stateless) => stateless,
            Err(refused) => return error(StatusCode::BAD_REQUEST, &id, &refused),
        };

        let answer = match method {
            "initialize" => Ok(initialize(&params)),
            "server/discover" => Ok(to_value(&DiscoverResult::new(
                STATELESS.into_iter().chain(INITIALIZED).collect(),
                capabilities(),
            ))),
            "ping" => Ok(Value::Object(Map::new())),
            "tools/list" => self.list().await.map(|tools| to_value(&listed(tools, stateless))),
            "tools/call" => self.call(&params).await,
            _ => Err(ErrorData::new(ErrorCode::METHOD_NOT_FOUND, "Method not found", None)),
        };

        match answer {
            Ok(result) => success(stateless, &id, result),
            Err(data) if stateless && data.code == ErrorCode::METHOD_NOT_FOUND => {
                error(StatusCode::NOT_FOUND, &id, &data)
            }
            Err(data) => error(StatusCode::OK, &id, &data),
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
                    .is_some_and(|&reading_only| !(tool.effect().writes() && reading_only))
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
                let effect = tool.effect();
                ListedTool::new(tool.name(), tool.description(&self.user), schema).with_annotations(
                    ToolAnnotations::new()
                        .read_only(!effect.writes())
                        .destructive(effect.is_destructive())
                        .idempotent(effect.is_idempotent())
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

        if !tool.effect().writes() {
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
            404 => ("mcp-access.not_found", "Not found.", Outcome::Denied),
            403 => ("mcp-access.forbidden", "You may not do that.", Outcome::Denied),
            429 => (
                "mcp-access.too_many_attempts",
                "Too many attempts. Try again in a moment.",
                Outcome::Denied,
            ),
            _ => {
                laravel::report(error);
                ("mcp-access.failed", "Something went wrong.", Outcome::Failed)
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
///
/// # Errors
///
/// `429` with `Retry-After` after too many failed attempts from the request's address, or while as many of its tokens
/// as the [`LookupLimit`] are looked up; or when the token or its holder can't be read.
async fn authenticate<U: McpHolder>(request: &Request) -> laravel::Result<Option<(McpToken, U)>> {
    let Some(plain) = sole_bearer_token(request) else {
        return Ok(None);
    };

    // Failures count on their own, so over their limit nothing is looked up. A place among the lookups running at once
    // keeps guesses that arrive together from all being looked up before the first one fails...
    let address = request.ip();
    let failures = format!("mcp-auth:{address}");
    let failure_limit = Limit::per_minute(FAILED_ATTEMPTS);
    rate_limit::check(&failures, failure_limit).await??;
    let place = LookupPlace::take(&format!("mcp-auth-lookups:{address}")).await?;

    let found = working::<U>(plain).await?;
    if found.is_some() {
        place.give_back().await;
    } else {
        place.keep();
        // Every failure counts, also past the limit: guesses that slipped in together make the address wait longer, so
        // that over time no more than the limit are looked up...
        if let Err(error) = rate_limit::hit(&failures, failure_limit).await {
            return Err(crowded(error, &failures).await);
        }
    }

    Ok(found)
}

/// `429` for a count that kept changing under this request, as many others from the address changed it at once; the
/// error of a cache that doesn't answer stays an error.
async fn crowded(error: laravel::Error, key: &str) -> laravel::Error {
    if cache::has(key).await.is_ok() {
        laravel::abort(429).with_header("retry-after", "1")
    } else {
        error
    }
}

async fn working<U: McpHolder>(plain: &str) -> laravel::Result<Option<(McpToken, U)>> {
    if let Some(token) = McpToken::presented(plain).await?
        // A holder deleted without its tokens is no holder, and the token as wrong as a guess...
        && let Some(user) = U::mcp_holder(&token.holder_type, token.holder_id).await?
        && user.may_use_mcp().await?
    {
        return Ok(Some((token, user)));
    }

    Ok(None)
}

/// How many tokens from one address are looked up at once, [`LookupLimit::DEFAULT`] unless the application [sets
/// it](crate::McpAccessServiceProvider::max_lookups_at_once).
///
/// Guesses that arrive together are looked up only up to it before the first of them fails, and the limit on failed
/// tokens stops the rest. Clients that send in parallel from behind one address, such as agents behind a NAT, stay
/// below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookupLimit(pub u32);

impl LookupLimit {
    /// A hundred: lookups by primary key, cheap enough, and more than a client sends at once.
    pub const DEFAULT: Self = Self(100);
}

impl Default for LookupLimit {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A place among the lookups an address runs at once, given back when the lookup ends, also when the request is
/// dropped halfway, such as when its client goes away.
struct LookupPlace(Option<Bucket>);

impl LookupPlace {
    /// # Errors
    ///
    /// `429` with `Retry-After` when the address has no place left, or when so many lookups take and give back
    /// places at once that the limit keeps changing under this one: the address is crowded either way. Other errors
    /// of the cache, such as when it can't be reached, stay errors.
    async fn take(key: &str) -> laravel::Result<Self> {
        let LookupLimit(limit) = *laravel::resolve::<LookupLimit>().await?;
        match Bucket::new(key, Limit::per_minute(limit)).attempt().await {
            Ok(Ok((_, place))) => Ok(Self(Some(place))),
            Ok(Err(full)) => Err(full.into()),
            Err(error) => Err(crowded(error, key).await),
        }
    }

    fn keep(mut self) {
        self.0 = None;
    }

    /// Gives the place back, or leaves it to come back in time when the cache doesn't take it: the lookup is done, and
    /// its answer shouldn't depend on that.
    async fn give_back(mut self) {
        if let Some(place) = self.0.take()
            && let Err(error) = place.give_back().await
        {
            tracing::warn!(%error, "An MCP request's place among the lookups comes back only in time.");
        }
    }
}

impl Drop for LookupPlace {
    // Outside the application, as in a task it doesn't know, the limit hands the place out again in time on its own...
    fn drop(&mut self) {
        if let Some(place) = self.0.take()
            && Context::current().is_some()
            && let Err(error) = task::background(async move {
                LookupPlace(Some(place)).give_back().await;
                Ok(())
            })
        {
            tracing::warn!(%error, "A dropped MCP request's place among the lookups comes back only in time.");
        }
    }
}

/// The bearer token of the request's only `Authorization` header: two leave open which one a proxy in between read.
fn sole_bearer_token(request: &Request) -> Option<&str> {
    if request.headers().get_all(AUTHORIZATION).iter().nth(1).is_some() {
        return None;
    }

    request.bearer_token()
}

fn unauthenticated() -> Response {
    StatusCode::UNAUTHORIZED
        .into_response()
        .with_header("www-authenticate", r#"Bearer realm="mcp""#)
}

/// Whether a browser's request comes from the application's own pages; clients other than browsers send no origin.
/// An origin sent twice, or one that isn't visible ASCII, is no origin of ours.
fn same_origin(headers: &HeaderMap, own: &str) -> bool {
    let mut origins = headers.get_all("origin").iter();
    let Some(origin) = origins.next() else {
        return true;
    };

    origins.next().is_none() && origin.as_bytes() == own.as_bytes()
}

/// Whether the request speaks a version that carries its version in every request, checked as its version asks: since
/// 2026-07-28 the headers must say what the body says and `_meta` must name the client's capabilities; before, a
/// request after `initialize` names its version in a header.
fn is_stateless(request: &Request, method: &str, params: &Value) -> Result<bool, ErrorData> {
    let header = sole_header(request.headers(), "mcp-protocol-version")?;
    let Some(asked) = meta(params, VERSION_META) else {
        return match header {
            Some(header) if INITIALIZED.iter().any(|version| version.as_str() == header) => Ok(false),
            Some(header) if STATELESS.iter().any(|version| version.as_str() == header) => {
                Err(missing_meta(VERSION_META))
            }
            Some(header) => Err(unsupported_version(header)),
            None if method == "initialize" => Ok(false),
            None => Err(header_mismatch("The MCP-Protocol-Version header is missing.")),
        };
    };
    let asked = asked.as_str().unwrap_or_default();
    if !STATELESS.iter().any(|version| version.as_str() == asked) {
        return Err(unsupported_version(asked));
    }

    if header != Some(asked) {
        return Err(header_mismatch(
            "The MCP-Protocol-Version header is missing or doesn't match the body.",
        ));
    }
    if sole_header(request.headers(), "mcp-method")? != Some(method) {
        return Err(header_mismatch(
            "The Mcp-Method header is missing or doesn't match the body.",
        ));
    }
    if method == "tools/call" {
        let named = sole_header(request.headers(), "mcp-name")?.and_then(decoded);
        if named.is_none() || named.as_deref() != params.get("name").and_then(Value::as_str) {
            return Err(header_mismatch(
                "The Mcp-Name header is missing or doesn't match the body.",
            ));
        }
    }
    if !meta(params, CAPABILITIES_META).is_some_and(Value::is_object) {
        return Err(missing_meta(CAPABILITIES_META));
    }

    Ok(true)
}

fn meta<'a>(params: &'a Value, key: &str) -> Option<&'a Value> {
    params.get("_meta")?.get(key)
}

/// A header the request sends once, if at all: sent twice, a gateway might route by one value and the server read
/// the other.
fn sole_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, ErrorData> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(header_mismatch("A header is sent more than once."));
    }

    match value.to_str() {
        Ok(value) => Ok(Some(value)),
        Err(_) => Err(header_mismatch("A header holds characters it may not.")),
    }
}

/// A header's value, which a client sends as `=?base64?…?=` when it isn't plain ASCII.
fn decoded(header: &str) -> Option<String> {
    match header
        .strip_prefix("=?base64?")
        .and_then(|encoded| encoded.strip_suffix("?="))
    {
        Some(encoded) => String::from_utf8(BASE64_STANDARD.decode(encoded).ok()?).ok(),
        None => Some(header.to_owned()),
    }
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

/// The application, by its name, as the server clients see.
fn implementation() -> Implementation {
    Implementation::new(laravel::config().app.name.clone(), env!("CARGO_PKG_VERSION"))
}

/// The tools, which since 2026-07-28 say how long a client may keep the list: not at all, as a switch may change it
/// any moment, and only for this token, whose areas decide what is in it.
fn listed(tools: Vec<ListedTool>, stateless: bool) -> ListToolsResult {
    let mut listed = ListToolsResult::with_all_items(tools);
    if stateless {
        listed.ttl_ms = Some(0);
        listed.cache_scope = Some(CacheScope::Private);
    }
    listed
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
    if let Some(result) = result.as_object_mut() {
        // Only the newest version knows these fields...
        if stateless {
            let meta = result.entry("_meta").or_insert_with(|| Value::Object(Map::new()));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(SERVER_META.to_owned(), to_value(&implementation()));
            }
        } else {
            result.remove("resultType");
        }
    }

    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn error(status: StatusCode, id: &Value, data: &ErrorData) -> Response {
    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": data }))
        .into_response()
        .with_status(status)
}

fn invalid_request() -> ErrorData {
    ErrorData::new(ErrorCode::INVALID_REQUEST, "Invalid request", None)
}

fn header_mismatch(message: &'static str) -> ErrorData {
    ErrorData::new(ErrorCode::HEADER_MISMATCH, message, None)
}

fn missing_meta(key: &str) -> ErrorData {
    ErrorData::invalid_params(format!("The request's _meta lacks {key}."), None)
}

fn unsupported_version(requested: &str) -> ErrorData {
    let supported: Vec<&str> = STATELESS
        .iter()
        .chain(&INITIALIZED)
        .map(ProtocolVersion::as_str)
        .collect();
    ErrorData::new(
        ErrorCode::UNSUPPORTED_PROTOCOL_VERSION,
        "Unsupported protocol version",
        Some(serde_json::json!({ "supported": supported, "requested": requested })),
    )
}

fn internal(error: laravel::Error) -> ErrorData {
    laravel::report(error);
    ErrorData::internal_error("Internal error", None)
}

fn to_value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use laravel::axum::body::Body;
    use laravel::axum::http::{HeaderMap, HeaderValue};
    use laravel::prelude::Request;

    use super::{same_origin, sole_bearer_token, sole_header};

    const OWN: &str = "https://app.example";

    fn headers(name: &'static str, values: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(name, HeaderValue::from_bytes(value).expect("a valid header value"));
        }
        headers
    }

    #[test]
    fn only_the_applications_own_origin_sent_once_or_none_may_call() {
        assert!(same_origin(&HeaderMap::new(), OWN));
        assert!(same_origin(&headers("origin", &[b"https://app.example"]), OWN));

        for refused in [
            headers("origin", &[b"https://elsewhere.example"]),
            headers("origin", &[b"https://app.example\xff"]),
            headers("origin", &["https://\u{e4}pp.example".as_bytes()]),
            headers("origin", &[b"https://app.example", b"https://app.example"]),
            headers("origin", &[b"https://app.example", b"https://elsewhere.example"]),
            headers("origin", &[b"https://elsewhere.example", b"https://app.example"]),
        ] {
            assert!(!same_origin(&refused, OWN), "{refused:?}");
        }
    }

    #[test]
    fn a_header_the_protocol_reads_counts_only_when_sent_once_in_visible_characters() {
        assert_eq!(sole_header(&HeaderMap::new(), "mcp-method").ok(), Some(None));
        assert_eq!(
            sole_header(&headers("mcp-method", &[b"ping"]), "mcp-method").ok(),
            Some(Some("ping"))
        );

        for refused in [
            headers("mcp-method", &[b"ping", b"ping"]),
            headers("mcp-method", &[b"ping", b"tools/call"]),
            headers("mcp-method", &[b"ping\xff"]),
        ] {
            assert!(sole_header(&refused, "mcp-method").is_err(), "{refused:?}");
        }
    }

    fn sent_with(authorization: &[&str]) -> Request {
        let mut request = laravel::axum::http::Request::post("/mcp");
        for value in authorization {
            request = request.header("authorization", *value);
        }

        Request::from_http(request.body(Body::empty()).expect("a valid request"))
    }

    #[test]
    fn a_token_counts_only_in_the_one_authorization_header() {
        let one = sent_with(&["Bearer cm_1_secret"]);
        assert_eq!(sole_bearer_token(&one), Some("cm_1_secret"));
        assert_eq!(sole_bearer_token(&sent_with(&[])), None);

        for refused in [
            ["Bearer cm_1_secret", "Bearer cm_1_secret"],
            ["Bearer cm_1_secret", "Bearer cm_2_other"],
            ["Bearer cm_1_secret", "Basic YWRhOnNlY3JldA=="],
            ["Basic YWRhOnNlY3JldA==", "Bearer cm_1_secret"],
        ] {
            assert_eq!(sole_bearer_token(&sent_with(&refused)), None, "{refused:?}");
        }
    }
}
