use std::future::Future;

use laravel::auth::Authenticatable;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::settings::McpSettings;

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

    /// Every area, in this order.
    pub fn iter(&self) -> impl Iterator<Item = &Area> {
        self.areas.iter()
    }

    /// The area stored under `name`, if the application still declares it.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<Area> {
        self.areas.iter().find(|area| area.name == name).copied()
    }

    /// The areas `user` may use, and so may give a token, each marked when it is switched off for now.
    ///
    /// # Errors
    ///
    /// When [`McpHolder::reaches`] fails, such as when the user's permissions can't be read, or when the
    /// [switches](McpSettings) can't be read.
    pub async fn open_to(&self, user: &impl McpHolder) -> laravel::Result<Vec<OfferedArea>> {
        let settings = McpSettings::current().await?;
        let mut open = Vec::new();

        for area in &self.areas {
            if user.reaches(area).await? {
                open.push(OfferedArea {
                    area: *area,
                    closed: settings.closes(area),
                });
            }
        }

        Ok(open)
    }
}

/// An area offered for a new token: one switched off, or all while MCP is, is shown but can't be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OfferedArea {
    /// The area.
    #[serde(flatten)]
    pub area: Area,
    /// Whether it is switched off for now.
    pub closed: bool,
}

/// The kind of holder every application has: its users.
pub const USER: &str = "user";

/// Whoever holds tokens, as far as MCP needs to know them: the application's users, and later perhaps service
/// accounts. Tokens and log entries keep the holder's [kind](McpHolder::holder_kind) and key, not a foreign key, so
/// they don't go with a holder on their own: call [`revoke_all_of`](crate::revoke_all_of) wherever holders are deleted.
pub trait McpHolder: Authenticatable + Send + Sync {
    /// The holder stored as `kind` under `id`, if there still is one, such as `User::query().find(id)` for [`USER`].
    fn mcp_holder(kind: &str, id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send;

    /// What kind of holder this is, stored with its tokens. [`USER`] unless the application has more than one kind.
    fn holder_kind(&self) -> &'static str {
        USER
    }

    /// Its key among holders of its kind, such as `users.id`.
    fn mcp_holder_id(&self) -> i64;

    /// What the log calls it, kept with each entry so the entry still says who it was once the holder is gone.
    fn holder_name(&self) -> String;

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
