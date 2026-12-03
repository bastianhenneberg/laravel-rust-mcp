use laravel::db::Json;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::token::McpToken;

/// A call of a tool that [writes](crate::Tool::writes), refused ones included.
#[model]
pub struct McpAction {
    /// Its key.
    pub id: i64,
    /// Whose token made the call.
    pub user_id: i64,
    /// The token, until it is revoked.
    pub token_id: Option<i64>,
    /// The token's name when it made the call.
    pub token_name: String,
    /// The tool, such as `users_update`.
    pub tool: String,
    /// The arguments, with passwords removed.
    pub arguments: Json<Value>,
    /// How it ended.
    pub outcome: Outcome,
    /// When.
    pub created_at: Timestamp,
}

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It did what was asked.
    Done,
    /// The arguments broke a rule.
    Invalid,
    /// The user may not do it, or the record wasn't found.
    Denied,
    /// Something went wrong.
    Failed,
}

pub(crate) async fn record(token: &McpToken, tool: &str, arguments: &Value, outcome: Outcome) -> laravel::Result<()> {
    create!(McpAction {
        user_id: token.user_id,
        token_id: Some(token.id),
        token_name: token.name.clone(),
        tool: tool.to_owned(),
        arguments: Json(without_passwords(arguments)),
        outcome,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Ok(())
}

/// Deletes the log's entries from before `before`, for a scheduled task of the application.
///
/// # Errors
///
/// When the entries can't be deleted.
pub async fn prune(before: Timestamp) -> laravel::Result<u64> {
    McpAction::query()
        .filter(McpAction::created_at.lt(before))
        .delete()
        .await
}

fn without_passwords(arguments: &Value) -> Value {
    match arguments {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| {
                    let value = if name.contains("password") {
                        Value::String("[removed]".to_owned())
                    } else {
                        without_passwords(value)
                    };
                    (name.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_passwords).collect()),
        other => other.clone(),
    }
}
