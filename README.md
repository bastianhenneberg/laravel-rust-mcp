# laravel-rust-mcp

MCP for [Laravel for Rust](https://laravel-rust.com) applications, where every client signs in with a personal token
that acts as its user.

> A community package, not an official part of Laravel for Rust.

What sets it apart: a token never does more than its user. It reaches only the areas its owner chose for it, and
in those only what the user may do there themselves, which your application decides with its own permissions.
Tokens are stored as SHA-256 hashes, expire, and can be limited to reading. Every tool does what a page of your
application does, through the same code, and every call that changes something is logged.

## Setting up

Declare the areas a token may be limited to, and tell the package about your users, who hold the tokens:

```rust
use laravel_rust_mcp::{Area, McpHolder, USER};

pub const NOTES: Area = Area::new("notes", "Notes");
// A token reaches this one only when its owner ticks it...
pub const ADMIN: Area = Area::new("admin", "Administration").opt_in();

impl McpHolder for User {
    async fn mcp_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        User::query().find(id).await
    }

    fn mcp_holder_id(&self) -> i64 {
        self.id
    }

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // Checked on every request: whatever keeps the user out of the browser keeps their tokens out too.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    fn reaches(&self, area: &Area) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*area != ADMIN || self.is_admin))
    }
}
```

Tokens and log entries keep the holder's kind and key rather than a foreign key, so the log stays readable after
an account is gone. Delete an account's tokens with it: call `revoke_all_of(USER, &ids)` wherever accounts are
deleted.

Users needn't be the only holders. Another kind, such as a service account that works only through tokens,
implements `McpHolder` too, with its own `holder_kind` and `mcp_holder` answering only for that kind; an enum over
both kinds, implementing `McpHolder` by asking whichever it is, is then what the endpoint and the tools work with
(`routes::<Actor>`, `Tool<Actor>`). Nothing asks a holder to sign in: `may_use_mcp` decides alone.

`speaking`, `translate` and `translate_errors` are optional: they run a request in the user's language and
translate the package's texts (keys such as `mcp.not_found`) and validation messages.

The administrator's switches, `McpSettings`, live in the application's feature store under `mcp`, so the
application needs the `features` table (`laravel::feature::table!()`). MCP may be switched off as a whole, which makes
the endpoint answer `404`, and each area on, to reading only, or off; tokens stay and work again once switched back.

Add the provider, which brings the `mcp_tokens` and `mcp_actions` tables, and mount the endpoint among the API
routes, which keep no session and check no CSRF token:

```rust
.with_providers(|providers| {
    providers.add(McpServiceProvider::new([NOTES, ADMIN], tools()));
})
.with_routing(|routing, _| {
    routing.api(laravel_rust_mcp::routes::<User>).api_prefix("");
})
```

The labels may be the keys of your translations. The errors of `issue` are the texts `AREAS_REQUIRED` and
`AREA_CLOSED`; translate them by these texts.

## The endpoint

`POST /mcp` speaks Streamable HTTP without sessions and always answers with JSON: protocol version 2026-07-28
(`server/discover`, the version in each request's `_meta`, the `Mcp-Method` and `Mcp-Name` headers checked against
the body), and 2025-11-25 and 2025-06-18 through `initialize`. It offers `tools/list` and `tools/call`.

- A missing, wrong or expired token, or a user who may no longer use MCP, gets `401` with
  `WWW-Authenticate: Bearer realm="mcp"`, the same for every reason. Failed attempts are limited to 30 a minute
  per address.
- A token makes up to 50 requests a minute, the whole minute at once if need be; past that it gets `429` with
  `Retry-After`, the seconds until it may go on. Bodies are limited to 256 KB, and a browser's request from another
  origin gets `403`.
- A tool the token may not use answers exactly like one that doesn't exist.

## Tools

A tool implements `Tool<User>`: its name (`area_action`), its area, whether it writes, a description in the
user's language, the JSON Schema of its arguments, and `call`. Check the same policy as the page's handler before
reading the arguments, then read them with `arguments::<T>()`, which applies `T`'s rules as a form would (rules
that need a request, such as `current_password`, don't run). Errors become the client's answer: `404` as "not
found", `403` as a missing permission, `InvalidInput` as the messages by field, anything else as an internal error,
which is reported and not shown.

`call` also gets the request the call came in, as `McpRequest`. Its `extract::<T>()` gives what a handler would get
as a parameter of type `T`, such as `Passwords<User>` to send a link.

A tool that writes runs in a transaction together with its entry in `mcp_actions` (`McpAction`), and a call that
fails is logged after the rollback. The entry keeps only the arguments the tool's schema declares, without
secrets, after Rails' `filter_parameters` and the OWASP Logging Cheat Sheet. A field is secret, whatever the case,
when its name contains `passw`, `passphrase`, `secret`, `token`, `crypt`, `credential`, `authorization`, `bearer`,
`cookie` or `certificate`; when one of its words is `pwd`, `apikey`, `otp`, `totp`, `pin`, `jwt`, `salt`, `ssn`,
`cvv`, `cvc`, `sid`, `dsn` or `mnemonic`; when it ends in the word `key` or `code` (`api_key`, `privateKey`,
`recovery_codes`), but not after a word such as `primary`, `sort`, `zip` or `status`; or when it names a session
(`session`, `session_id`, but not `session_count`). Its texts and numbers become `[removed]`, nested ones included,
while `true`, `false` and `null` stay, so a switch such as `password_reset` still shows. An application keeps more
fields out with `McpServiceProvider::new(..).secret_fields(["iban", "card"])`, matched as parts of a name like Rails
does. Long texts are shortened and anything above 4 KB is replaced by its size. Call `prune(before)` from a scheduled
task to delete the entries made before `before`; one made exactly then stays.

A change a person makes in the browser to a holder who works only through tokens belongs in the same log, so that it
tells the whole story of that holder: `record_from_browser(&me, &holder, "service_accounts_update", arguments)`
writes an entry with the source `Web`, no token, and `me` under `by` in its arguments.

## Tokens

`issue(&user, NewToken { .. })` makes a token and returns it once in plain text as `cm_<id>_<secret>`. Prove
first that whoever asks is the user, such as with their password. A holder has at most 20 working tokens at once,
expired ones not counted: the next is refused with `TOO_MANY_TOKENS` under `name`. Change the number with
`McpServiceProvider::new(..).max_tokens_per_holder(n)`. The limit is soft: counting and creating take no lock, so
two requests at the same moment may end one over it, which is harmless, since it is there to stop tokens piling up
without end, not to count them exactly. `tokens_of(&user)` lists a user's tokens, and
`ListedToken` is a token as a page shows it, with the URL that revokes it.

## Components

`laravel-rust-mcp/components/McpTokens` has `McpTokensSection`, the user's own tokens with a dialog for a new one
and the new token shown once, with a command that connects a client when the page flashes one, and `McpTokenList`
for an administrator's page. `laravel-rust-mcp/components/McpActions` has `McpActionLog`, the log of what tokens did,
and `McpActionsSection`, a user's own last entries. They are drawn with your application's components, which you
hand in with `McpUi` from `laravel-rust-mcp/ui`, among them the `DataTable` all of your lists use: given `query`
and `pages`, the server sorts, filters and pages a list, otherwise it is a plain one. The package brings its wording in German and English (`laravel-rust-mcp/i18n`); any
text can be overridden under the same key in the translations your pages share.
