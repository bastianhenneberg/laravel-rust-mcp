//! The two lists as the server sorts, filters and pages them. Each keeps its state in the URL, read with a
//! `#[laravel::query]` struct, so a stale bookmark such as `?sort=bogus` falls back to the default, and ends its order
//! with the id, so rows keep their page.

use laravel::db::{self, Condition, Decode, Order};
use laravel::model::Column;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::Holder;
use crate::{CONNECTED_WITHIN_MINUTES, McpAction, McpToken, Outcome};

pub(crate) const TOKENS_PER_PAGE: u64 = 25;
pub(crate) const ACTIONS_PER_PAGE: u64 = 50;

/// Which way a list is sorted, as `direction` in the URL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    #[default]
    Asc,
    Desc,
}

impl Direction {
    fn order<M, T: Decode>(self, column: Column<M, T>) -> Order {
        match self {
            Direction::Asc => column.asc(),
            Direction::Desc => column.desc(),
        }
    }
}

/// One page of a list, with the links to its neighbours keeping the filters and the sorting.
#[derive(Serialize)]
pub(crate) struct Pages {
    current: u64,
    last: u64,
    total: u64,
    previous: Option<String>,
    next: Option<String>,
}

impl Pages {
    /// The pages of `found`, which must not lie beyond the last one: such a page is not found.
    pub(crate) fn of<T>(found: Paginator<T>) -> laravel::Result<(Self, Vec<T>)> {
        laravel::abort_if(found.current_page() > found.last_page(), 404)?;
        let found = found.with_query_string();
        let pages = Pages {
            current: found.current_page(),
            last: found.last_page(),
            total: found.total(),
            previous: found.previous_page_url(),
            next: found.next_page_url(),
        };

        Ok((pages, found.into_items()))
    }
}

/// How a token stands, as the list filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TokenStatus {
    /// Used within the last ten minutes: MCP over HTTP keeps no connection open.
    Connected,
    /// Working, but not used that recently.
    Idle,
    /// Its time ran out.
    Expired,
}

impl TokenStatus {
    pub(crate) const ALL: [TokenStatus; 3] = [TokenStatus::Connected, TokenStatus::Idle, TokenStatus::Expired];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TokenSort {
    #[default]
    LastUsed,
    Name,
    Created,
}

/// What the log sorts by: only the time, which its indexes cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ActionSort {
    #[default]
    Created,
}

#[laravel::query]
#[derive(Default)]
pub(crate) struct TokenFilter {
    /// Such as `user:5`, see [`Holder`].
    #[validate(max_length(64))]
    pub(crate) holder: Option<String>,
    pub(crate) status: Option<TokenStatus>,
    pub(crate) sort: Option<TokenSort>,
    pub(crate) direction: Option<Direction>,
    #[validate(min_value(1))]
    pub(crate) page: Option<u64>,
}

impl TokenFilter {
    pub(crate) fn holder(&self) -> Option<Holder> {
        self.holder.as_deref().and_then(|holder| holder.parse().ok())
    }

    /// The sorting asked for, by default the tokens used last first.
    pub(crate) fn sorting(&self) -> (TokenSort, Direction) {
        let sort = self.sort.unwrap_or_default();
        let natural = match sort {
            TokenSort::Name => Direction::Asc,
            TokenSort::LastUsed | TokenSort::Created => Direction::Desc,
        };

        (sort, self.direction.unwrap_or(natural))
    }
}

#[laravel::query]
#[derive(Default)]
pub(crate) struct ActionFilter {
    /// Such as `user:5`, see [`Holder`].
    #[validate(max_length(64))]
    pub(crate) holder: Option<String>,
    pub(crate) token: Option<i64>,
    #[validate(max_length(255))]
    pub(crate) tool: Option<String>,
    pub(crate) outcome: Option<Outcome>,
    pub(crate) from: Option<Date>,
    pub(crate) to: Option<Date>,
    pub(crate) sort: Option<ActionSort>,
    pub(crate) direction: Option<Direction>,
    #[validate(min_value(1))]
    pub(crate) page: Option<u64>,
}

impl ActionFilter {
    pub(crate) fn holder(&self) -> Option<Holder> {
        self.holder.as_deref().and_then(|holder| holder.parse().ok())
    }

    /// The sorting asked for, by default the newest first.
    pub(crate) fn sorting(&self) -> (ActionSort, Direction) {
        (self.sort.unwrap_or_default(), self.direction.unwrap_or(Direction::Desc))
    }
}

/// The tokens `visible` keeps, filtered and sorted as asked; never used ones stay at the end when sorted by use.
pub(crate) async fn tokens(visible: Condition, filter: &TokenFilter) -> laravel::Result<Paginator<McpToken>> {
    let now = laravel::now().timestamp();
    let recently = laravel::now().minus(CONNECTED_WITHIN_MINUTES.minutes()).timestamp();
    let working = McpToken::expires_at.is_null() | McpToken::expires_at.gt(now);

    let mut query = McpToken::query().filter(visible);
    if let Some(holder) = filter.holder() {
        query = query.filter(McpToken::holder_type.eq(holder.kind) & McpToken::holder_id.eq(holder.id));
    }
    query = match filter.status {
        Some(TokenStatus::Connected) => query.filter(working & McpToken::last_used_at.ge(recently)),
        Some(TokenStatus::Idle) => {
            query.filter(working & (McpToken::last_used_at.is_null() | McpToken::last_used_at.lt(recently)))
        }
        Some(TokenStatus::Expired) => query.filter(McpToken::expires_at.le(now)),
        None => query,
    };

    let (sort, direction) = filter.sorting();
    query = match sort {
        TokenSort::LastUsed => query
            .order_by(db::raw!("last_used_at is null"))
            .order_by(direction.order(McpToken::last_used_at)),
        TokenSort::Name => query.order_by(direction.order(McpToken::name)),
        TokenSort::Created => query.order_by(direction.order(McpToken::created_at)),
    };

    query
        .order_by(direction.order(McpToken::id))
        .paginate(TOKENS_PER_PAGE)
        .page(filter.page)
        .await
}

/// The log entries `visible` keeps, filtered as asked, newest first unless asked otherwise.
pub(crate) async fn actions(visible: Condition, filter: &ActionFilter) -> laravel::Result<Paginator<McpAction>> {
    let mut query = McpAction::query().filter(visible);
    if let Some(holder) = filter.holder() {
        query = query.filter(McpAction::holder_type.eq(holder.kind) & McpAction::holder_id.eq(holder.id));
    }
    if let Some(token) = filter.token {
        query = query.filter(McpAction::token_id.eq(token));
    }
    if let Some(tool) = &filter.tool {
        query = query.filter(McpAction::tool.eq(tool.clone()));
    }
    if let Some(outcome) = filter.outcome {
        query = query.filter(McpAction::outcome.eq(outcome));
    }
    if let Some(from) = filter.from {
        query = query.filter(McpAction::created_at.ge(start_of(from)?));
    }
    if let Some(to) = filter.to {
        query = query.filter(McpAction::created_at.lt(start_of(to)?.plus(1.days())));
    }

    let (ActionSort::Created, direction) = filter.sorting();

    query
        .order_by(direction.order(McpAction::created_at))
        .order_by(direction.order(McpAction::id))
        .paginate(ACTIONS_PER_PAGE)
        .page(filter.page)
        .await
}

/// The first moment of `day`, in UTC like every time the package keeps.
fn start_of(day: Date) -> laravel::Result<Timestamp> {
    Ok(day.at(0, 0, 0, 0).in_tz("UTC")?.timestamp())
}
