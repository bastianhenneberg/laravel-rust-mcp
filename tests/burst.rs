//! Guesses sent at once, counted by the queries they cost. Its own binary, as `db::listen` hears every query.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::User;
use laravel::task;
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn guesses_sent_at_once_are_looked_up_only_up_to_the_limit(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = ada.token(&["notes"], false).await?;
    let id = token.split('_').nth(1).unwrap().to_owned();
    let lookups = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&lookups);
    laravel::db::listen(move |query| {
        if query.sql.starts_with("select") && query.sql.contains(r#"from "mcp_tokens""#) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    let mut sent: Vec<String> = (0..199).map(|n| format!("cm_{id}_wrong{n}")).collect();
    sent.push(token.clone());
    let statuses: Vec<(bool, u16)> = task::map(sent, 200, async |plain: String| {
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let response = app
            .post("/mcp")
            .header("authorization", format!("Bearer {plain}"))
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "ping")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": { "_meta": meta } }))
            .await;
        Ok::<_, laravel::Error>((plain == token, response.status().as_u16()))
    })
    .await?;

    // Each token takes its place before it is looked up, so no more than the limit cost a query. Which ones get a place
    // is up to the order in which they reach it: the working token may be among them and give its place back, which a
    // guess still waiting may take, or it waits like a guess...
    let count = |wanted: (bool, u16)| statuses.iter().filter(|&&sent| sent == wanted).count();
    let failed = count((false, 401));
    let real_got_in = count((true, 200));
    assert_eq!(count((true, 429)) + real_got_in, 1, "{statuses:?}");
    assert!(failed + real_got_in >= 30 && failed <= 30, "{statuses:?}");
    assert_eq!(count((false, 429)), 199 - failed, "{statuses:?}");
    assert_eq!(lookups.load(Ordering::SeqCst), failed + real_got_in);

    Ok(())
}
