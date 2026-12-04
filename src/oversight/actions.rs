//! `GET /mcp/actions`, the log of everyone the person asking may see.

use std::collections::BTreeSet;

use laravel::db::{self, col};
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::Value;

use super::listing::{self, ActionSort, Direction, Pages};
use super::tokens::Choice;
use super::{Administration, Holder, WritingTools};
use crate::{McpAction, Outcome, Source, USER};

/// An entry of the log as a page lists it: who did what with which token, and how it ended.
#[derive(Clone, Debug, Serialize)]
pub struct ListedAction {
    id: i64,
    created_at: Timestamp,
    holder: String,
    holder_href: Option<String>,
    /// What the holder is, when it isn't a user.
    holder_kind: Option<String>,
    /// Done in the browser rather than through a token.
    via_browser: bool,
    /// Who did it in the browser.
    by: Option<String>,
    token: String,
    tool: String,
    arguments: Value,
    outcome: Outcome,
}

impl ListedAction {
    /// `action` as its own holder sees it, such as on their profile.
    #[must_use]
    pub fn own(action: McpAction) -> Self {
        let mut arguments = action.arguments.0.clone();
        let by = take_by(&mut arguments).map(|(_, name)| name);

        Self::with(action, arguments, None, None, by)
    }

    fn with(
        action: McpAction,
        arguments: Value,
        holder_href: Option<String>,
        holder_kind: Option<String>,
        by: Option<String>,
    ) -> Self {
        Self {
            id: action.id,
            created_at: action.created_at,
            holder: action.holder_name,
            holder_href,
            holder_kind,
            via_browser: action.source == Source::Web,
            by,
            token: action.token_name,
            tool: action.tool,
            arguments,
            outcome: action.outcome,
        }
    }
}

/// Who made a change in the browser, taken out of the entry's `arguments`, where the log keeps them.
fn take_by(arguments: &mut Value) -> Option<(Holder, String)> {
    let by = arguments.as_object_mut()?.remove("by")?;
    let holder = Holder::new(
        by["kind"].as_str().unwrap_or(USER),
        by["id"].as_i64().unwrap_or_default(),
    );

    Some((holder, by["name"].as_str().unwrap_or_default().to_owned()))
}

#[derive(Serialize)]
struct Asked {
    holder: Option<Holder>,
    token: Option<i64>,
    tool: Option<String>,
    outcome: Option<Outcome>,
    from: Option<Date>,
    to: Option<Date>,
    sort: ActionSort,
    direction: Direction,
}

/// The log, as the page and a JSON client get it.
#[derive(Serialize)]
struct Listed {
    actions: Vec<ListedAction>,
    pages: Pages,
    query: Asked,
    /// Everyone in the log the person asking may see, by the name they had last, gone accounts included.
    holders: Vec<Choice<Holder>>,
    /// The tokens the holder filtered by still has.
    tokens: Vec<Choice<i64>>,
    tools: Vec<&'static str>,
    outcomes: [Outcome; 4],
    token_list: String,
}

pub(crate) async fn index(Query(filter): Query<listing::ActionFilter>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let visible = administration.0.visible(&request).await?.condition();
    let (pages, found) = Pages::of(listing::actions(visible.clone(), &filter).await?)?;

    // Only accounts still there have a page to link to...
    let present = administration
        .0
        .describe(
            &request,
            found
                .iter()
                .map(|action| Holder::new(&action.holder_type, action.holder_id))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        )
        .await?;
    let mut actions = Vec::new();
    for action in found {
        let holder = Holder::new(&action.holder_type, action.holder_id);
        let mut arguments = action.arguments.0.clone();
        let by = match take_by(&mut arguments) {
            Some((by, name)) => Some(administration.0.made_by(&request, &by, &name).await?),
            None => None,
        };
        let href = present.get(&holder).and_then(|owner| owner.href.clone());
        let kind = administration.0.kind_label(&holder.kind);
        actions.push(ListedAction::with(action, arguments, href, kind, by));
    }

    let holders = holder_choices(&administration, visible.clone()).await?;
    let tokens = match filter.holder() {
        Some(holder) => token_choices(visible, &holder).await?,
        None => Vec::new(),
    };
    let tools = (laravel::resolve::<WritingTools>().await?.0)().await?;
    let (sort, direction) = filter.sorting();

    let listed = Listed {
        actions,
        pages,
        query: Asked {
            holder: filter.holder(),
            token: filter.token,
            tool: filter.tool,
            outcome: filter.outcome,
            from: filter.from,
            to: filter.to,
            sort,
            direction,
        },
        holders,
        tokens,
        tools,
        outcomes: [Outcome::Done, Outcome::Invalid, Outcome::Denied, Outcome::Failed],
        token_list: route!(super::tokens::index)?,
    };

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return Ok(inertia::render("vendor/mcp/Actions", listed).into_response());
    }

    Ok(Json(listed).into_response())
}

/// Everyone in the log `visible` keeps, by the name of their latest entry.
async fn holder_choices(
    administration: &Administration,
    visible: db::Condition,
) -> laravel::Result<Vec<Choice<Holder>>> {
    let latest = db::table("mcp_actions")
        .select([col("id").max()])
        .filter(visible)
        .group_by(["holder_type", "holder_id"]);
    let rows: Vec<(String, i64, String)> = db::table("mcp_actions")
        .select(["holder_type", "holder_id", "holder_name"])
        .filter(col("id").is_in(latest))
        .get()
        .await?;

    let mut choices: Vec<Choice<Holder>> = rows
        .into_iter()
        .map(|(kind, id, name)| Choice::holder(administration, Holder::new(kind, id), &name))
        .collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));

    Ok(choices)
}

/// The tokens `holder` still has, by name, to narrow the log to one of them; none for a holder `visible` leaves out.
async fn token_choices(visible: db::Condition, holder: &Holder) -> laravel::Result<Vec<Choice<i64>>> {
    let rows: Vec<(i64, String)> = db::table("mcp_tokens")
        .select(["id", "name"])
        .filter(visible)
        .filter(col("holder_type").eq(holder.kind.clone()) & col("holder_id").eq(holder.id))
        .order_by(col("name").asc())
        .order_by(col("id").asc())
        .get()
        .await?;

    Ok(rows.into_iter().map(|(id, name)| Choice { id, name }).collect())
}
