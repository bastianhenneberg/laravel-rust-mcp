//! MCP for Laravel for Rust applications, where every client signs in with a personal token that acts as its user.
//!
//! A token never does more than its user: it reaches only the [areas](Area) its owner chose, and among those only
//! what the user may do there themselves, which the application decides through [`McpUser`].
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

mod area;
mod token;

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub use area::{Area, Areas, McpUser};
pub use token::{AREA_CLOSED, AREAS_REQUIRED, Expiry, Issued, ListedToken, McpToken, NewToken, issue, tokens_of};

/// Registers the package's tables and the application's [areas](Area); add it in the app's `with_providers`.
#[derive(Debug)]
pub struct McpServiceProvider {
    areas: Areas,
}

impl McpServiceProvider {
    /// The provider for an application whose tokens may be limited to these areas, in the order its pages show them.
    #[must_use]
    pub fn new(areas: impl IntoIterator<Item = Area>) -> Self {
        Self {
            areas: Areas::new(areas),
        }
    }
}

impl ServiceProvider for McpServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(laravel::db::migrations!("database/migrations"));
        app.instance(self.areas.clone());
    }
}
