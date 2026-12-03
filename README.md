# laravel-rust-mcp

MCP for [Laravel for Rust](https://laravel-rust.com) applications, where every client signs in with a personal token
that acts as its user.

> A community package, not an official part of Laravel for Rust.

What sets it apart: a token never does more than its user. It reaches only the areas its owner chose for it, and
in those only what the user may do there themselves, which your application decides with its own permissions.
Tokens are stored as SHA-256 hashes, expire, and can be limited to reading.

## Setting up

Declare the areas a token may be limited to, and tell the package which of them a user may use:

```rust
use laravel_rust_mcp::{Area, McpServiceProvider, McpUser};

pub const NOTES: Area = Area::new("notes", "Notes");
// A token reaches this one only when its owner ticks it...
pub const ADMIN: Area = Area::new("admin", "Administration").opt_in();

impl McpUser for User {
    fn mcp_user_id(&self) -> i64 {
        self.id
    }

    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*area != ADMIN || self.is_admin))
    }
}
```

Add the provider, which brings the `mcp_tokens` table:

```rust
.with_providers(|providers| {
    providers.add(McpServiceProvider::new([NOTES, ADMIN]));
})
```

The labels may be the keys of your translations. The errors of `issue` are the texts `AREAS_REQUIRED` and
`AREA_CLOSED`; translate them by these texts.

## Tokens

`issue(&user, NewToken { .. })` makes a token and returns it once in plain text as `cm_<id>_<secret>`. Prove
first that whoever asks is the user, such as with their password. `tokens_of(&user)` lists a user's tokens, and
`ListedToken` is a token as a page shows it, with the URL that revokes it.

## Components

`laravel-rust-mcp/components/McpTokens` has `McpTokensSection`, the user's own tokens with a dialog for a new one
and the new token shown once, and `McpTokenList` for an administrator's page. They are drawn with your
application's components, which you hand in with `McpUi` from `laravel-rust-mcp/ui`. The package brings its
wording in German and English (`laravel-rust-mcp/i18n`); any text can be overridden under the same key in the
translations your pages share.
