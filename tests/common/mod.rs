use std::sync::Arc;

use laravel::auth::{Auth, Authenticatable, RememberToken};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::http::{Next, middleware};
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::model::{self, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
#[cfg(feature = "ui")]
use laravel::view::Html;
use std::collections::HashMap;

use laravel_rust_mcp_access::{
    Area, Asking, Called, Described, Effect, Expiry, Holder, HolderIds, McpAccessServiceProvider, McpAdministration,
    McpHolder, McpRequest, NewToken, Tool, USER, Visible, issue,
};
use serde_json::Value;

laravel::db::migrations!(fn migrations = "tests/migrations");

pub const NOTES: Area = Area::new("notes", "Notes");
pub const ADMIN: Area = Area::new("admin", "Administration").opt_in();

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub is_admin: bool,
    #[default]
    pub is_active: bool,
}

impl McpHolder for User {
    async fn mcp_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        let user = User::query().find(id).await?;
        // A lookup that takes its time, for a client that goes away during it...
        if user.as_ref().is_some_and(|user| user.name == "Slow") {
            laravel::task::sleep(500.milliseconds()).await;
        }

        Ok(user)
    }

    fn mcp_holder_id(&self) -> i64 {
        self.id
    }

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*area != ADMIN || self.is_admin))
    }

    fn translate(&self, key: &str, english: &str) -> String {
        format!("[{key}] {english}")
    }
}

impl User {
    pub async fn named(name: &str) -> laravel::Result<Self> {
        create!(User {
            name,
            password: "secret"
        })
        .await
    }

    /// A token for `areas`, as the client sends it.
    pub async fn token(&self, areas: &[&str], read_only: bool) -> laravel::Result<String> {
        let new = NewToken {
            name: "Laptop".to_owned(),
            expiry: Expiry::Quarter,
            read_only,
            areas: areas.iter().map(|&area| area.to_owned()).collect(),
        };

        Ok(issue(self, new).await?.plain)
    }
}

#[model]
pub struct Note {
    pub id: i64,
    pub user_id: i64,
    pub body: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[laravel::input]
pub struct NewNote {
    #[validate(required, max_length(20))]
    body: String,
    #[serde(default, rename = "New_Password")]
    new_password: Option<String>,
}

pub struct ListNotes;

impl Tool<User> for ListNotes {
    fn name(&self) -> &'static str {
        "notes_list"
    }

    fn area(&self) -> Area {
        NOTES
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, user: &User) -> String {
        user.translate("notes.list", "Your notes.")
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn call<'a>(&'a self, user: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let notes = Note::query().filter(Note::user_id.eq(user.id)).get().await?;

            Ok(json!({ "notes": notes.into_iter().map(|note| note.body).collect::<Vec<_>>() }))
        })
    }
}

/// Adds a note, or fails as its body asks: `hidden` as a record that isn't there, `forbidden` as a policy that
/// refuses, `boom` as a bug.
pub struct AddNote;

impl Tool<User> for AddNote {
    fn name(&self) -> &'static str {
        "notes_add"
    }

    fn area(&self) -> Area {
        NOTES
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &User) -> String {
        "Adds a note.".to_owned()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "body": { "type": "string" }, "New_Password": { "type": "string" } },
            "required": ["body"],
        })
    }

    fn call<'a>(&'a self, user: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let new: NewNote = laravel_rust_mcp_access::arguments(arguments).await?;
            let _ = new.new_password;
            let note = create!(Note {
                user_id: user.id,
                body: new.body
            })
            .await?;
            match note.body.as_str() {
                "hidden" => return Err(laravel::abort(404)),
                "forbidden" => return Err(laravel::abort(403)),
                "boom" => return Err(std::io::Error::other("boom").into()),
                _ => {}
            }

            Ok(json!({ "id": note.id }))
        })
    }
}

pub struct CountUsers;

impl Tool<User> for CountUsers {
    fn name(&self) -> &'static str {
        "admin_users_count"
    }

    fn area(&self) -> Area {
        ADMIN
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Counts the users.".to_owned()
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn call<'a>(&'a self, _: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(json!({ "users": User::query().count().await? })) })
    }
}

/// Answers with its request as `{:?}` shows it, such as in a log line.
pub struct ShowRequest;

impl Tool<User> for ShowRequest {
    fn name(&self) -> &'static str {
        "admin_request_shown"
    }

    fn area(&self) -> Area {
        ADMIN
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Shows the request.".to_owned()
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn call<'a>(&'a self, _: &'a User, _: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(json!({ "request": format!("{request:?}") })) })
    }
}

#[cfg(feature = "ui")]
pub struct Pages;

#[cfg(feature = "ui")]
impl inertia::Middleware for Pages {
    fn root_view(&self, page: &inertia::RootPage<'_>) -> laravel::Result<Html> {
        Ok(Html::raw(format!(
            "<html><head>{}</head><body>{}</body></html>",
            page.head(),
            page.body()
        )))
    }
}

/// Who looks after MCP in the tests: an administrator sees everyone but the user called Root, and revokes the tokens of
/// everyone but another administrator; anyone else sees and revokes only their own.
pub struct Overseers;

impl McpAdministration for Overseers {
    type Admin = User;

    fn visible(&self, admin: &User) -> impl Future<Output = laravel::Result<Visible>> + Send {
        let visible = if admin.is_admin {
            let root = User::query().filter(User::name.eq("Root")).select_column(User::id);
            Visible::Except(vec![HolderIds::new(USER, root)])
        } else {
            Visible::Only(vec![Holder::of(admin)])
        };

        std::future::ready(Ok(visible))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        _: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        let ids: Vec<i64> = holders
            .iter()
            .filter(|holder| holder.kind == USER)
            .map(|holder| holder.id)
            .collect();
        let users = User::query().filter(User::id.is_in(ids)).get().await?;

        Ok(users
            .into_iter()
            .filter(|user| user.id == admin.id || (admin.is_admin && user.name != "Root"))
            .map(|user| {
                let described = Described {
                    name: user.name.clone(),
                    href: admin.is_admin.then(|| format!("/users/{}", user.id)),
                    may_revoke: user.id == admin.id || !user.is_admin,
                };
                (Holder::of(&user), described)
            })
            .collect())
    }

    fn may_name_without_tokens(&self, admin: &User, _: &Holder) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(admin.is_admin))
    }
}

/// The application's guard in front of the package's token pages: anyone signed in.
#[middleware]
async fn signed_in(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    laravel::abort_unless(auth.check().await?, 401)?;

    Ok(next.run(request).await)
}

/// The application's guard in front of the package's settings: administrators only.
#[middleware]
async fn administrators(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Err(laravel::abort(401));
    };
    laravel::abort_unless(user.is_admin, 403)?;

    Ok(next.run(request).await)
}

pub fn configure() -> ApplicationBuilder {
    configure_with(|provider| provider.administered_by(Overseers))
}

/// The test application, with the provider as `answer` leaves it: such as without any answers for the token pages.
pub fn configure_with(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_providers(|providers| {
            let tools: [Arc<dyn Tool<User>>; 4] = [
                Arc::new(ListNotes),
                Arc::new(AddNote),
                Arc::new(CountUsers),
                Arc::new(ShowRequest),
            ];
            // A small limit, so that a test reaches it in a few tokens...
            providers.add(answer(
                McpAccessServiceProvider::new([NOTES, ADMIN], tools).max_tokens_per_holder(3),
            ));
        })
        .with_routing(|routing, _| {
            routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
            routing.web(|route| {
                route
                    .prefix("/admin")
                    .middleware(administrators)
                    .group(laravel_rust_mcp_access::settings_routes);
                route
                    .prefix("/oversight")
                    .middleware(signed_in)
                    .group(laravel_rust_mcp_access::admin_routes);
            });
        })
        .with_middleware(|middleware, _| {
            #[cfg(feature = "ui")]
            middleware.web(|web| {
                web.append(inertia::middleware(Pages));
            });
            #[cfg(not(feature = "ui"))]
            let _ = middleware;
        })
        .with_envs([
            ("DB_CONNECTION", "postgres"),
            // Rate limits count in each test's own database...
            ("CACHE_STORE", "database"),
            ("MAIL_MAILER", "log"),
            ("SESSION_DRIVER", "memory"),
        ])
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}
