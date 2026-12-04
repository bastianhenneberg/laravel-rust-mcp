use laravel::db::Json;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::area::McpHolder;
use crate::token::McpToken;

/// A call of a tool that [writes](crate::Tool::writes), refused ones included.
#[model]
pub struct McpAction {
    /// Its key.
    pub id: i64,
    /// What kind of holder made the call, such as [`USER`](crate::USER).
    pub holder_type: String,
    /// Whose token made the call, among holders of that kind; perhaps gone since.
    pub holder_id: i64,
    /// Their name at the time, readable after they are gone.
    pub holder_name: String,
    /// The token, until it is revoked.
    pub token_id: Option<i64>,
    /// The token's name when it made the call.
    pub token_name: String,
    /// The tool, such as `users_update`.
    pub tool: String,
    /// The arguments the tool declares, without secrets, long texts shortened; see [`Tool::input_schema`](crate::Tool::input_schema).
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

pub(crate) async fn record(
    holder: &impl McpHolder,
    token: &McpToken,
    tool: &str,
    arguments: &Value,
    outcome: Outcome,
) -> laravel::Result<()> {
    create!(McpAction {
        holder_type: token.holder_type.clone(),
        holder_id: token.holder_id,
        holder_name: holder.holder_name(),
        token_id: Some(token.id),
        token_name: token.name.clone(),
        tool: tool.to_owned(),
        arguments: Json(arguments.clone()),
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

/// Words in a field's name that mark it as a secret, compared without regard to case.
const SECRETS: [&str; 4] = ["password", "secret", "token", "authorization"];

/// The ending of a field's name that marks it as a secret too, as in `api_key`.
const SECRET_ENDING: &str = "_key";

/// The longest text kept as it is, in characters.
const LONGEST_TEXT: usize = 200;

/// The most an entry keeps of the arguments, in bytes.
const LARGEST_ENTRY: usize = 4 * 1024;

/// The arguments as the log keeps them. Only the fields the tool's schema declares: a field the tool ignores would
/// read as if it had been used, such as an email address a tool never changes. Secrets are removed, long texts
/// shortened, and anything still larger than [`LARGEST_ENTRY`] is replaced by a note of its size, so a client
/// can't fill the log.
pub(crate) fn loggable(schema: &Value, arguments: &Value) -> Value {
    let declared = schema.get("properties").and_then(Value::as_object);
    let kept: serde_json::Map<String, Value> = arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| declared.is_some_and(|declared| declared.contains_key(*name)))
        .map(|(name, value)| (name.clone(), shortened(value, is_secret(name))))
        .collect();
    let kept = Value::Object(kept);

    let size = kept.to_string().len();
    if size > LARGEST_ENTRY {
        return json!({ "[too large]": format!("{size} bytes") });
    }

    kept
}

fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();

    SECRETS.iter().any(|secret| name.contains(secret)) || name.ends_with(SECRET_ENDING)
}

// Within a secret, only `true`, `false` and `null` stay: a switch such as `password_reset` is never secret itself, and
// the log should still tell whether it went on or off...
fn shortened(value: &Value, secret: bool) -> Value {
    match value {
        Value::String(_) | Value::Number(_) if secret => Value::String("[removed]".to_owned()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| (without_nul(name), shortened(value, secret || is_secret(name))))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| shortened(item, secret)).collect()),
        Value::String(text) if text.chars().count() > LONGEST_TEXT => {
            let kept: String = text.chars().take(LONGEST_TEXT).collect();
            let more = text.chars().count() - LONGEST_TEXT;
            Value::String(without_nul(&format!("{kept}… [{more} more characters]")))
        }
        Value::String(text) => Value::String(without_nul(text)),
        other => other.clone(),
    }
}

/// Postgres keeps no NUL in JSON and would refuse the whole entry, so the log shows it as the replacement character.
fn without_nul(text: &str) -> String {
    text.replace('\0', "\u{fffd}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::loggable;

    #[test]
    fn long_texts_are_shortened_and_a_large_entry_becomes_its_size() {
        let schema = json!({ "properties": { "body": {}, "tags": {} } });

        let logged = loggable(&schema, &json!({ "body": "x".repeat(250), "tags": ["a"] }));
        assert_eq!(
            logged,
            json!({ "body": format!("{}… [50 more characters]", "x".repeat(200)), "tags": ["a"] })
        );

        let tags: Vec<String> = (0..500).map(|tag| format!("tag {tag}")).collect();
        let logged = loggable(&schema, &json!({ "body": "Milk", "tags": tags }));
        assert_eq!(
            logged.as_object().map(|entry| entry.contains_key("[too large]")),
            Some(true)
        );
    }

    #[test]
    fn secrets_vanish_while_a_switch_named_like_one_stays_readable() {
        let schema = json!({ "properties": {
            "password": {}, "API_KEY": {}, "password_reset": {}, "keyboard": {}, "login": {}, "user": {},
        } });

        let logged = loggable(
            &schema,
            &json!({
                "password": "hunter22",
                "API_KEY": "sk-123",
                "password_reset": false,
                "keyboard": "de",
                "login": { "token": 123_456, "secret": { "value": "abc", "kept": true }, "name": "Ada" },
                "user": { "recovery_codes": ["a"], "client_secret": ["one", "two"] },
            }),
        );

        assert_eq!(
            logged,
            json!({
                "password": "[removed]",
                "API_KEY": "[removed]",
                "password_reset": false,
                "keyboard": "de",
                "login": { "token": "[removed]", "secret": { "value": "[removed]", "kept": true }, "name": "Ada" },
                "user": { "recovery_codes": ["a"], "client_secret": ["[removed]", "[removed]"] },
            })
        );
    }

    #[test]
    fn a_nul_is_kept_as_the_replacement_character() {
        let schema = json!({ "properties": { "name": {}, "fields": {} } });

        let logged = loggable(&schema, &json!({ "name": "a\u{0}b", "fields": { "x\u{0}": "y\u{0}" } }));
        assert_eq!(
            logged,
            json!({ "name": "a\u{fffd}b", "fields": { "x\u{fffd}": "y\u{fffd}" } })
        );
    }
}
