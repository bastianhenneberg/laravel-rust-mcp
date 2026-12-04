//! The settings for whoever looks after MCP: the switch for the whole installation and the state of each area.

mod common;

use common::User;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_mcp::{AreaState, McpSettings, menu};

async fn admin() -> laravel::Result<User> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    Ok(ada)
}

#[laravel::test(app = common::create)]
async fn only_the_guard_the_application_chose_lets_anyone_in(app: Application) -> laravel::Result<()> {
    let bob = User::named("Bob").await?;

    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_forbidden();
    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&bob)
        .json(json!({ "enabled": false }))
        .await
        .assert_forbidden();

    assert!(McpSettings::current().await?.enabled);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_switches_are_read_as_json(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_json(json!({
            "enabled": true,
            "areas": [
                { "name": "notes", "label": "Notes", "state": "on" },
                { "name": "admin", "label": "Administration", "state": "on" },
            ],
        }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_stores_only_what_differs_from_on_for_areas_that_exist(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({
            "enabled": false,
            "areas": { "notes": "read_only", "admin": "on", "gone": "off" },
        }))
        .await
        .assert_ok()
        .assert_json_path("enabled", false)
        .assert_json_path("areas.0.state", "read_only");

    let stored = McpSettings::current().await?;
    assert!(!stored.enabled);
    assert_eq!(
        stored.areas.into_iter().collect::<Vec<_>>(),
        [("notes".to_owned(), AreaState::ReadOnly)]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_state_no_area_can_have_is_refused(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": "yes", "areas": { "notes": "half" } }))
        .await
        .assert_unprocessable();

    assert_eq!(McpSettings::current().await?, McpSettings::default());

    Ok(())
}

#[laravel::test(app = common::create)]
fn the_menu_names_the_settings_page_where_it_is_mounted(_app: Application) -> laravel::Result<()> {
    let [settings] = menu()?.try_into().expect("one page");

    assert_eq!(settings.label, "mcp.settings.title");
    assert!(settings.href.ends_with("/admin/mcp/settings"), "{}", settings.href);
    assert_eq!(settings.flag, "mcp");

    Ok(())
}
