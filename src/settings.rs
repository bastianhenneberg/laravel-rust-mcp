use std::collections::BTreeMap;

use laravel::feature::{self, flag};
use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};

use crate::area::Area;

/// How far tokens reach into an [`Area`], as the installation's administrator switched it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AreaState {
    /// As far as each token and its holder may.
    #[default]
    On,
    /// Only its tools that read.
    ReadOnly,
    /// Not at all: its tools are hidden, and no new token may reach it.
    Off,
}

impl AreaState {
    /// Every state, from the most open.
    pub const ALL: [AreaState; 3] = [AreaState::On, AreaState::ReadOnly, AreaState::Off];
}

/// The switches for MCP in the whole installation, kept in the application's feature store under `mcp`.
///
/// Tokens stay whatever is switched: they only rest while MCP or their areas are off, and work again once switched back
/// on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// An area added later, or one dropped since, must not make the stored value unreadable, which would quietly switch
// everything back on...
#[serde(default)]
pub struct McpSettings {
    /// Whether the endpoint answers at all. Off, it is as missing as an unknown path, and pages offer no tokens.
    pub enabled: bool,
    /// The state of each area, by name; an area not named is [on](AreaState::On).
    pub areas: BTreeMap<String, AreaState>,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            areas: BTreeMap::new(),
        }
    }
}

impl McpSettings {
    /// The switches as stored; read from the store once per request however often asked.
    ///
    /// # Errors
    ///
    /// When the feature store can't be read.
    pub async fn current() -> laravel::Result<Self> {
        Ok(feature::value(stored).await?.unwrap_or_default())
    }

    /// Stores the switches for every later request.
    ///
    /// # Errors
    ///
    /// When the feature store can't be written.
    pub async fn save(self) -> laravel::Result<()> {
        feature::activate_with(stored, self).await
    }

    /// The state of `area`.
    #[must_use]
    pub fn area(&self, area: &Area) -> AreaState {
        self.areas.get(area.name).copied().unwrap_or_default()
    }

    /// Whether no token reaches `area` for now, because it or MCP as a whole is off.
    #[must_use]
    pub fn closes(&self, area: &Area) -> bool {
        !self.enabled || self.area(area) == AreaState::Off
    }
}

#[flag(name = "mcp")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "a flag with a value is `Some(value)`, `None` would mean off"
)]
fn stored() -> Option<McpSettings> {
    Some(McpSettings::default())
}
