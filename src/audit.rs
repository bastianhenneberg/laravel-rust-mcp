use laravel::db::Json;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::area::{McpHolder, USER};
use crate::token::McpToken;

/// A call of a tool that does more than [read](crate::Effect::Reads), refused ones included.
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
    /// The token, until it is revoked; none for a change in the browser.
    pub token_id: Option<i64>,
    /// The token's name when it made the call; empty for a change in the browser.
    pub token_name: String,
    /// The tool, such as `users_update`.
    pub tool: String,
    /// The arguments the tool declares, without secrets, long texts shortened; see [`Tool::input_schema`](crate::Tool::input_schema).
    pub arguments: Json<Value>,
    /// How it ended.
    pub outcome: Outcome,
    /// Where it came from.
    #[default]
    pub source: Source,
    /// When.
    pub created_at: Timestamp,
}

/// Where a logged change came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A call through a token.
    #[default]
    Mcp,
    /// A page of the application, for a change the application wants in the log as well, such as one to an account
    /// that works only through tokens. See [`record_from_browser`].
    Web,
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

/// Where an entry made in the browser keeps who made it, among its `arguments`.
pub(crate) const MADE_BY: &str = "by";

/// Who made a change in the browser, as the log keeps it.
#[derive(Serialize, Deserialize)]
pub(crate) struct MadeBy {
    /// Their kind of holder; entries from before there were several kinds name none, and were made by users.
    #[serde(default = "user")]
    pub(crate) kind: String,
    pub(crate) id: i64,
    pub(crate) name: String,
}

fn user() -> String {
    USER.to_owned()
}

/// Logs a change made in the browser to `holder`, such as setting up a service account or issuing it a token, as
/// `action` with `arguments`, under the name of `by`, who made it.
///
/// Whoever reads the log then sees what happened to an account that otherwise only acts through tokens. Keep secrets
/// out of `arguments`.
///
/// # Errors
///
/// When the entry can't be written.
pub async fn record_from_browser(
    by: &impl McpHolder,
    holder: &impl McpHolder,
    action: &str,
    arguments: Value,
) -> laravel::Result<()> {
    let mut arguments = arguments;
    if let Some(fields) = arguments.as_object_mut() {
        let by = MadeBy {
            kind: by.holder_kind().to_owned(),
            id: by.mcp_holder_id(),
            name: by.holder_name(),
        };
        fields.insert(MADE_BY.to_owned(), serde_json::to_value(by)?);
    }
    create!(McpAction {
        holder_type: holder.holder_kind(),
        holder_id: holder.mcp_holder_id(),
        holder_name: holder.holder_name(),
        token_id: None::<i64>,
        token_name: "",
        tool: action.to_owned(),
        arguments: Json(arguments),
        outcome: Outcome::Done,
        source: Source::Web,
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

/// Parts of a field's name that mark it as a secret wherever they appear, compared without regard to case. After
/// Rails' `filter_parameters` and the OWASP Logging Cheat Sheet's data to exclude: passwords, keys, tokens,
/// credentials and certificates.
const SECRET_PARTS: [&str; 10] = [
    "passw",
    "passphrase",
    "secret",
    "token",
    "crypt",
    "credential",
    "authorization",
    "bearer",
    "cookie",
    "certificate",
];

/// Words that mark a field as a secret only as a whole word of its name, so that `pinned` or `assault` stay readable.
const SECRET_WORDS: [&str; 13] = [
    "pwd", "apikey", "otp", "totp", "pin", "jwt", "salt", "ssn", "cvv", "cvc", "sid", "dsn", "mnemonic",
];

/// Last words that mark a field as a secret, as in `api_key`, `privateKey` or `recovery_codes`, unless the word before
/// is one of [`NOT_SECRET_BEFORE`].
const SECRET_LAST_WORDS: [&str; 4] = ["key", "keys", "code", "codes"];

/// Words before a last word of [`SECRET_LAST_WORDS`] that name something nobody keeps secret, such as `primary_key`
/// or `zip_code`.
const NOT_SECRET_BEFORE: [&str; 17] = [
    "primary",
    "foreign",
    "sort",
    "cache",
    "idempotency",
    "partition",
    "zip",
    "postal",
    "country",
    "status",
    "error",
    "language",
    "currency",
    "area",
    "response",
    "exit",
    "color",
];

/// Names of fields an application keeps out of the MCP log besides the ones every application does.
///
/// They match parts of a field's name without regard to case, as Rails' `filter_parameters` does, and are given to
/// [`McpAccessServiceProvider::secret_fields`](crate::McpAccessServiceProvider::secret_fields).
#[derive(Clone, Debug, Default)]
pub struct SecretFields(Vec<String>);

impl SecretFields {
    pub(crate) fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self(names.into_iter().map(|name| name.into().to_lowercase()).collect())
    }

    fn hide(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        if SECRET_PARTS.iter().any(|part| lower.contains(part)) || self.0.iter().any(|part| lower.contains(part)) {
            return true;
        }

        let words: Vec<String> = words(name).collect();
        if words.iter().any(|word| SECRET_WORDS.contains(&word.as_str())) {
            return true;
        }
        // A session is secret by its id, as `session` or `session_id`, while `session_count` only counts them...
        let (last, before) = match words.as_slice() {
            [.., before, last] => (last.as_str(), Some(before.as_str())),
            [last] => (last.as_str(), None),
            [] => return false,
        };
        match (before, last) {
            (_, "session") | (Some("session"), "id" | "key") => true,
            (before, last) if SECRET_LAST_WORDS.contains(&last) => {
                !before.is_some_and(|before| NOT_SECRET_BEFORE.contains(&before))
            }
            _ => false,
        }
    }
}

/// The longest text kept as it is, in characters.
const LONGEST_TEXT: usize = 200;

/// The most an entry keeps of the arguments, in bytes.
const LARGEST_ENTRY: usize = 4 * 1024;

/// The arguments as the log keeps them. Only the fields the tool's schema declares: a field the tool ignores would
/// read as if it had been used, such as an email address a tool never changes. Secrets are removed, long texts
/// shortened, and anything still larger than [`LARGEST_ENTRY`] is replaced by a note of its size, so a client
/// can't fill the log.
pub(crate) fn loggable(schema: &Value, arguments: &Value, secrets: &SecretFields) -> Value {
    let declared = schema.get("properties").and_then(Value::as_object);
    let kept: serde_json::Map<String, Value> = arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| declared.is_some_and(|declared| declared.contains_key(*name)))
        .map(|(name, value)| (name.clone(), shortened(value, secrets.hide(name), secrets)))
        .collect();
    let kept = Value::Object(kept);

    let size = kept.to_string().len();
    if size > LARGEST_ENTRY {
        return json!({ "[too large]": format!("{size} bytes") });
    }

    kept
}

/// The words of a field's name, in lower case: split at anything but letters and digits, and where a capital follows
/// a small letter, as in `oneTimeCode`.
fn words(name: &str) -> impl Iterator<Item = String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in name.chars() {
        let starts_word = !character.is_alphanumeric() || (character.is_uppercase() && previous_lower);
        if starts_word && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        if character.is_alphanumeric() {
            current.extend(character.to_lowercase());
        }
        previous_lower = character.is_lowercase();
    }
    words.push(current);

    words.into_iter().filter(|word| !word.is_empty())
}

// Within a secret, only `true`, `false` and `null` stay: a switch such as `password_reset` is never secret itself, and
// the log should still tell whether it went on or off...
fn shortened(value: &Value, secret: bool, secrets: &SecretFields) -> Value {
    match value {
        Value::String(_) | Value::Number(_) if secret => Value::String("[removed]".to_owned()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| {
                    (
                        without_nul(name),
                        shortened(value, secret || secrets.hide(name), secrets),
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| shortened(item, secret, secrets)).collect()),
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

    use super::{SecretFields, loggable};

    #[test]
    fn long_texts_are_shortened_and_a_large_entry_becomes_its_size() {
        let schema = json!({ "properties": { "body": {}, "tags": {} } });

        let logged = loggable(
            &schema,
            &json!({ "body": "x".repeat(250), "tags": ["a"] }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged,
            json!({ "body": format!("{}… [50 more characters]", "x".repeat(200)), "tags": ["a"] })
        );

        let tags: Vec<String> = (0..500).map(|tag| format!("tag {tag}")).collect();
        let logged = loggable(
            &schema,
            &json!({ "body": "Milk", "tags": tags }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged.as_object().map(|entry| entry.contains_key("[too large]")),
            Some(true)
        );
    }

    #[test]
    fn secrets_vanish_while_a_switch_named_like_one_stays_readable() {
        let schema = json!({ "properties": {
            "password": {}, "API_KEY": {}, "password_reset": {}, "keyboard": {}, "login": {}, "user": {},
            "apikey": {}, "oneTimeCode": {}, "otp": {}, "pin": {}, "pinned": {}, "credentials": {}, "cookie": {},
            "session_id": {}, "country": {}, "passwd": {}, "pwd": {}, "passphrase": {}, "bearer": {}, "jwt": {},
            "cvv": {}, "ssn": {}, "session": {},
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
                "apikey": "sk-456",
                "oneTimeCode": "123456",
                "otp": 654_321,
                "pin": "0000",
                "pinned": true,
                "credentials": { "user": "ada", "pass": "x" },
                "cookie": "laravel_session=abc",
                "session_id": "abc",
                "country": "DE",
                "passwd": "a",
                "pwd": "b",
                "passphrase": "c",
                "bearer": "d",
                "jwt": "e",
                "cvv": 123,
                "ssn": "f",
                "session": "g",
            }),
            &SecretFields::default(),
        );

        assert_eq!(
            logged,
            json!({
                "password": "[removed]",
                "API_KEY": "[removed]",
                "password_reset": false,
                "keyboard": "de",
                "login": { "token": "[removed]", "secret": { "value": "[removed]", "kept": true }, "name": "Ada" },
                "user": { "recovery_codes": ["[removed]"], "client_secret": ["[removed]", "[removed]"] },
                "apikey": "[removed]",
                "oneTimeCode": "[removed]",
                "otp": "[removed]",
                "pin": "[removed]",
                "pinned": true,
                "credentials": { "user": "[removed]", "pass": "[removed]" },
                "cookie": "[removed]",
                "session_id": "[removed]",
                "country": "DE",
                "passwd": "[removed]",
                "pwd": "[removed]",
                "passphrase": "[removed]",
                "bearer": "[removed]",
                "jwt": "[removed]",
                "cvv": "[removed]",
                "ssn": "[removed]",
                "session": "[removed]",
            })
        );
    }

    #[test]
    fn names_that_only_look_like_a_secret_stay_readable() {
        let names = [
            "session_count",
            "zip_code",
            "postal_code",
            "countryCode",
            "status_code",
            "primary_key",
            "sortKey",
            "cache_key",
            "key_id",
            "monkey",
            "hotkey",
            "keywords",
            "spinner",
        ];
        let schema = json!({ "properties": names.iter().map(|name| ((*name).to_owned(), json!({}))).collect::<serde_json::Map<_, _>>() });
        let arguments: serde_json::Map<_, _> = names.iter().map(|name| ((*name).to_owned(), json!("kept"))).collect();
        let arguments = serde_json::Value::Object(arguments);

        assert_eq!(loggable(&schema, &arguments, &SecretFields::default()), arguments);
    }

    #[test]
    fn an_application_keeps_its_own_secrets_out_too() {
        let schema = json!({ "properties": { "IBAN": {}, "card_number": {}, "name": {} } });
        let secrets = SecretFields::new(["iban", "card"]);

        let logged = loggable(
            &schema,
            &json!({ "IBAN": "DE02 1203 0000 0000 2020 51", "card_number": 4_111, "name": "Ada" }),
            &secrets,
        );

        assert_eq!(
            logged,
            json!({ "IBAN": "[removed]", "card_number": "[removed]", "name": "Ada" })
        );
    }

    #[test]
    fn a_nul_is_kept_as_the_replacement_character() {
        let schema = json!({ "properties": { "name": {}, "fields": {} } });

        let logged = loggable(
            &schema,
            &json!({ "name": "a\u{0}b", "fields": { "x\u{0}": "y\u{0}" } }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged,
            json!({ "name": "a\u{fffd}b", "fields": { "x\u{fffd}": "y\u{fffd}" } })
        );
    }
}
