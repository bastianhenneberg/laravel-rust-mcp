//! The package's one switch: whether the MCP endpoint answers.

use laravel::feature::flag;

/// The switch for MCP in the whole installation, stored application-wide under `mcp-access`, on unless switched off.
///
/// Off, the endpoint of [`routes`](crate::routes) answers `404`, as a path that doesn't exist, before it says anything
/// about a token, and pages offer no new tokens. Tokens are kept and work again once it is back on; the areas keep
/// their [states](crate::McpSettings). The pages of [`admin_routes`](crate::admin_routes) and
/// [`settings_routes`](crate::settings_routes) answer either way, so tokens can still be revoked and MCP switched on
/// again.
///
/// ```ignore
/// use laravel::feature;
///
/// feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
/// ```
#[flag(name = "mcp-access")]
pub fn endpoint() -> bool {
    true
}
