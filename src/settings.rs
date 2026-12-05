use std::collections::BTreeMap;
use std::fmt;

use laravel::feature::{self, flag};
use laravel::prelude::Enum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::area::{Area, Areas};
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
/// `mcp-access_areas` in the application's feature store, the state of each area.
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
    /// A state this version doesn't know, such as one a newer version or a hand wrote, switches its area off. States
    /// stored as anything but a map, switched off as a flag (`false`) or not stored as JSON at all switch every area
    /// off. Each comes with a warning in the log: a switch nobody can read is no reason to open an area. The stored
    /// value stays as it is until the settings are saved. Only where no states were ever stored, every area is on.
    ///
    /// # Errors
    ///
    /// When the feature store can't be read.
    pub async fn current() -> laravel::Result<Self> {
        let declared = laravel::resolve::<Areas>().await?;
        let stored = feature::value(area_states).await;
        if stored.is_ok() && !feature::active(areas_stored).await? {
            // States an earlier version stored without noting it...
            feature::activate(areas_stored).await?;
        }
        let areas = match stored {
            Ok(Some(stored)) => readable(stored, &declared),
            Ok(None) => {
                tracing::warn!(
                    "The MCP areas' switches are switched off as a flag, so every area is off until they are saved."
                );
                all_off(&declared)
            }
            Err(error) if is_unreadable(&error) => {
                tracing::warn!("The MCP areas' switches can't be read, so every area is off until they are saved.");
                all_off(&declared)
            }
            Err(error) => return Err(error),
        };

        Ok(Self {
            enabled: feature::active(endpoint).await?,
            areas,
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

        feature::activate_with(area_states, serde_json::to_value(self.areas)?).await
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

/// The states in `stored`, those that can't be read switched off.
fn readable(stored: Value, declared: &Areas) -> BTreeMap<String, AreaState> {
    let Value::Object(states) = stored else {
        tracing::warn!(%stored, "The MCP areas' switches can't be read, so every area is off until they are saved.");
        return all_off(declared);
    };

    states
        .into_iter()
        .map(|(area, state)| {
            let read = AreaState::deserialize(&state).unwrap_or_else(|_| {
                tracing::warn!(%area, %state, "An MCP area's switch can't be read, so the area is off until it is saved.");
                AreaState::Off
            });
            (area, read)
        })
        .collect()
}

fn all_off(declared: &Areas) -> BTreeMap<String, AreaState> {
    declared
        .iter()
        .map(|area| (area.name.to_owned(), AreaState::Off))
        .collect()
}

/// Whether `error` is the one of states that were stored once but can't be read now.
pub(crate) fn is_unreadable(error: &laravel::Error) -> bool {
    error.is::<Unreadable>()
}

/// The states were stored once, but the store can't hand them over now: they aren't JSON, or they are gone.
#[derive(Debug)]
struct Unreadable;

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The MCP areas' switches were stored once, but can't be read now.")
    }
}

impl std::error::Error for Unreadable {}

// Kept as plain JSON, so that any JSON reaches `readable`. The store asks this for states it doesn't have, and for
// states it can't read as JSON, and stores what it returns in their place: only where none were ever stored does it
// open every area. Otherwise it refuses, which leaves the stored value as it is...
#[flag(name = "mcp-access_areas")]
async fn area_states() -> laravel::Result<Option<Value>> {
    if feature::active(areas_stored).await? {
        return Err(laravel::Error::new(500, Unreadable));
    }

    feature::activate(areas_stored).await?;
    Ok(Some(Value::Object(serde_json::Map::new())))
}

/// Whether area states were stored once, so that states the store can't read are told apart from none at all.
#[flag(name = "mcp-access_areas_stored")]
fn areas_stored() -> bool {
    false
}
