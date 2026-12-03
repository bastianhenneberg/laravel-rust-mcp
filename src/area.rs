use std::future::Future;

use laravel::auth::Authenticatable;
use laravel::validation::InvalidInput;
use serde::Serialize;

/// A part of the application that a token may be limited to, such as `users`, declared in code like a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Area {
    /// The stable key stored with each token, such as `users`.
    pub name: &'static str,
    /// What people read in the interface, such as "Users", or the key of its translation.
    pub label: &'static str,
    /// Whether a new token reaches the area unless its owner unticks it.
    pub preselected: bool,
}

impl Area {
    /// Declare an area, usually as a `const`. A new token reaches it unless its owner unticks it.
    #[must_use]
    pub const fn new(name: &'static str, label: &'static str) -> Self {
        Self {
            name,
            label,
            preselected: true,
        }
    }

    /// An area a token reaches only when its owner ticks it, such as one that changes the whole installation.
    #[must_use]
    pub const fn opt_in(self) -> Self {
        Self {
            preselected: false,
            ..self
        }
    }
}

/// Every area the application declares, in the order its pages show them.
#[derive(Debug, Clone, Default)]
pub struct Areas {
    areas: Vec<Area>,
}

impl Areas {
    /// The areas, in this order.
    #[must_use]
    pub fn new(areas: impl IntoIterator<Item = Area>) -> Self {
        Self {
            areas: areas.into_iter().collect(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Area> {
        self.areas.iter()
    }

    /// The area stored under `name`, if the application still declares it.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<Area> {
        self.areas.iter().find(|area| area.name == name).copied()
    }

    /// The areas `user` may use, and so may give a token.
    ///
    /// # Errors
    ///
    /// When [`McpUser::reaches`] fails, such as when the user's permissions can't be read.
    pub async fn open_to(&self, user: &impl McpUser) -> laravel::Result<Vec<Area>> {
        let mut open = Vec::new();

        for area in &self.areas {
            if user.reaches(area).await? {
                open.push(*area);
            }
        }

        Ok(open)
    }
}

/// The application's user, as far as MCP needs to know them.
pub trait McpUser: Authenticatable + Send + Sync {
    /// The user stored under `id`, `users.id`, such as `User::query().find(id)`.
    fn mcp_user(id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send;

    /// The key their tokens are stored under, `users.id`.
    fn mcp_user_id(&self) -> i64;

    /// Whether the user may use MCP at all right now, such as while their account is active and they hold the
    /// application's permission for it. Checked on every request, so a token stops working the moment this no
    /// longer holds.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Whether the user may use `area` themselves, such as through a permission. A token reaches an area only while
    /// this holds, so a token never does more than its user.
    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Runs `work`, everything a request does after it signed in, in the user's language. Without translations, as
    /// it is.
    fn speaking<T>(&self, work: impl Future<Output = T> + Send) -> impl Future<Output = T> + Send {
        work
    }

    /// A text of the package in the user's language, such as `mcp.not_found`, whose English is `english`. Without
    /// translations, the English.
    fn translate(&self, key: &str, english: &str) -> String {
        let _ = key;
        english.to_owned()
    }

    /// Validation messages in the user's language. Without translations, as they are.
    fn translate_errors(&self, errors: InvalidInput) -> InvalidInput {
        errors
    }
}
