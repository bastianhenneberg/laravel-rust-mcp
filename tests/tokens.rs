mod common;

use common::{ADMIN, NOTES, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_mcp_access::{
    AREA_CLOSED, AREAS_REQUIRED, ARGUMENTS_UNREADABLE, AreaState, Areas, Expiry, ListedToken, MESSAGES, McpSettings,
    McpToken, NAME_INVISIBLE, NewToken, OfferedArea, TOO_MANY_TOKENS, TokenLimit, USER, has_tokens, issue,
    revoke_all_of, tokens_of,
};

fn new_token(areas: &[&str]) -> NewToken {
    NewToken {
        name: "Laptop".to_owned(),
        expiry: Expiry::Quarter,
        read_only: false,
        areas: areas.iter().map(|&area| area.to_owned()).collect(),
    }
}

#[laravel::test(app = common::create)]
async fn a_token_is_found_by_its_id_and_keeps_only_a_hash_of_its_secret(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let issued = issue(&ada, new_token(&["notes"])).await?;

    let secret = issued.plain.strip_prefix(&format!("cm_{}_", issued.token.id)).unwrap();
    assert_eq!(secret.len(), 40);
    let stored = McpToken::find_or_fail(issued.token.id).await?;
    assert!(stored.has_secret(secret));
    assert!(!stored.has_secret(&secret.replace(&secret[..1], "#")));
    assert!(!stored.has_secret(""));
    assert_eq!((stored.holder_type.as_str(), stored.holder_id), ("user", ada.id));
    assert_eq!(stored.areas.0, ["notes"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_new_tokens_debug_output_shows_neither_its_secret_nor_the_hash(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = issue(&ada, new_token(&["notes"])).await?;
    let secret = issued.plain.rsplit('_').next().unwrap();

    let shown = format!("{issued:?}");

    assert!(!shown.contains(secret), "{shown}");
    assert!(!shown.contains("secret_hash"), "{shown}");
    assert!(shown.contains(r#"plain: "[redacted]""#), "{shown}");
    assert!(shown.contains(&format!("id: {}", issued.token.id)), "{shown}");

    Ok(())
}

#[test]
fn every_error_is_listed_once_under_a_name_of_its_own() {
    assert_eq!(
        MESSAGES,
        [
            ("mcp_access_areas_required", AREAS_REQUIRED),
            ("mcp_access_area_closed", AREA_CLOSED),
            ("mcp_access_too_many_tokens", TOO_MANY_TOKENS),
            ("mcp_access_arguments_unreadable", ARGUMENTS_UNREADABLE),
            ("mcp_access_name_invisible", NAME_INVISIBLE),
        ]
    );
}

#[laravel::test(app = common::create)]
async fn a_name_is_trimmed_and_holds_nothing_invisible(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let named = |name: &str| NewToken {
        name: name.to_owned(),
        ..new_token(&["notes"])
    };

    for (name, error) in [
        ("  ", "The name field is required."),
        (
            &"x".repeat(256),
            "The name field must not be greater than 255 characters.",
        ),
        ("Laptop\u{7}", NAME_INVISIBLE),
        ("Lap\u{202E}pot", NAME_INVISIBLE),
        ("Lap\u{200B}top", NAME_INVISIBLE),
        ("line\u{2028}break", NAME_INVISIBLE),
        ("para\u{2029}graph", NAME_INVISIBLE),
        ("\u{115F}", NAME_INVISIBLE),
        ("\u{1160}", NAME_INVISIBLE),
        ("\u{3164}", NAME_INVISIBLE),
        ("\u{FFA0}", NAME_INVISIBLE),
        ("\u{2800}", NAME_INVISIBLE),
        ("\u{034F}", NAME_INVISIBLE),
        ("Ada\u{034F}", NAME_INVISIBLE),
        ("\u{FE0F}", NAME_INVISIBLE),
        ("\u{00AD}", NAME_INVISIBLE),
        ("\u{FFF9}", NAME_INVISIBLE),
    ] {
        let refused = issue(&ada, named(name)).await.unwrap_err();
        assert_eq!(
            refused.downcast_ref::<InvalidInput>(),
            Some(&InvalidInput::new().with("name", error).for_form("default")),
            "{name:?}"
        );
    }
    assert!(tokens_of(&ada).await?.is_empty());

    // Joiners belong to emoji and to scripts such as Persian...
    for (name, stored) in [
        ("  Laptop ", "Laptop"),
        ("Family 👩\u{200D}👧", "Family 👩\u{200D}👧"),
        ("👩\u{200D}💻 laptop", "👩\u{200D}💻 laptop"),
    ] {
        assert_eq!(issue(&ada, named(name)).await?.token.name, stored);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_expires_as_chosen(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for (expiry, days) in [
        (Expiry::Month, Some(30)),
        (Expiry::Year, Some(365)),
        (Expiry::Never, None),
    ] {
        let token = issue(
            &ada,
            NewToken {
                expiry,
                ..new_token(&["notes"])
            },
        )
        .await?
        .token;
        let lasts = token
            .expires_at
            .map(|at| (at.as_second() - laravel::now().timestamp().as_second() + 60) / 86_400);

        assert_eq!(lasts, days, "{expiry:?}");
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_reaches_only_areas_its_owner_may_use(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for (areas, error) in [
        (&[][..], AREAS_REQUIRED),
        (&["admin"][..], AREA_CLOSED),
        (&["notes", "billing"][..], AREA_CLOSED),
    ] {
        let refused = issue(&ada, new_token(areas)).await.unwrap_err();

        assert_eq!(
            refused.downcast_ref::<InvalidInput>(),
            Some(&InvalidInput::new().with("areas", error)),
            "{areas:?}"
        );
    }
    assert!(tokens_of(&ada).await?.is_empty());

    let mut ada = ada;
    update!(ada { is_admin: true }).await?;
    issue(&ada, new_token(&["notes", "admin"])).await?;
    let areas = laravel::resolve::<Areas>().await?;
    assert_eq!(
        areas.open_to(&ada).await?,
        [
            OfferedArea {
                area: NOTES,
                closed: false
            },
            OfferedArea {
                area: ADMIN,
                closed: false
            }
        ]
    );

    // Switched off, an area is still shown, but no new token reaches it...
    McpSettings {
        areas: [("admin".to_owned(), AreaState::Off)].into(),
        ..McpSettings::default()
    }
    .save()
    .await?;
    assert_eq!(
        areas.open_to(&ada).await?,
        [
            OfferedArea {
                area: NOTES,
                closed: false
            },
            OfferedArea {
                area: ADMIN,
                closed: true
            }
        ]
    );
    let refused = issue(&ada, new_token(&["notes", "admin"])).await.unwrap_err();
    assert_eq!(
        refused.downcast_ref::<InvalidInput>(),
        Some(&InvalidInput::new().with("areas", AREA_CLOSED))
    );
    issue(&ada, new_token(&["notes"])).await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_are_listed_newest_first_with_what_they_reach(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    issue(
        &ada,
        NewToken {
            name: "Alt".to_owned(),
            ..new_token(&["notes"])
        },
    )
    .await?;
    issue(
        &ada,
        NewToken {
            name: "Neu".to_owned(),
            ..new_token(&["notes"])
        },
    )
    .await?;
    issue(&bob, new_token(&["notes"])).await?;

    let tokens = tokens_of(&ada).await?;
    assert_eq!(
        tokens.iter().map(|token| token.name.as_str()).collect::<Vec<_>>(),
        ["Neu", "Alt"]
    );

    let areas = laravel::resolve::<Areas>().await?;
    let listed = serde_json::to_value(ListedToken::new(tokens[0].clone(), &areas, "/revoke".to_owned()))?;
    assert_eq!(listed["areas"], json!([{ "name": "notes", "label": "Notes" }]));
    assert_eq!(listed["expired"], false);
    assert_eq!(listed["revoke"], "/revoke");
    assert_eq!(
        (listed["connected"].clone(), listed["last_client"].clone()),
        (json!(false), json!(null))
    );
    assert!(listed.get("secret_hash").is_none());
    assert!(listed.get("holder").is_none());

    // Among everyone's tokens it says whose it is, and whoever may only look gets no way to revoke it...
    let theirs = ListedToken::new(tokens[0].clone(), &areas, "/revoke".to_owned())
        .held_by(
            "Importer".to_owned(),
            Some("/service-accounts/1".to_owned()),
            Some("Service account".to_owned()),
        )
        .locked();
    let theirs = serde_json::to_value(theirs)?;
    assert_eq!(
        theirs["holder"],
        json!({ "name": "Importer", "href": "/service-accounts/1", "kind": "Service account" })
    );
    assert_eq!(theirs["revoke"], json!(null));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_all_deletes_only_those_holders_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    issue(&ada, new_token(&["notes"])).await?;
    issue(&ada, new_token(&["notes"])).await?;
    issue(&bob, new_token(&["notes"])).await?;

    assert_eq!(revoke_all_of(USER, &[]).await?, 0);
    // Another kind of holder under the same key keeps nothing of Ada's...
    assert_eq!(revoke_all_of("service", &[ada.id]).await?, 0);
    assert_eq!(revoke_all_of(USER, &[ada.id]).await?, 2);

    assert!(!has_tokens(&ada).await?);
    assert!(has_tokens(&bob).await?);
    assert_eq!(McpToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_has_no_more_working_tokens_than_the_limit(_app: Application) -> laravel::Result<()> {
    assert_eq!(TokenLimit::default(), TokenLimit(20));
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    for _ in 0..3 {
        issue(&ada, new_token(&["notes"])).await?;
    }

    let refused = issue(&ada, new_token(&["notes"])).await.unwrap_err();
    assert_eq!(
        refused.downcast_ref::<InvalidInput>(),
        Some(&InvalidInput::new().with("name", TOO_MANY_TOKENS))
    );
    assert_eq!(tokens_of(&ada).await?.len(), 3);
    // Every holder counts their own...
    issue(&bob, new_token(&["notes"])).await?;

    // ...and only the tokens that still work: an expired one opens nothing, a revoked one is gone...
    let mut expired = tokens_of(&ada).await?.remove(0);
    update!(expired {
        expires_at: Some(laravel::now().timestamp())
    })
    .await?;
    issue(&ada, new_token(&["notes"])).await?;
    tokens_of(&ada).await?.remove(0).delete().await?;
    issue(&ada, new_token(&["notes"])).await?;
    assert_eq!(tokens_of(&ada).await?.len(), 4);

    Ok(())
}
