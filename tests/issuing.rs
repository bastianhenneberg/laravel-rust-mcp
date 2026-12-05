//! How issuing keeps a holder within the limit when several requests issue at once. Its own binary, as `db::listen`
//! hears every query of the process.

mod common;

use std::sync::{Arc, Mutex};

use common::User;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Expiry, NewToken, issue};

#[laravel::test(app = common::create)]
async fn issuing_counts_under_a_lock_on_the_holders_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let new = || NewToken {
        name: "Laptop".to_owned(),
        expiry: Expiry::Quarter,
        read_only: false,
        areas: vec!["notes".to_owned()],
    };
    issue(&ada, new()).await?;
    let sent = Arc::new(Mutex::new(Vec::<String>::new()));
    let heard = Arc::clone(&sent);
    laravel::db::listen(move |query| heard.lock().unwrap().push(query.sql.to_lowercase()));

    issue(&ada, new()).await?;

    // In one transaction, the lock first: anything else in it would count without waiting for the others, and
    // `skip locked` or `nowait` would let a request count without the tokens being made...
    let sent = sent.lock().unwrap().clone();
    let [begin, lock, count, insert, commit] = sent.as_slice() else {
        panic!("{sent:#?}");
    };
    assert_eq!((begin.as_str(), commit.as_str()), ("begin", "commit"));
    assert!(
        lock.starts_with(
            r#"select "mcp_tokens"."id" from "mcp_tokens" where "mcp_tokens"."holder_type" = $1 and "mcp_tokens"."holder_id" = $2"#
        ),
        "{lock}"
    );
    assert!(
        lock.ends_with(r#" order by "mcp_tokens"."id" asc for update"#),
        "{lock}"
    );
    assert!(
        count.starts_with(r#"select count(*) as "aggregate" from "mcp_tokens" where"#),
        "{count}"
    );
    assert!(insert.starts_with(r#"insert into "mcp_tokens""#), "{insert}");

    Ok(())
}
