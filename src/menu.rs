//! The package's pages for the application's menu, as data: where they show up is the application's decision.

use laravel::prelude::*;
use serde::Serialize;

/// A page of the package an application may list in its menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MenuItem {
    /// The key of its name in the package's wording, such as `mcp.settings.title`.
    pub label: &'static str,
    /// Where it is, as the application mounted [`admin_routes`](crate::admin_routes).
    pub href: String,
    /// The flag the page switches: `mcp`, stored as [`McpSettings`](crate::McpSettings). The page answers while it is
    /// off, so MCP can be switched on again.
    pub flag: &'static str,
}

/// The pages of the package, in menu order. Who may open them is the application's to check, with the permission it
/// guards [`admin_routes`](crate::admin_routes) with.
///
/// # Errors
///
/// When [`admin_routes`](crate::admin_routes) aren't mounted.
pub fn menu() -> laravel::Result<Vec<MenuItem>> {
    Ok(vec![MenuItem {
        label: "mcp.settings.title",
        href: route!(crate::administration::show)?,
        flag: "mcp",
    }])
}
