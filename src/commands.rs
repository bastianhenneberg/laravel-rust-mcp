//! Console commands, so MCP can be looked after without any page: tokens for a user, the log, the switch.
//!
//! A token issued here reaches no more than its user may, as one issued on a page.

use std::pin::Pin;

use laravel::console::{Console, command};
use laravel::feature;
use laravel::prelude::*;

use crate::{Expiry, Issued, McpAction, McpHolder, McpToken, NewToken, USER, endpoint, issue};

type Issuing = Pin<Box<dyn Future<Output = laravel::Result<Option<Issued>>> + Send>>;

/// Issues a token to the application's user with an id, or `None` when there is no such user. The provider stores it
/// for the application's user type, so the commands need no type of their own.
#[derive(Clone, Copy)]
pub(crate) struct IssueToUser(pub(crate) fn(i64, NewToken) -> Issuing);

impl std::fmt::Debug for IssueToUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IssueToUser")
    }
}

pub(crate) fn issue_to_user<U: McpHolder>(id: i64, new: NewToken) -> Issuing {
    Box::pin(async move {
        let Some(user) = U::mcp_holder(USER, id).await? else {
            return Ok(None);
        };

        issue(&user, new).await.map(Some)
    })
}

fn expiry(name: &str) -> Expiry {
    match name {
        "month" => Expiry::Month,
        "year" => Expiry::Year,
        "never" => Expiry::Never,
        _ => Expiry::Quarter,
    }
}

/// Issue a token to a user and print it once.
#[command("mcp-access:issue-token")]
pub async fn issue_token(
    /// The user's id.
    user: i64,
    /// What the token is called, such as the client it is for.
    name: String,
    /// An area it reaches; repeat for more.
    #[arg(long = "area", required = true)]
    areas: Vec<String>,
    /// How long it works.
    #[arg(long, default_value = "quarter", value_parser = ["month", "quarter", "year", "never"])]
    expires: String,
    /// Let it only read.
    #[arg(long)]
    read_only: bool,
    console: &mut Console,
    issuing: Inject<IssueToUser>,
) -> laravel::Result<u8> {
    let new = NewToken {
        name,
        expiry: expiry(&expires),
        read_only,
        areas,
    };
    let Some(issued) = (issuing.0)(user, new).await? else {
        console.error(format!("There is no user {user}."));
        return Ok(1);
    };

    console.success(format!(
        "Token {} issued. Copy it now, it can't be shown again:",
        issued.token.id
    ));
    console.line(issued.plain);

    Ok(0)
}

/// List the tokens, newest first, of everyone or of one user.
#[command("mcp-access:tokens")]
pub async fn tokens(
    /// Only the tokens of the user with this id.
    #[arg(long)]
    user: Option<i64>,
    console: &mut Console,
) -> laravel::Result<()> {
    let mut query = McpToken::query().order_by(McpToken::id.desc());
    if let Some(user) = user {
        query = query
            .filter(McpToken::holder_type.eq(USER))
            .filter(McpToken::holder_id.eq(user));
    }
    let tokens = query.get().await?;

    console.table(
        ["Id", "Holder", "Name", "Areas", "Access", "Expires", "Last used"],
        tokens.iter().map(|token| {
            [
                token.id.to_string(),
                format!("{} {}", token.holder_type, token.holder_id),
                token.name.clone(),
                token.areas.0.join(", "),
                if token.read_only { "read" } else { "read, write" }.to_owned(),
                token.expires_at.map_or_else(|| "never".to_owned(), |at| at.to_string()),
                token.last_used_at.map_or_else(String::new, |at| at.to_string()),
            ]
        }),
    );

    Ok(())
}

/// Revoke a token: it stops working at once.
#[command("mcp-access:revoke-token")]
pub async fn revoke_token(
    /// The token's id, as `mcp-access:tokens` lists it.
    id: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    McpToken::find_or_fail(id).await?.delete().await?;

    console.success(format!("Token {id} revoked."));

    Ok(())
}

/// Show the latest entries of the MCP log.
#[command("mcp-access:log")]
pub async fn log(
    /// How many entries to show.
    #[arg(long, default_value_t = 50)]
    limit: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let entries = McpAction::query()
        .order_by(McpAction::id.desc())
        .limit(limit)
        .get()
        .await?;

    console.table(
        ["When", "Who", "Token", "Tool", "Outcome"],
        entries.iter().map(|entry| {
            [
                entry.created_at.to_string(),
                entry.holder_name.clone(),
                entry.token_name.clone(),
                entry.tool.clone(),
                serde_json::to_value(entry.outcome)
                    .ok()
                    .and_then(|outcome| outcome.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ]
        }),
    );

    Ok(())
}

/// Switch MCP on: the endpoint answers, and tokens work again.
#[command("mcp-access:enable")]
pub async fn enable(console: &mut Console) -> laravel::Result<()> {
    switch(true).await?;
    console.success("MCP is on.");

    Ok(())
}

/// Switch MCP off: the endpoint answers as a path that doesn't exist; tokens rest until it is on again.
#[command("mcp-access:disable")]
pub async fn disable(console: &mut Console) -> laravel::Result<()> {
    switch(false).await?;
    console.success("MCP is off.");

    Ok(())
}

async fn switch(enabled: bool) -> laravel::Result<()> {
    if enabled {
        feature::activate(endpoint).await
    } else {
        feature::deactivate(endpoint).await
    }
}
