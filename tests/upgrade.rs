//! The upgrade from 0.1: the tokens and the log as 0.1 kept them, moved by the migration that makes them API tokens.

mod common;

#[path = "../database/migrations/2026_12_03_160000_create_mcp_actions_table.rs"]
mod create_mcp_actions;
#[path = "../database/migrations/2026_12_03_150000_create_mcp_tokens_table.rs"]
mod create_mcp_tokens;
#[path = "../database/migrations/2026_12_04_090000_mcp_holders.rs"]
mod mcp_holders;
#[path = "../database/migrations/2026_12_05_100000_mcp_tokens_become_api_tokens.rs"]
mod upgrade;

use std::fmt;
use std::sync::{Arc, Mutex};

use common::{Area, Overseers, User};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::{Access, McpAction, Origin, Outcome, access_of, reaches};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The application after the upgrade, which still takes the tokens 0.1 issued.
fn upgraded() -> Application {
    common::configure_tokens(
        |provider| provider.administered_by(Overseers),
        common::api_tokens().accept_tokens_without_checksum(),
    )
    .create()
}

/// Back to the tables of 0.1, empty.
async fn as_in_0_1() -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.schema().drop("mcp_token_clients").await?;
        tx.schema().drop("mcp_actions").await?;
        create_mcp_tokens::migrate(tx).await?;
        create_mcp_actions::migrate(tx).await?;
        mcp_holders::migrate(tx).await
    })
    .await
}

struct OldToken {
    id: i64,
    name: String,
    plain: String,
}

/// A token as 0.1 issued it: `cm_<id>_<secret>`, the secret's SHA-256 stored in hex.
async fn old_token(
    holder: &User,
    name: &str,
    areas: Value,
    read_only: bool,
    expires_at: Option<Timestamp>,
    last_client: Option<&str>,
) -> laravel::Result<OldToken> {
    let secret = format!("{name:a>40}");
    let hash = Sha256::digest(secret.as_bytes())
        .iter()
        .fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"));
    let (holder_id, now) = (holder.id, laravel::now().timestamp());
    let id = db::query!(
        "INSERT INTO mcp_tokens (id, holder_type, holder_id, name, secret_hash, read_only, areas, expires_at,
            last_used_at, last_client, created_at, updated_at)
        VALUES (DEFAULT, 'user', {holder_id}, {name},
            {hash}, {read_only}, {areas}, {expires_at}, {now}, {last_client}, {now}, {now})
        RETURNING id"
    )
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::Error::msg("The token got no id."))?;

    Ok(OldToken {
        id,
        name: name.to_owned(),
        plain: format!("cm_{id}_{secret}"),
    })
}

/// Revokes `token` as 0.1 did, by deleting it.
async fn revoked(token: &OldToken) -> laravel::Result<()> {
    let id = token.id;
    db::query!("DELETE FROM mcp_tokens WHERE id = {id}").statement().await?;

    Ok(())
}

async fn old_entry(holder: &User, token: Option<&OldToken>, source: &str, arguments: Value) -> laravel::Result<i64> {
    let (holder_id, name) = (holder.id, holder.name.clone());
    let token_id = token.map(|token| token.id);
    let token_name = token.map_or_else(|| "Laptop".to_owned(), |token| token.name.clone());
    let now = laravel::now().timestamp();
    let id = db::query!(
        "INSERT INTO mcp_actions (holder_type, holder_id, holder_name, token_id, token_name, tool, arguments, outcome,
            source, created_at)
        VALUES ('user', {holder_id}, {name}, {token_id}, {token_name}, 'notes_add', {arguments}, 'done', {source},
            {now})
        RETURNING id"
    )
    .insert_returning_id()
    .await?;

    id.ok_or_else(|| laravel::Error::msg("The entry got no id."))
}

/// The warnings logged while it is the default subscriber.
#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl Warnings {
    fn logged(&self) -> Vec<String> {
        self.0.lock().map_or_default(|lines| lines.clone())
    }
}

impl tracing::Subscriber for Warnings {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        let mut fields = Vec::new();
        event.record(&mut |field: &tracing::field::Field, value: &dyn fmt::Debug| {
            fields.push(format!("{}={value:?}", field.name()));
        });
        if let Ok(mut lines) = self.0.lock() {
            lines.push(fields.join(" "));
        }
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// Moves the tables of 0.1 over, as `laravel migrate` does, and returns what it warned about.
async fn upgrade() -> laravel::Result<Vec<String>> {
    let warnings = Warnings::default();
    let listening = tracing::subscriber::set_default(warnings.clone());
    db::transaction(async |tx| upgrade::migrate(tx).await).await?;
    drop(listening);

    Ok(warnings.logged())
}

/// What the migration logs when it fails after doing all its work, and so rolls back.
async fn upgrade_rolled_back() -> Vec<String> {
    let warnings = Warnings::default();
    let listening = tracing::subscriber::set_default(warnings.clone());
    let failed = db::transaction(async |tx| {
        upgrade::migrate(tx).await?;
        Err::<(), _>(laravel::abort(500))
    })
    .await;
    drop(listening);
    assert!(failed.is_err());

    warnings.logged()
}

async fn call(app: &Application, plain: &str, tool: &str) -> TestResponse {
    let arguments = if tool == "notes_add" {
        json!({ "body": "Milk" })
    } else {
        json!({})
    };
    app.post("/mcp")
        .header("authorization", format!("Bearer {plain}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }))
        .await
}

async fn ping(app: &Application, plain: &str) -> TestResponse {
    app.post("/mcp")
        .header("authorization", format!("Bearer {plain}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await
}

fn tool_names(response: &TestResponse) -> Vec<String> {
    response.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

#[laravel::test(app = upgraded)]
async fn tokens_of_0_1_keep_working_as_api_tokens_with_the_same_reach(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let olga = User::named("Olga").await?;
    // An API token the application issued before it upgraded, under an id an MCP token has, too...
    let earlier = ada.create_token("Deploy").abilities([common::NOTES]).await?;
    as_in_0_1().await?;
    let in_a_month = laravel::now().plus(30.days()).timestamp();
    let yesterday = laravel::now().minus(1.days()).timestamp();
    let clashing = old_token(&ada, "Clashing", json!(["notes"]), false, None, None).await?;
    assert_eq!(clashing.id, earlier.token.id);
    let forever = old_token(
        &ada,
        "Forever",
        json!(["notes"]),
        false,
        None,
        Some("claude-code 2.1.0"),
    )
    .await?;
    let reading = old_token(&ada, "Reading", json!(["notes"]), true, Some(in_a_month), None).await?;
    let expired = old_token(&ada, "Expired", json!(["notes"]), false, Some(yesterday), None).await?;
    let gone = old_token(&ada, "Gone", json!(["notes"]), false, None, None).await?;
    revoked(&gone).await?;

    // A run that rolls back changes nothing, so it warns of nothing...
    assert_eq!(upgrade_rolled_back().await, Vec::<String>::new());
    let warnings = upgrade().await?;

    // Each warning counts what changed for the holders, once it has...
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("never_expired=1"), "{warnings:?}");
    assert!(warnings[1].contains("left_behind=1"), "{warnings:?}");

    // The tokens are API tokens under their ids, their areas abilities, writing one of them...
    let forever_now = ApiToken::find_or_fail(forever.id).await?;
    assert!(reaches(&ada, &forever_now, Area::Notes).await?);
    assert_eq!(access_of(&forever_now), Access::ReadWrite);
    let days = (forever_now.expires_at.as_second() - laravel::now().timestamp().as_second() + 60) / 86_400;
    assert_eq!(
        days, 365,
        "a token that never expired works for the longest an API token may"
    );
    let reading_now = ApiToken::find_or_fail(reading.id).await?;
    assert_eq!(access_of(&reading_now), Access::Read);
    assert_eq!(reading_now.expires_at.as_second(), in_a_month.as_second());
    // ...an API token that had the id stays as it was...
    let earlier_now = ApiToken::find_or_fail(earlier.token.id).await?;
    assert_eq!(earlier_now.name, "Deploy");
    assert_eq!(ApiToken::query().count().await?, 4);
    assert!(ApiToken::query().find(gone.id).await?.is_none());

    // ...and they work with the plain text 0.1 showed, as far as they reached before...
    let listed = ping(&app, &forever.plain).await;
    listed.assert_ok();
    assert_eq!(tool_names(&listed), ["notes_list", "notes_add"]);
    assert_eq!(tool_names(&ping(&app, &reading.plain).await), ["notes_list"]);
    ping(&app, &clashing.plain).await.assert_unauthorized();
    ping(&app, &expired.plain).await.assert_unauthorized();
    ping(&app, &gone.plain).await.assert_unauthorized();
    ping(&app, earlier.plain_text_token.expose()).await.assert_ok();
    // ...while only a token issued without a checksum may come without one: a new one cut short is turned away...
    let new = olga.create_token("New").abilities([common::NOTES]).await?;
    let plain = new.plain_text_token.expose();
    ping(&app, plain).await.assert_ok();
    ping(&app, &plain[..plain.len() - 6]).await.assert_unauthorized();

    // ...remembering the client that used them last...
    let oversight = app
        .get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .json();
    let clients: Vec<&Value> = oversight["tokens"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|token| token["id"] == forever.id)
        .map(|token| &token["last_client"])
        .collect();
    assert_eq!(clients, [&json!("claude-code 2.1.0")]);

    // The old table is gone, and the next API token gets an id beyond every old one, the revoked one too.
    let dropped = db::table("mcp_tokens").count().await.unwrap_err();
    assert!(format!("{dropped:?}").contains("mcp_tokens"), "{dropped:?}");
    assert!(new.token.id > gone.id, "{} after {}", new.token.id, gone.id);

    Ok(())
}

#[laravel::test(app = upgraded)]
async fn the_log_of_0_1_keeps_where_each_entry_came_from(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let olga = User::named("Olga").await?;
    let earlier = ada.create_token("Deploy").abilities([common::NOTES]).await?;
    as_in_0_1().await?;
    let clashing = old_token(&ada, "Clashing", json!(["notes"]), false, None, None).await?;
    assert_eq!(clashing.id, earlier.token.id);
    let forever = old_token(&ada, "Forever", json!(["notes"]), false, None, None).await?;
    let called = old_entry(
        &ada,
        Some(&forever),
        "mcp",
        json!({ "body": "Milk", "by": "the client chose it" }),
    )
    .await?;
    let clashed = old_entry(&ada, Some(&clashing), "mcp", json!({})).await?;
    let by_olga = old_entry(
        &ada,
        None,
        "web",
        json!({ "by": { "kind": "user", "id": olga.id, "name": "Olga" }, "name": "New" }),
    )
    .await?;
    let before_kinds = old_entry(&ada, None, "web", json!({ "by": { "id": olga.id, "name": "Olga" } })).await?;
    let unrecorded = old_entry(&ada, None, "web", json!(["New"])).await?;

    upgrade().await?;

    // The log tells calls of a token from changes in the browser, and a token that couldn't move no longer...
    let origin = async |id: i64| McpAction::find_or_fail(id).await.map(|action| action.origin());
    assert_eq!(
        origin(called).await?,
        Origin::Token {
            id: Some(forever.id),
            name: "Forever".to_owned()
        }
    );
    assert_eq!(
        McpAction::find_or_fail(called).await?.arguments.0,
        json!({ "body": "Milk", "by": "the client chose it" })
    );
    assert_eq!(
        origin(clashed).await?,
        Origin::Token {
            id: None,
            name: "Clashing".to_owned()
        }
    );
    for entry in [by_olga, before_kinds] {
        let Origin::Browser { by, name } = origin(entry).await? else {
            panic!("{entry} was made in the browser");
        };
        assert_eq!((by.kind.as_str(), by.id, name.as_str()), ("user", olga.id, "Olga"));
        assert!(McpAction::find_or_fail(entry).await?.arguments.0.get("by").is_none());
    }
    // An entry that kept no one isn't put down to its holder...
    assert_eq!(origin(unrecorded).await?, Origin::Unrecorded);
    assert_eq!(McpAction::find_or_fail(unrecorded).await?.arguments.0, json!(["New"]));

    Ok(())
}

#[laravel::test(app = upgraded)]
async fn a_token_of_0_1_does_exactly_what_it_did(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let mut root = User::named("Root").await?;
    update!(root { is_admin: true }).await?;
    as_in_0_1().await?;
    let tokens = [
        (
            old_token(&ada, "Writing", json!(["notes"]), false, None, None).await?,
            vec!["notes_list", "notes_add"],
        ),
        (
            old_token(&ada, "Reading", json!(["notes"]), true, None, None).await?,
            vec!["notes_list"],
        ),
        // Ada never reached the administration, whatever her token named...
        (
            old_token(&ada, "Hoping", json!(["notes", "admin"]), false, None, None).await?,
            vec!["notes_list", "notes_add"],
        ),
        (
            old_token(&root, "Admin", json!(["admin"]), false, None, None).await?,
            vec!["admin_users_count", "admin_request_shown"],
        ),
    ];
    upgrade().await?;

    let every = ["notes_list", "notes_add", "admin_users_count", "admin_request_shown"];
    for (token, reached) in &tokens {
        assert_eq!(tool_names(&ping(&app, &token.plain).await), *reached, "{}", token.name);
        for tool in every {
            let answer = call(&app, &token.plain, tool).await;
            answer.assert_ok();
            let refused = answer.json()["error"]["message"] == format!("Unknown tool: {tool}");
            assert_eq!(refused, !reached.contains(&tool), "{} calling {tool}", token.name);
        }
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_keeps_either_a_token_or_who_made_the_change(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let row = |token_name: Option<&str>, by_name: Option<&str>| {
        let (holder_id, token_name, by_name) = (ada.id, token_name.map(str::to_owned), by_name.map(str::to_owned));
        let by_id = by_name.as_ref().map(|_| ada.id);
        let by_type = by_name.as_ref().map(|_| "user");
        async move {
            create!(McpAction {
                holder_type: "user".to_owned(),
                holder_id,
                holder_name: "Ada".to_owned(),
                token_name,
                by_type: by_type.map(str::to_owned),
                by_id,
                by_name,
                tool: "notes_add".to_owned(),
                arguments: Json(json!({})),
                outcome: Outcome::Done,
                created_at: laravel::now().timestamp(),
            })
            .await
        }
    };

    row(Some("Laptop"), None).await?;
    row(None, Some("Ada")).await?;
    // Kept by 0.1 without who made it...
    row(None, None).await?;
    let half = create!(McpAction {
        holder_type: "user".to_owned(),
        holder_id: ada.id,
        holder_name: "Ada".to_owned(),
        by_name: Some("Ada".to_owned()),
        tool: "notes_add".to_owned(),
        arguments: Json(json!({})),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await;
    for refused in [row(Some("Laptop"), Some("Ada")).await, half] {
        let refused = refused.unwrap_err();
        assert!(
            format!("{refused:?}").contains("mcp_actions_origin_check"),
            "{refused:?}"
        );
    }
    assert_eq!(McpAction::query().count().await?, 3);

    Ok(())
}
