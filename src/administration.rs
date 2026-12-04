//! The routes for whoever looks after MCP: `GET /mcp/settings` and `PUT /mcp/settings`, the switch for the whole
//! installation and the state of each area.
//!
//! A client that asks for JSON gets JSON: the switches, and after a change the switches as stored. Without the `ui`
//! feature every client gets JSON. With it, a browser gets the page, and after a change the page again with
//! `flash.toast`: `{ "type": "success", "message": "mcp-access.settings.saved" }`, a key of the package's own wording for the
//! application to translate and show.
//!
//! These routes are not behind the switch they change, so MCP can be switched on again where it was switched off.

use std::collections::BTreeMap;

#[cfg(feature = "ui")]
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::{AreaState, Areas, McpSettings};

/// The switches as a client reads them: whether MCP answers, and each area with its state, in the order the
/// application declared them.
#[derive(Serialize)]
struct Switches {
    enabled: bool,
    areas: Vec<SwitchedArea>,
}

#[derive(Serialize)]
struct SwitchedArea {
    name: &'static str,
    label: &'static str,
    state: AreaState,
}

impl Switches {
    async fn current() -> laravel::Result<Self> {
        let settings = McpSettings::current().await?;
        let areas = laravel::resolve::<Areas>()
            .await?
            .iter()
            .map(|area| SwitchedArea {
                name: area.name,
                label: area.label,
                state: settings.area(area),
            })
            .collect();

        Ok(Self {
            enabled: settings.enabled,
            areas,
        })
    }
}

/// What the settings page, or a client, sends: the switch, and the state of each area by name. An area not named is
/// on, a name no area has is ignored.
#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct SwitchedSettings {
    enabled: bool,
    #[serde(default)]
    areas: BTreeMap<String, AreaState>,
}

/// `GET /mcp/settings`: the switches, as the page or as JSON.
///
/// # Errors
///
/// When the stored switches can't be read.
pub async fn show(
    #[cfg_attr(
        not(feature = "ui"),
        expect(unused_variables, reason = "only the page asks what the client wants")
    )]
    request: Request,
) -> laravel::Result<Response> {
    let switches = Switches::current().await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return Ok(inertia::render(
            "vendor/mcp-access/Settings",
            props! {
                enabled => switches.enabled,
                areas => switches.areas,
                states => AreaState::ALL,
                action => route!(update)?,
            },
        )
        .into_response());
    }

    Ok(Json(switches).into_response())
}

/// `PUT /mcp/settings`: store the switches for every later request.
///
/// # Errors
///
/// `422` for a state no area takes, or when the switches can't be stored.
pub async fn update(input: ValidRequest<SwitchedSettings>) -> laravel::Result<Response> {
    let (switched, request) = input.into_parts();
    let declared = laravel::resolve::<Areas>().await?;
    // Only what is switched away from on is kept, and only for areas that exist...
    let areas = switched
        .areas
        .into_iter()
        .filter(|(name, state)| *state != AreaState::On && declared.find(name).is_some())
        .collect();
    McpSettings {
        enabled: switched.enabled,
        areas,
    }
    .save()
    .await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        inertia::flash(
            "toast",
            Toast {
                r#type: "success",
                message: "mcp-access.settings.saved",
            },
        )?;
        return Ok(redirect!(show).into_response());
    }
    #[cfg(not(feature = "ui"))]
    let _ = request;

    Ok(Json(Switches::current().await?).into_response())
}

#[cfg(feature = "ui")]
#[derive(Serialize)]
struct Toast {
    r#type: &'static str,
    message: &'static str,
}
