//! The settings page and `laravel mcp:ui`, which writes the package's pages into the application.
#![cfg(feature = "ui")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::User;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_mcp::{AreaState, McpSettings, McpToken, assert_ui_current};

#[laravel::test(app = common::create)]
async fn the_page_shows_the_switches(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    app.get("/admin/mcp/settings")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/mcp/Settings")
        .equals("enabled", true)
        .has_count("areas", 2)
        .equals("areas.0.name", "notes")
        .equals("areas.0.label", "Notes")
        .equals("states", json!(["on", "read_only", "off"]))
        .satisfies("action", |action: String| action.ends_with("/admin/mcp/settings"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_on_the_page_leads_back_to_it_with_a_toast(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    // As Inertia's router sends it: a JSON body from a page that wants a page back...
    app.put("/admin/mcp/settings")
        .acting_as(&ada)
        .json(json!({ "enabled": true, "areas": { "admin": "off" } }))
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/mcp/Settings")
        .equals("areas.1.state", "off")
        .flash("toast", json!({ "type": "success", "message": "mcp.settings.saved" }));

    assert_eq!(McpSettings::current().await?.areas.get("admin"), Some(&AreaState::Off));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_token_pages_render_in_the_browser(app: Application) -> laravel::Result<()> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    ada.token(&["notes"], false).await?;

    app.get("/oversight/mcp/tokens")
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp/Tokens")
        .has_count("tokens", 1)
        .equals("tokens.0.holder.name", "Ada")
        .equals("statuses", json!(["connected", "idle", "expired"]))
        .satisfies("log", |log: String| log.ends_with("/oversight/mcp/actions"));
    app.get("/oversight/mcp/actions")
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp/Actions")
        .has_count("actions", 0)
        .satisfies("token_list", |list: String| list.ends_with("/oversight/mcp/tokens"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_in_the_browser_leads_back_with_a_toast(app: Application) -> laravel::Result<()> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    ada.token(&["notes"], false).await?;
    ada.token(&["notes"], false).await?;
    let first = McpToken::query().order_by(McpToken::id.asc()).first_or_fail().await?;

    app.delete(format!("/oversight/mcp/tokens/{}", first.id))
        .acting_as(&olga)
        .header("accept", "text/html, application/xhtml+xml")
        .header("referer", "http://localhost/oversight/mcp/tokens")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/mcp/Tokens")
        .has_count("tokens", 1)
        .flash("toast", json!({ "type": "success", "message": "mcp.tokens.revoked" }));
    app.delete(format!("/oversight/mcp/holders/user:{}/tokens", ada.id))
        .acting_as(&olga)
        .header("accept", "text/html, application/xhtml+xml")
        .header("referer", "http://localhost/oversight/mcp/tokens")
        .follow_redirects()
        .await
        .assert_inertia()
        .has_count("tokens", 0)
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp.tokens.revoked_all", "replace": { "count": 1 } }),
        );

    Ok(())
}

/// The shadcn/ui components the pages use, as an application that has them keeps them.
const SHADCN: [&str; 9] = [
    "badge",
    "button",
    "checkbox",
    "dialog",
    "field",
    "input",
    "label",
    "radio-group",
    "switch",
];

fn base_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn in_folder(name: &str) -> Application {
    common::configure()
        .with_envs([("APP_BASE_PATH", base_path(name).to_string_lossy().into_owned())])
        .create()
}

fn with_shadcn() -> Application {
    in_folder("mcp-ui")
}

fn without_switches() -> Application {
    in_folder("mcp-ui-without-switches")
}

fn shadcn_components(js: &Path, names: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(js.join("components/ui"))?;
    for name in names {
        fs::write(js.join(format!("components/ui/{name}.tsx")), "export {};")?;
    }

    Ok(())
}

#[laravel::test(app = with_shadcn)]
async fn the_command_writes_the_pages_and_replaces_an_older_copy(app: Application) -> laravel::Result<()> {
    let js = base_path("mcp-ui").join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let left_over = js.join("vendor/mcp/Removed.tsx");
    fs::create_dir_all(left_over.parent().expect("a folder"))?;
    fs::write(&left_over, "export {};")?;
    fs::write(js.join("app.tsx"), "// the application's own")?;

    app.command("mcp:ui").await.assert_successful();

    assert!(!left_over.exists());
    assert_eq!(fs::read_to_string(js.join("app.tsx"))?, "// the application's own");
    let index = fs::read_to_string(js.join("pages/vendor/mcp/Settings.tsx"))?;
    assert!(index.starts_with("// Generated by laravel-rust-mcp "), "{index}");
    assert_ui_current(&js);

    fs::write(js.join("vendor/mcp/i18n.ts"), "// changed by hand")?;
    let outdated = std::panic::catch_unwind(|| assert_ui_current(&js)).expect_err("a changed file");
    let message = outdated.downcast_ref::<String>().expect("a message");
    assert!(message.contains("vendor/mcp/i18n.ts"), "{message}");
    assert!(message.ends_with("Run `laravel mcp:ui`."), "{message}");

    Ok(())
}

#[laravel::test(app = without_switches)]
async fn the_command_names_the_missing_shadcn_components_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let js = base_path("mcp-ui-without-switches").join("resources/js");
    shadcn_components(
        &js,
        &["badge", "button", "checkbox", "dialog", "field", "input", "label"],
    )?;

    app.command("mcp:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("radio-group, switch")
        .assert_error_output_contains("`npx shadcn@latest add radio-group switch`");

    assert!(!js.join("pages/vendor/mcp").exists());

    Ok(())
}
