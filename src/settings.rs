use std::collections::BTreeMap;

use laravel::feature::{self, flag};
use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::switch::endpoint;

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

/// What is switched for MCP in the whole installation: the [switch](crate::endpoint) and, kept apart from it under
/// `mcp-access.areas` in the application's feature store, the state of each area.
///
/// Tokens stay whatever is switched: they only rest while MCP or their areas are off, and work again once switched back
/// on. Switching MCP off and on again leaves the areas as they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    /// Whether the endpoint answers at all: the [switch](crate::endpoint).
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
        Ok(Self {
            enabled: feature::active(endpoint).await?,
            areas: feature::value(area_states).await?.unwrap_or_default(),
        })
    }

    /// Stores the switches for every later request.
    ///
    /// # Errors
    ///
    /// When the feature store can't be written.
    pub async fn save(self) -> laravel::Result<()> {
        if self.enabled {
            feature::activate(endpoint).await?;
        } else {
            feature::deactivate(endpoint).await?;
        }

        feature::activate_with(area_states, self.areas).await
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

// A state an older version knew and this one doesn't makes the stored value unreadable; the store then runs this
// again, which opens every area: closing one stays a decision someone takes again...
#[flag(name = "mcp-access.areas")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "a flag with a value is `Some(value)`, `None` would mean off"
)]
fn area_states() -> Option<BTreeMap<String, AreaState>> {
    Some(BTreeMap::new())
}
