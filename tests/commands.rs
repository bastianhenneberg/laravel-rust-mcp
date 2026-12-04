//! The console commands, which look after MCP without any page.

mod common;

use common::User;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{AreaState, McpSettings, McpToken};

#[laravel::test(app = common::create)]
async fn a_token_is_issued_listed_and_revoked(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.command(&format!(
        "mcp-access:issue-token {} Laptop --area notes --read-only --expires month",
        ada.id
    ))
    .await
    .assert_successful()
    .assert_output_contains("cm_");
    let token = McpToken::query().first_or_fail().await?;
    assert_eq!(
        (token.holder_id, token.name.as_str(), token.read_only),
        (ada.id, "Laptop", true)
    );
    assert_eq!(token.areas.0, ["notes"]);
    assert!(token.expires_at.is_some());

    app.command(&format!("mcp-access:tokens --user {}", ada.id))
        .await
        .assert_successful()
        .assert_output_contains("Laptop")
        .assert_output_contains("notes");

    app.command(&format!("mcp-access:revoke-token {}", token.id))
        .await
        .assert_successful();
    app.assert_model_missing(&token).await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_reaches_no_more_than_its_user_and_needs_a_user(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.command(&format!("mcp-access:issue-token {} Laptop --area admin", ada.id))
        .await
        .assert_failed();
    app.command("mcp-access:issue-token 999 Laptop --area notes")
        .await
        .assert_failed()
        .assert_error_output_contains("There is no user 999.");
    app.command(&format!("mcp-access:issue-token {} Laptop", ada.id))
        .await
        .assert_failed();
    app.command("mcp-access:revoke-token 999").await.assert_failed();
    assert_eq!(McpToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn mcp_is_switched_off(app: Application) -> laravel::Result<()> {
    app.command("mcp-access:disable").await.assert_successful();

    assert!(!McpSettings::current().await?.enabled);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn mcp_is_switched_on_again_with_its_areas_as_they_were(app: Application) -> laravel::Result<()> {
    let areas = [("notes".to_owned(), AreaState::ReadOnly)].into();
    McpSettings { enabled: true, areas }.save().await?;

    app.command("mcp-access:disable").await.assert_successful();
    app.command("mcp-access:enable").await.assert_successful();

    // Settings are read once per request: this is the first read here.
    assert_eq!(
        McpSettings::current().await?,
        McpSettings {
            enabled: true,
            areas: [("notes".to_owned(), AreaState::ReadOnly)].into()
        }
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_lists_the_latest_calls(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&["notes"], false).await?;
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "notes_add", "arguments": { "body": "Milk" } },
        }))
        .await
        .assert_ok();

    app.command("mcp-access:log")
        .await
        .assert_successful()
        .assert_output_contains("notes_add")
        .assert_output_contains("done");

    Ok(())
}
