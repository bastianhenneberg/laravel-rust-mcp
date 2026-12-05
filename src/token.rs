use std::fmt::{self, Write};

use laravel::db::{self, Json};
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use laravel::validation::{Validate, invalid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::area::{Area, Areas, McpHolder};
use crate::settings::McpSettings;

/// The error under `areas` when a new token would reach none. Listed in [`MESSAGES`](crate::MESSAGES).
pub const AREAS_REQUIRED: &str = "Choose at least one area.";

/// The error under `areas` when a new token would reach an area its owner can't use, one switched off, or one the
/// application doesn't declare. Listed in [`MESSAGES`](crate::MESSAGES).
pub const AREA_CLOSED: &str = "You have no access to this area.";

/// The error under `name` when its holder already has as many working tokens as the [`TokenLimit`] allows. Listed in
/// [`MESSAGES`](crate::MESSAGES).
pub const TOO_MANY_TOKENS: &str = "There are as many tokens as allowed. Revoke one first.";

/// The error under `name` when it holds control, invisible or blank-looking characters. Listed in
/// [`MESSAGES`](crate::MESSAGES).
///
/// Control and invisible characters could hide in a name or turn it around on the administrator's page; line separators
/// and characters that show as blank make it look empty or like another one.
pub const NAME_INVISIBLE: &str = "The name can't contain control or invisible characters.";

/// How many working tokens a holder may have at once, [`TokenLimit::DEFAULT`] unless the application [sets
/// it](crate::McpAccessServiceProvider::max_tokens_per_holder).
///
/// Each is a key to the account, so a forgotten heap of them is a risk nobody looks after; expired tokens open nothing
/// and don't count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenLimit(pub u64);

impl TokenLimit {
    /// Twenty: enough for every device and program of one person, few enough to keep in view.
    pub const DEFAULT: Self = Self(20);
}

impl Default for TokenLimit {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How recently a token must have been used to count as connected. MCP over HTTP keeps no connection open, so
/// "connected" means a client used it this recently.
pub const CONNECTED_WITHIN_MINUTES: i64 = 10;

/// The longest client name kept, in characters.
const LONGEST_CLIENT: usize = 255;

/// A personal token for MCP clients, acting as its user within `areas`, and only reading when `read_only`.
///
/// Only a SHA-256 hash of its secret is kept: the secret is random and long, so a slow hash would only slow down
/// every request.
#[model]
pub struct McpToken {
    /// Its key, part of the token so that it is found without searching by the secret.
    pub id: i64,
    /// What kind of holder it acts as, such as [`USER`](crate::USER).
    pub holder_type: String,
    /// Whom it acts as, among holders of that kind.
    pub holder_id: i64,
    /// What its owner calls it, such as "Claude Code laptop".
    pub name: String,
    #[serde(skip)]
    secret_hash: String,
    /// Whether it may only read.
    pub read_only: bool,
    /// The [areas](crate::Area) it reaches, by name.
    pub areas: Json<Vec<String>>,
    /// When it stops working; never when empty.
    pub expires_at: Option<Timestamp>,
    /// When a client last used it.
    pub last_used_at: Option<Timestamp>,
    /// The client that last used it, such as `claude-code 2.1.0`, as it introduced itself.
    pub last_client: Option<String>,
    /// When it was made.
    pub created_at: Timestamp,
    /// When it last changed.
    pub updated_at: Timestamp,
}

impl McpToken {
    /// The token a client sent as `cm_<id>_<secret>`, while it works: the secret is right and it hasn't expired.
    pub(crate) async fn presented(plain: &str) -> laravel::Result<Option<Self>> {
        let Some((id, secret)) = plain
            .strip_prefix("cm_")
            .and_then(|rest| rest.split_once('_'))
            .and_then(|(id, secret)| Some((id.parse::<i64>().ok()?, secret)))
        else {
            return Ok(None);
        };

        Ok(McpToken::query()
            .find(id)
            .await?
            .filter(|token| token.has_secret(secret) && !token.is_expired()))
    }

    /// Whether `holder` holds the token.
    #[must_use]
    pub fn is_held_by(&self, holder: &impl McpHolder) -> bool {
        self.holder_type == holder.holder_kind() && self.holder_id == holder.mcp_holder_id()
    }

    /// Whether the token reaches `area`.
    #[must_use]
    pub fn reaches(&self, area: &Area) -> bool {
        self.areas.0.iter().any(|name| name == area.name)
    }

    /// Whether it no longer works because its time ran out.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at.is_past())
    }

    /// Whether a client used it within the last [`CONNECTED_WITHIN_MINUTES`] and it still works.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        let since = laravel::now().minus(CONNECTED_WITHIN_MINUTES.minutes()).timestamp();

        !self.is_expired() && self.last_used_at.is_some_and(|used| used >= since)
    }

    /// Notes that a client used the token, at most once a minute so that reading doesn't write on every request,
    /// and which client: one that introduced itself is noted right away when it is a new one.
    pub(crate) async fn mark_used(&self, client: Client<'_>) -> laravel::Result<()> {
        let now = laravel::now();
        let recently = now.minus(1.minutes()).timestamp();
        let client = match client {
            Client::Introduced(name) => Some(shortened(&name)).filter(|name| !name.is_empty()),
            // A browser-like name is only a guess, so it never replaces one the client gave itself...
            Client::Agent(agent) if self.last_client.is_none() => {
                Some(shortened(agent)).filter(|name| !name.is_empty())
            }
            Client::Agent(_) | Client::Unknown => None,
        };
        let new_client = client.as_ref().filter(|&name| self.last_client.as_ref() != Some(name));
        if new_client.is_none() && self.last_used_at.is_some_and(|used| used >= recently) {
            return Ok(());
        }

        let mut update = McpToken::query().filter(McpToken::id.eq(self.id));
        // Another request may have noted it since this one read the token...
        if new_client.is_none() {
            update = update.filter(McpToken::last_used_at.is_null() | McpToken::last_used_at.lt(recently));
        }
        let update = update.update().last_used_at(now.timestamp());
        match client {
            Some(client) => update.last_client(client).await?,
            None => update.await?,
        };

        Ok(())
    }

    /// Whether `secret` is this token's.
    #[must_use]
    pub fn has_secret(&self, secret: &str) -> bool {
        // How long the answer takes doesn't tell how much of a guess was right...
        self.secret_hash.as_bytes().ct_eq(sha256(secret).as_bytes()).into()
    }
}

/// Who is using a token, as far as the request tells.
#[derive(Clone, Debug)]
pub(crate) enum Client<'a> {
    /// Its name and version, as it introduced itself to the protocol.
    Introduced(String),
    /// Its `User-Agent`.
    Agent(&'a str),
    /// Nothing tells.
    Unknown,
}

/// A client's name as kept: no control or format characters, at most [`LONGEST_CLIENT`] characters.
fn shortened(name: &str) -> String {
    name.chars()
        .filter(|&character| !character.is_control() && !is_format(character))
        .take(LONGEST_CLIENT)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether `character` is a format character (Unicode's general category `Cf`), such as a right-to-left override or a
/// zero width space: invisible, yet able to turn a name around or hide in it, so that a holder could pass their token's
/// client off as another on the administrator's page.
fn is_format(character: char) -> bool {
    get_general_category(character) == GeneralCategory::Format
}

/// How long a new token works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Expiry {
    /// 30 days.
    Month,
    /// 90 days, the usual choice.
    Quarter,
    /// 365 days.
    Year,
    /// Until it is revoked.
    Never,
}

impl Expiry {
    /// Every choice, shortest first.
    pub const ALL: [Expiry; 4] = [Expiry::Month, Expiry::Quarter, Expiry::Year, Expiry::Never];

    fn days(self) -> Option<i64> {
        match self {
            Expiry::Month => Some(30),
            Expiry::Quarter => Some(90),
            Expiry::Year => Some(365),
            Expiry::Never => None,
        }
    }
}

/// What a new token is to be.
#[derive(Debug)]
pub struct NewToken {
    /// What its owner calls it.
    pub name: String,
    /// How long it works.
    pub expiry: Expiry,
    /// Whether it may only read.
    pub read_only: bool,
    /// The names of the [areas](crate::Area) it reaches.
    pub areas: Vec<String>,
}

/// A token just made, with the one copy of its secret there will ever be. Its debug output hides `plain` and the
/// hash.
pub struct Issued {
    /// The token as stored.
    pub token: McpToken,
    /// The whole token for the client, `cm_<id>_<secret>`. Show it once; it can't be read again.
    pub plain: String,
}

impl fmt::Debug for Issued {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Issued")
            .field("token", &Logged(&self.token))
            .field("plain", &"[redacted]")
            .finish()
    }
}

/// A token as debug output shows it where the package writes that output itself: without the hash of its secret.
pub(crate) struct Logged<'a>(pub(crate) &'a McpToken);

impl fmt::Debug for Logged<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = self.0;
        f.debug_struct("McpToken")
            .field("id", &token.id)
            .field("holder_type", &token.holder_type)
            .field("holder_id", &token.holder_id)
            .field("name", &token.name)
            .field("read_only", &token.read_only)
            .field("areas", &token.areas.0)
            .field("expires_at", &token.expires_at)
            .finish_non_exhaustive()
    }
}

/// A token's name as its holder gives it: the framework's rules, so their messages are translated like the rest. The
/// rule's message is [`NAME_INVISIBLE`] word for word, as the attribute takes only a literal.
#[laravel::input]
#[derive(Debug)]
#[validate(anyone)]
struct TokenName {
    #[validate(
        required,
        max_length(255),
        not_regex(r"[\p{Default_Ignorable_Code_Point}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\x{2800}&&[^\x{200C}\x{200D}]]")
            .message("The name can't contain control or invisible characters.")
    )]
    name: String,
}

/// Makes `user` a token reaching `new.areas`. Prove first that whoever asks is the user, such as with their password:
/// a token opens the account to whatever holds it.
///
/// # Errors
///
/// Under `name` when it is empty, longer than 255 characters or holds control or invisible characters
/// ([`NAME_INVISIBLE`]); [`AREAS_REQUIRED`] or [`AREA_CLOSED`] under `areas`, [`TOO_MANY_TOKENS`] under `name`, or
/// when the token can't be stored.
pub async fn issue(user: &impl McpHolder, new: NewToken) -> laravel::Result<Issued> {
    let checked = TokenName {
        name: new.name.trim().to_owned(),
    };
    checked.validate().await?;
    if new.areas.is_empty() {
        invalid!(areas => AREAS_REQUIRED);
    }
    let declared = laravel::resolve::<Areas>().await?;
    let settings = McpSettings::current().await?;
    for name in &new.areas {
        let reached = match declared.find(name) {
            Some(area) => !settings.closes(&area) && user.reaches(&area).await?,
            None => false,
        };
        if !reached {
            invalid!(areas => AREA_CLOSED);
        }
    }

    let limit = *laravel::resolve::<TokenLimit>().await?;
    let secret = str::random(40);
    let token = db::transaction(async |_| {
        // Requests issuing at once wait here for each other, so each counts what the others made. Every token of the
        // holder is locked, in one order so that two requests never wait for each other. A holder without any token
        // has nothing to lock yet, so the limit holds from their first token on...
        let held = || {
            McpToken::query()
                .filter(McpToken::holder_type.eq(user.holder_kind()))
                .filter(McpToken::holder_id.eq(user.mcp_holder_id()))
        };
        held()
            .order_by(McpToken::id)
            .lock_for_update()
            .pluck(McpToken::id)
            .await?;
        let now = laravel::now().timestamp();
        let working = held()
            .filter(McpToken::expires_at.is_null() | McpToken::expires_at.gt(now))
            .count()
            .await?;
        if working >= limit.0 {
            invalid!(name => TOO_MANY_TOKENS);
        }

        create!(McpToken {
            holder_type: user.holder_kind(),
            holder_id: user.mcp_holder_id(),
            name: checked.name,
            secret_hash: sha256(&secret),
            read_only: new.read_only,
            areas: Json(new.areas),
            expires_at: new
                .expiry
                .days()
                .map(|days| laravel::now().plus(days.days()).timestamp()),
        })
        .await
    })
    .await?;
    // The prefix lets secret scanners recognise a leaked token...
    let plain = format!("cm_{}_{secret}", token.id);

    Ok(Issued { token, plain })
}

/// `holder`'s tokens, newest first.
///
/// # Errors
///
/// When the tokens can't be read.
pub async fn tokens_of(holder: &impl McpHolder) -> laravel::Result<Vec<McpToken>> {
    McpToken::query()
        .filter(McpToken::holder_type.eq(holder.holder_kind()))
        .filter(McpToken::holder_id.eq(holder.mcp_holder_id()))
        .order_by(McpToken::id.desc())
        .get()
        .await
}

/// Whether `holder` has any token, such as to say that a change ended them.
///
/// # Errors
///
/// When the tokens can't be read.
pub async fn has_tokens(holder: &impl McpHolder) -> laravel::Result<bool> {
    Ok(McpToken::query()
        .filter(McpToken::holder_type.eq(holder.holder_kind()))
        .filter(McpToken::holder_id.eq(holder.mcp_holder_id()))
        .count()
        .await?
        > 0)
}

/// Deletes every token of the holders of `kind` with these keys, such as when their password changes or they are
/// deleted: whoever held a token held it in their name, and nothing else deletes it with them.
///
/// Returns how many there were.
///
/// # Errors
///
/// When the tokens can't be deleted.
pub async fn revoke_all_of(kind: &str, ids: &[i64]) -> laravel::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }

    McpToken::query()
        .filter(McpToken::holder_type.eq(kind))
        .filter(McpToken::holder_id.is_in(ids.to_vec()))
        .delete()
        .await
}

/// A token as a page lists it, with the URL that revokes it.
#[derive(Debug, Serialize)]
pub struct ListedToken {
    id: i64,
    name: String,
    areas: Vec<ListedArea>,
    read_only: bool,
    created_at: Timestamp,
    last_used_at: Option<Timestamp>,
    last_client: Option<String>,
    connected: bool,
    expires_at: Option<Timestamp>,
    expired: bool,
    revoke: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    holder: Option<ListedHolder>,
}

#[derive(Debug, Serialize)]
struct ListedArea {
    name: &'static str,
    label: &'static str,
}

#[derive(Debug, Serialize)]
struct ListedHolder {
    name: String,
    href: Option<String>,
    kind: Option<String>,
}

impl ListedToken {
    /// `token` for a list, among the `areas` the application declares; one it no longer declares is left out.
    #[must_use]
    pub fn new(token: McpToken, areas: &Areas, revoke: String) -> Self {
        Self {
            id: token.id,
            expired: token.is_expired(),
            connected: token.is_connected(),
            areas: token
                .areas
                .0
                .iter()
                .filter_map(|name| areas.find(name))
                .map(|area| ListedArea {
                    name: area.name,
                    label: area.label,
                })
                .collect(),
            name: token.name,
            read_only: token.read_only,
            created_at: token.created_at,
            last_used_at: token.last_used_at,
            last_client: token.last_client,
            expires_at: token.expires_at,
            revoke: Some(revoke),
            holder: None,
        }
    }

    /// As listed among the tokens of everyone: with whose it is, under `name`, where to see them, if anywhere, and
    /// what they are, such as "Service account", when the application has more than one kind of holder.
    #[must_use]
    pub fn held_by(self, name: String, href: Option<String>, kind: Option<String>) -> Self {
        Self {
            holder: Some(ListedHolder { name, href, kind }),
            ..self
        }
    }

    /// Without the URL that revokes it, for whoever may only look.
    #[must_use]
    pub fn locked(self) -> Self {
        Self { revoke: None, ..self }
    }
}

fn sha256(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}
