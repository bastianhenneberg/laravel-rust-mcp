use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::validation::{InvalidInput, Validate};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::area::{Area, McpHolder};
use crate::token::{Logged, McpToken};

/// What [`Tool::call`] returns: the tool's result as JSON, which the client gets as text and as structured content.
pub type Called<'a> = Pin<Box<dyn Future<Output = laravel::Result<Value>> + Send + 'a>>;

/// Something an MCP client may do as its user, such as listing users.
///
/// Each tool belongs to an [`Area`]; a token sees it only while it reaches that area, its user may use it, and, for a
/// tool whose [effect](Tool::effect) is more than reading, the token may write.
///
/// A tool does what the matching page does, through the same code: it checks the same policy as the handler
/// **before** it reads its [`arguments`], so that errors don't tell a stranger that a hidden record exists.
///
/// An error from [`call`](Tool::call) becomes the client's answer: a status of `404` reads as "not found", `403` as
/// a missing permission, [`InvalidInput`] as the messages by field, and anything else as an internal error, which is
/// reported and not shown.
pub trait Tool<U: McpHolder>: Send + Sync + 'static {
    /// Its name, `area_action`, such as `users_list`.
    fn name(&self) -> &'static str;

    /// The area it belongs to.
    fn area(&self) -> Area;

    /// What a call does. Tokens that may only read see only tools that [read](Effect::Reads), every call of the others
    /// is logged, and clients learn from it whether to ask the user first.
    fn effect(&self) -> Effect;

    /// What it does, for the client and its model, in the user's language.
    fn description(&self, user: &U) -> String;

    /// The JSON Schema of its arguments: an object, with `required` naming the fields it needs.
    fn input_schema(&self) -> Value;

    /// Does it as `user`, with the request the call came in.
    fn call<'a>(&'a self, user: &'a U, arguments: Value, request: &'a McpRequest) -> Called<'a>;
}

/// What a [`Tool`] does when called, which clients read as its `readOnlyHint`, `destructiveHint` and
/// `idempotentHint`. Every tool says `openWorldHint: false`: it works on the application's own data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Effect {
    /// Only reads, such as listing users.
    Reads,
    /// Makes something new on every call, such as a record or a mail: calling it twice makes two.
    Creates,
    /// Sets something to what the arguments say, such as a user's name: calling it again changes nothing more.
    Updates,
    /// Removes something, such as a role: calling it again finds nothing left to remove.
    Deletes,
}

impl Effect {
    pub(crate) const fn writes(self) -> bool {
        !matches!(self, Self::Reads)
    }

    /// Whether it may overwrite or remove what was there, rather than only add to it.
    pub(crate) const fn is_destructive(self) -> bool {
        matches!(self, Self::Updates | Self::Deletes)
    }

    /// Whether calling it twice with the same arguments does no more than calling it once.
    pub(crate) const fn is_idempotent(self) -> bool {
        !matches!(self, Self::Creates)
    }
}

/// The HTTP request an MCP call came in, and the token it carries.
///
/// A tool takes from it what a handler would take as an extractor, such as the password broker to send a link, and asks
/// the token what it may do beyond its own area, such as an opt-in area the tool's checks depend on.
///
/// Its debug output shows the method, the path and the token, but no header, since `Authorization` carries the token
/// itself, and no hash of the token's secret.
pub struct McpRequest {
    parts: Parts,
    token: McpToken,
}

impl McpRequest {
    pub(crate) const fn new(parts: Parts, token: McpToken) -> Self {
        Self { parts, token }
    }

    /// The token the call came with.
    #[must_use]
    pub const fn token(&self) -> &McpToken {
        &self.token
    }

    /// `T`, as a handler with a `T` parameter would get it.
    ///
    /// # Errors
    ///
    /// `T`'s rejection, such as when a service it needs isn't registered.
    pub async fn extract<T>(&self) -> laravel::Result<T>
    where
        T: FromRequestParts<(), Rejection: Into<laravel::Error>>,
    {
        T::from_request_parts(&mut self.parts.clone(), &())
            .await
            .map_err(Into::into)
    }
}

impl fmt::Debug for McpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpRequest")
            .field("method", &self.parts.method)
            .field("path", &self.parts.uri.path())
            .field("token", &Logged(&self.token))
            .finish_non_exhaustive()
    }
}

/// The tools of an application, in the order clients list them.
pub struct Tools<U: McpHolder> {
    tools: Vec<Arc<dyn Tool<U>>>,
}

impl<U: McpHolder> Tools<U> {
    /// The tools, in this order.
    #[must_use]
    pub fn new(tools: impl IntoIterator<Item = Arc<dyn Tool<U>>>) -> Self {
        Self {
            tools: tools.into_iter().collect(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Arc<dyn Tool<U>>> {
        self.tools.iter()
    }
}

impl<U: McpHolder> Clone for Tools<U> {
    fn clone(&self) -> Self {
        Self {
            tools: self.tools.clone(),
        }
    }
}

impl<U: McpHolder> fmt::Debug for Tools<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.tools.iter().map(|tool| tool.name()))
            .finish()
    }
}

/// The error under `arguments` when they don't fit the tool's schema, such as text where a number belongs.
/// Listed in [`MESSAGES`](crate::MESSAGES).
pub const ARGUMENTS_UNREADABLE: &str = "The arguments don't fit the tool's schema.";

/// A tool's arguments as `T`, checked by `T`'s rules as a form would be.
///
/// Rules that need a request don't run here, such as `authorize`, `current_password` or one that reads the route:
/// check those in the code both the handler and the tool call.
///
/// # Errors
///
/// [`InvalidInput`] when the arguments don't fit `T`, with [`ARGUMENTS_UNREADABLE`], or break its rules.
pub async fn arguments<T: DeserializeOwned + Validate + Sync>(arguments: Value) -> laravel::Result<T> {
    let arguments = if arguments.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        arguments
    };
    #[expect(
        clippy::map_err_ignore,
        reason = "serde's message names Rust types; the client gets one sentence in the words of the tool's schema"
    )]
    let input: T =
        serde_json::from_value(arguments).map_err(|_| InvalidInput::new().with("arguments", ARGUMENTS_UNREADABLE))?;
    input.validate().await?;

    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::Effect;

    #[test]
    fn what_a_tool_does_decides_what_clients_are_told() {
        let told = |effect: Effect| (effect.writes(), effect.is_destructive(), effect.is_idempotent());

        assert_eq!(told(Effect::Reads), (false, false, true));
        assert_eq!(told(Effect::Creates), (true, false, false));
        assert_eq!(told(Effect::Updates), (true, true, true));
        assert_eq!(told(Effect::Deletes), (true, true, true));
    }
}
