//! MCP for Laravel for Rust applications, where every client signs in with a personal token that acts as its user.
//!
//! A token never does more than its user: it reaches only the [areas](Area) its owner chose, and among those only
//! what the user may do there themselves, which the application decides through [`McpHolder`]. Each [`Tool`] does
//! what a page of the application does, through the same code.
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

pub mod administration;
mod area;
mod audit;
mod commands;
mod menu;
pub mod oversight;
mod server;
mod settings;
mod switch;
mod token;
mod tool;
#[cfg(feature = "ui")]
mod ui;

use std::marker::PhantomData;
use std::sync::Arc;

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

pub use administration::SwitchedSettings;
pub use area::{Area, Areas, McpHolder, OfferedArea, USER};
pub use audit::{McpAction, Outcome, SecretFields, Source, prune, record_from_browser};
pub use menu::{MenuItem, menu};
pub use oversight::actions::ListedAction;
pub use oversight::{Asking, Described, Holder, HolderIds, McpAdministration, OwnTokens, Revoked, Visible};
pub use server::LookupLimit;
pub use settings::{AreaState, McpSettings};
pub use switch::endpoint;
pub use token::{
    AREA_CLOSED, AREAS_REQUIRED, CONNECTED_WITHIN_MINUTES, Expiry, Issued, ListedToken, McpToken, NAME_INVISIBLE,
    NewToken, TOO_MANY_TOKENS, TokenLimit, has_tokens, issue, revoke_all_of, tokens_of,
};
pub use tool::{ARGUMENTS_UNREADABLE, Called, Effect, McpRequest, Tool, Tools, arguments};
#[cfg(feature = "ui")]
pub use ui::assert_ui_current;

laravel::db::migrations!(fn migrations = "database/migrations");

/// The messages of the package's own errors, each with a name to translate it under, such as
/// `validation.mcp_access_area_closed`.
///
/// Translate them by these names, not by their English text, which may change in a patch release; a message added
/// later joins the list.
pub const MESSAGES: &[(&str, &str)] = &[
    ("mcp_access_areas_required", AREAS_REQUIRED),
    ("mcp_access_area_closed", AREA_CLOSED),
    ("mcp_access_too_many_tokens", TOO_MANY_TOKENS),
    ("mcp_access_arguments_unreadable", ARGUMENTS_UNREADABLE),
    ("mcp_access_name_invisible", NAME_INVISIBLE),
];

/// Registers the package's tables, the application's [areas](Area) and its [tools](Tool) for users of type `U`;
/// add it in the app's `with_providers`.
pub struct McpAccessServiceProvider<U: McpHolder + 'static> {
    areas: Areas,
    tools: Tools<U>,
    secrets: SecretFields,
    token_limit: TokenLimit,
    lookup_limit: LookupLimit,
    administration: oversight::Administration,
    user: PhantomData<fn() -> U>,
}

impl<U: McpHolder + 'static> McpAccessServiceProvider<U> {
    /// The provider for an application whose tokens may be limited to these areas, in the order its pages show
    /// them, and whose clients may use these tools, in the order they are listed.
    #[must_use]
    pub fn new(areas: impl IntoIterator<Item = Area>, tools: impl IntoIterator<Item = Arc<dyn Tool<U>>>) -> Self {
        Self {
            areas: Areas::new(areas),
            tools: Tools::new(tools),
            secrets: SecretFields::default(),
            token_limit: TokenLimit::DEFAULT,
            lookup_limit: LookupLimit::DEFAULT,
            administration: oversight::Administration::nobody(),
            user: PhantomData,
        }
    }

    /// Keeps fields whose name contains one of `names`, without regard to case, out of the MCP log, besides the
    /// passwords, keys, tokens and the like every application's log leaves out: such as `iban` for an application
    /// that keeps bank details.
    #[must_use]
    pub fn secret_fields(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.secrets = SecretFields::new(names);
        self
    }

    /// Lets each holder have at most `count` working tokens at once instead of [`TokenLimit::DEFAULT`].
    #[must_use]
    pub fn max_tokens_per_holder(mut self, count: u64) -> Self {
        self.token_limit = TokenLimit(count);
        self
    }

    /// Looks up at most `count` tokens from one address at once instead of [`LookupLimit::DEFAULT`]: more at the same
    /// moment get `429`, working ones too.
    #[must_use]
    pub fn max_lookups_at_once(mut self, count: u32) -> Self {
        self.lookup_limit = LookupLimit(count);
        self
    }

    /// Answers through `administration` whose tokens and log entries the people behind
    /// [`admin_routes`] may see, and whose tokens they may revoke. Without it, they see none.
    #[must_use]
    pub fn administered_by(mut self, administration: impl McpAdministration) -> Self {
        self.administration = oversight::Administration::of(administration);
        self
    }
}

impl<U: McpHolder + 'static> std::fmt::Debug for McpAccessServiceProvider<U> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpAccessServiceProvider")
            .field("areas", &self.areas)
            .field("tools", &self.tools)
            .field("secrets", &self.secrets)
            .field("token_limit", &self.token_limit)
            .field("lookup_limit", &self.lookup_limit)
            .field("administration", &self.administration)
            .finish()
    }
}

impl<U: McpHolder + 'static> ServiceProvider for McpAccessServiceProvider<U> {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        app.instance(commands::IssueToUser(commands::issue_to_user::<U>));
        app.instance(self.areas.clone());
        app.instance(self.tools.clone());
        app.instance(self.secrets.clone());
        app.instance(self.token_limit);
        app.instance(self.lookup_limit);
        app.instance(self.administration.clone());
        app.instance(oversight::WritingTools(oversight::writing_tools::<U>));
    }
}

/// The MCP endpoint, `POST /mcp`, for users of type `U`. Mount it among the application's API routes, which keep
/// no session and check no CSRF token: a client signs in with its token on every request.
///
/// ```ignore
/// routing.api(|route| laravel_rust_mcp_access::routes::<User>(route)).api_prefix("");
/// ```
pub fn routes<U: McpHolder + 'static>(route: &mut Router) {
    route
        .post("/mcp", server::serve::<U>)
        .middleware(switch::WhileSwitchedOn)
        .middleware(LimitBody::bytes(256 * 1024));
}

/// The pages for whoever looks after MCP: everyone's tokens at `/mcp/tokens`, and the log at `/mcp/actions`.
///
/// They also revoke one token, or all of a holder's. What each person sees there and may revoke, the application
/// answers through [`McpAdministration`].
///
/// Mount them among the application's web routes, under the prefix and behind the guard you choose; they answer
/// JSON to a client that asks for it, and without the `ui` feature to every client.
///
/// ```ignore
/// routing.web(|route| {
///     route
///         .prefix("/administration")
///         .middleware(RequirePermission::<User>::new(MANAGE_MCP))
///         .group(laravel_rust_mcp_access::admin_routes);
/// });
/// ```
pub fn admin_routes(route: &mut Router) {
    route.get("/mcp/tokens", oversight::tokens::index);
    route.delete("/mcp/tokens/{mcp_token}", oversight::tokens::destroy);
    route.delete("/mcp/holders/{kind}/{id}/tokens", oversight::tokens::revoke_all);
    route.get("/mcp/actions", oversight::actions::index);
}

/// The settings page, `/mcp/settings`, which switches MCP and its areas for the whole installation.
///
/// Mount it among the application's web routes, under the prefix and behind the guard you choose, usually a stricter
/// one than [`admin_routes`]'s; it answers JSON to a client that asks for it, and without the `ui` feature to every
/// client.
///
/// ```ignore
/// routing.web(|route| {
///     route
///         .prefix("/super-admin")
///         .middleware(ensure_super_admin)
///         .group(laravel_rust_mcp_access::settings_routes);
/// });
/// ```
pub fn settings_routes(route: &mut Router) {
    route.get("/mcp/settings", administration::show);
    route.put("/mcp/settings", administration::update);
}
