//! `GET /mcp/tokens`, everyone's tokens as the person asking may see them; `DELETE /mcp/tokens/{mcp_token}` and
//! `DELETE /mcp/holders/{holder}/tokens`, revoking one token or every token of a holder.

use std::collections::{BTreeSet, HashMap};

use laravel::db;
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::prelude::*;
use serde::Serialize;

use super::listing::{self, Direction, Pages, TokenFilter, TokenSort, TokenStatus};
use super::{Administration, Described, Holder, Revoked};
use crate::{Areas, ListedToken, McpToken, revoke_all_of};

/// Someone a filter may pick, by the name the person asking may read.
#[derive(Serialize)]
pub(crate) struct Choice<Id> {
    pub(crate) id: Id,
    pub(crate) name: String,
}

impl Choice<Holder> {
    /// `holder` by its name, marked with its kind when it isn't a user, as a select shows only text.
    pub(crate) fn holder(administration: &Administration, holder: Holder, name: &str) -> Self {
        let name = match administration.0.kind_label(&holder.kind) {
            Some(kind) => format!("{name} ({kind})"),
            None => name.to_owned(),
        };

        Self { id: holder, name }
    }
}

#[derive(Serialize)]
struct Asked {
    holder: Option<Holder>,
    status: Option<TokenStatus>,
    sort: TokenSort,
    direction: Direction,
}

/// The list, as the page and a JSON client get it.
#[derive(Serialize)]
struct Listed {
    tokens: Vec<ListedToken>,
    pages: Pages,
    query: Asked,
    /// Everyone the person asking may see who holds a token, and the one filtered by.
    holders: Vec<Choice<Holder>>,
    statuses: [TokenStatus; 3],
    /// Where to revoke every token of the holder filtered by, if the person asking may.
    revoke_all: Option<String>,
    holder_name: Option<String>,
    log: String,
}

pub(crate) async fn index(Query(filter): Query<TokenFilter>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let visible = administration.0.visible(&request).await?.condition();
    let (pages, found) = Pages::of(listing::tokens(visible.clone(), &filter).await?)?;

    let with_tokens: BTreeSet<Holder> = db::table("mcp_tokens")
        .select(["holder_type", "holder_id"])
        .distinct()
        .filter(visible)
        .get::<(String, i64)>()
        .await?
        .into_iter()
        .map(|(kind, id)| Holder::new(kind, id))
        .collect();
    let chosen = filter.holder();
    // Who is on this page and in the filter, asked about at once...
    let mut asked: BTreeSet<Holder> = with_tokens.clone();
    asked.extend(
        found
            .iter()
            .map(|token| Holder::new(&token.holder_type, token.holder_id)),
    );
    asked.extend(chosen.clone());
    let described = administration.0.describe(&request, asked.into_iter().collect()).await?;

    let areas = laravel::resolve::<Areas>().await?;
    let mut tokens = Vec::new();
    for token in found {
        let holder = Holder::new(&token.holder_type, token.holder_id);
        let Some(owner) = described.get(&holder) else {
            continue;
        };
        let listed = ListedToken::new(token.clone(), &areas, route!(destroy, &token)?).held_by(
            owner.name.clone(),
            owner.href.clone(),
            administration.0.kind_label(&holder.kind),
        );
        tokens.push(if owner.may_revoke { listed } else { listed.locked() });
    }

    let chosen = match chosen {
        Some(holder) if named(&administration, &request, &described, &with_tokens, &holder).await? => Some(holder),
        _ => None,
    };
    let mut holders: Vec<Choice<Holder>> = with_tokens
        .iter()
        .chain(chosen.iter())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|holder| {
            let owner = described.get(holder)?;
            Some(Choice::holder(&administration, holder.clone(), &owner.name))
        })
        .collect();
    holders.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.id.kind.cmp(&b.id.kind))
            .then(a.id.id.cmp(&b.id.id))
    });
    let (sort, direction) = filter.sorting();
    let owner = chosen
        .as_ref()
        .and_then(|holder| described.get(holder).map(|owner| (holder, owner)));
    let revoke_all = match owner {
        Some((holder, owner)) if owner.may_revoke => Some(route!(revoke_all, holder.to_string())?),
        _ => None,
    };

    let listed = Listed {
        tokens,
        pages,
        query: Asked {
            holder: filter.holder(),
            status: filter.status,
            sort,
            direction,
        },
        holders,
        statuses: TokenStatus::ALL,
        revoke_all,
        holder_name: owner.map(|(_, owner)| owner.name.clone()),
        log: route!(super::actions::index)?,
    };

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return Ok(inertia::render("vendor/mcp/Tokens", listed).into_response());
    }

    Ok(Json(listed).into_response())
}

/// Whether the person asking may learn the name of `holder`, which a filter asks for: if they may see it at all, and
/// it holds a token or the application lets them know of it anyway. Otherwise counting through the ids would list
/// every account's name to someone who only looks after MCP.
async fn named(
    administration: &Administration,
    request: &Request,
    described: &HashMap<Holder, Described>,
    with_tokens: &BTreeSet<Holder>,
    holder: &Holder,
) -> laravel::Result<bool> {
    if !described.contains_key(holder) {
        return Ok(false);
    }

    Ok(with_tokens.contains(holder) || administration.0.may_name_without_tokens(request, holder).await?)
}

/// The holder `holder` names, if the person asking may revoke its tokens: `404` for one they may not learn of, `403`
/// for one they may see but not change.
async fn revocable(administration: &Administration, request: &Request, holder: Holder) -> laravel::Result<Holder> {
    let described = administration.0.describe(request, vec![holder.clone()]).await?;
    let owner = described.get(&holder).or_abort(404)?;
    laravel::abort_unless(owner.may_revoke, 403)?;

    Ok(holder)
}

/// `DELETE /mcp/tokens/{mcp_token}`: the token stops working at once.
pub(crate) async fn destroy(token: McpToken, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let holder = revocable(
        &administration,
        &request,
        Holder::new(&token.holder_type, token.holder_id),
    )
    .await?;

    token.clone().delete().await?;
    administration
        .0
        .revoked(&request, &holder, Revoked::Token(token.name))
        .await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return back_with_toast("mcp.tokens.revoked", None);
    }

    Ok(laravel::http::NoContent.into_response())
}

/// `DELETE /mcp/holders/{holder}/tokens`: every token of the holder stops working at once.
pub(crate) async fn revoke_all(Params(holder): Params<String>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let holder: Holder = holder.parse().ok().or_abort(404)?;
    let holder = revocable(&administration, &request, holder).await?;

    let count = revoke_all_of(&holder.kind, &[holder.id]).await?;
    administration.0.revoked(&request, &holder, Revoked::All(count)).await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return back_with_toast("mcp.tokens.revoked_all", Some(count));
    }

    Ok(laravel::http::NoContent.into_response())
}

/// Back where the revoking began, with a toast saying what happened.
#[cfg(feature = "ui")]
fn back_with_toast(message: &'static str, count: Option<u64>) -> laravel::Result<Response> {
    let mut toast = serde_json::json!({ "type": "success", "message": message });
    if let Some(count) = count {
        toast["replace"] = serde_json::json!({ "count": count });
    }
    inertia::flash("toast", toast)?;

    Ok(Redirect::back().into_response())
}

#[cfg(test)]
mod tests {
    use super::Holder;

    #[test]
    fn a_holder_reads_and_writes_as_kind_and_id() {
        let holder: Holder = "service_account:5".parse().expect("a holder");

        assert_eq!(holder, Holder::new("service_account", 5));
        assert_eq!(holder.to_string(), "service_account:5");
        assert_eq!("user".parse::<Holder>(), Err(()));
        assert_eq!("user:five".parse::<Holder>(), Err(()));
    }
}
