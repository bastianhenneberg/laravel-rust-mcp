use laravel::auth::{Authenticatable, RememberToken};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{self, create, model};
use laravel::testing::prelude::*;
use laravel_rust_mcp::{Area, McpServiceProvider, McpUser};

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
}

impl McpUser for User {
    fn mcp_user_id(&self) -> i64 {
        self.id
    }

    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*area != ADMIN || self.is_admin))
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
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(laravel::db::migrations!("tests/migrations"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_providers(|providers| {
            providers.add(McpServiceProvider::new([NOTES, ADMIN]));
        })
        .with_envs([
            ("DB_CONNECTION", "postgres"),
            ("MAIL_MAILER", "log"),
            ("SESSION_DRIVER", "memory"),
        ])
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}
