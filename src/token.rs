use std::fmt::Write;

use laravel::db::Json;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::area::{Area, Areas, McpHolder};
use crate::settings::McpSettings;

/// The error under `areas` when a new token would reach none. Translate it by this text.
pub const AREAS_REQUIRED: &str = "Choose at least one area.";

/// The error under `areas` when a new token would reach an area its owner can't use, one switched off, or one the
/// application doesn't declare. Translate it by this text.
pub const AREA_CLOSED: &str = "You have no access to this area.";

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
            .filter(|token| token.has_secret(secret) && !token.expires_at.is_some_and(|at| at.is_past())))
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

    /// Notes that a client used the token, at most once a minute so that reading doesn't write on every request.
    pub(crate) async fn mark_used(&self) -> laravel::Result<()> {
        let now = laravel::now();
        let recently = now.minus(1.minutes()).timestamp();
        if self.last_used_at.is_some_and(|used| used >= recently) {
            return Ok(());
        }

        // Another request may have noted it since this one read the token...
        McpToken::query()
            .filter(McpToken::id.eq(self.id))
            .filter(McpToken::last_used_at.is_null() | McpToken::last_used_at.lt(recently))
            .update()
            .last_used_at(now.timestamp())
            .await?;

        Ok(())
    }

    /// Whether `secret` is this token's.
    #[must_use]
    pub fn has_secret(&self, secret: &str) -> bool {
        // How long the answer takes doesn't tell how much of a guess was right...
        self.secret_hash.as_bytes().ct_eq(sha256(secret).as_bytes()).into()
    }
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

/// A token just made, with the one copy of its secret there will ever be.
#[derive(Debug)]
pub struct Issued {
    /// The token as stored.
    pub token: McpToken,
    /// The whole token for the client, `cm_<id>_<secret>`. Show it once; it can't be read again.
    pub plain: String,
}

/// Makes `user` a token reaching `new.areas`. Prove first that whoever asks is the user, such as with their password:
/// a token opens the account to whatever holds it.
///
/// # Errors
///
/// [`AREAS_REQUIRED`] or [`AREA_CLOSED`] under `areas`, or when the token can't be stored.
pub async fn issue(user: &impl McpHolder, new: NewToken) -> laravel::Result<Issued> {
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

    let secret = str::random(40);
    let token = create!(McpToken {
        holder_type: user.holder_kind(),
        holder_id: user.mcp_holder_id(),
        name: new.name,
        secret_hash: sha256(&secret),
        read_only: new.read_only,
        areas: Json(new.areas),
        expires_at: new
            .expiry
            .days()
            .map(|days| laravel::now().plus(days.days()).timestamp()),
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
/// deleted: whoever held a token held it in their name, and nothing else deletes it with them. Returns how many
/// there were.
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
    name: String,
    areas: Vec<ListedArea>,
    read_only: bool,
    created_at: Timestamp,
    last_used_at: Option<Timestamp>,
    expires_at: Option<Timestamp>,
    expired: bool,
    revoke: String,
}

#[derive(Debug, Serialize)]
struct ListedArea {
    name: &'static str,
    label: &'static str,
}

impl ListedToken {
    /// `token` for a list, among the `areas` the application declares; one it no longer declares is left out.
    #[must_use]
    pub fn new(token: McpToken, areas: &Areas, revoke: String) -> Self {
        Self {
            expired: token.expires_at.is_some_and(|at| at.is_past()),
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
            expires_at: token.expires_at,
            revoke,
        }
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
