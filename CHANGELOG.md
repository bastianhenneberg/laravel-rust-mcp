# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## 0.1.3 – 2026-12-05

### Fixed

- The first requests that read the areas' switches at the same moment on a fresh installation no longer get every area off, or a `500` from `feature::all()` with "The MCP areas' switches were stored once, but can't be read now". `mcp-access_areas_stored` is now set only once the states are stored, not before: a request reading them at the same moment took the note for states that were gone. It is set by the first read through `McpSettings` (the settings page, issuing a token, any MCP request); states stored by `feature::all()` alone, and broken or deleted before such a read, count as never stored and open every area, as they did for states an earlier version stored.
- `feature::all()`, and so the application's shared features, no longer fails on states that were stored once but aren't JSON or are gone. The store now replaces them with `"unreadable"`, which keeps every area off with a warning in the log until the settings are saved, just as the MCP endpoint and the settings page did before. States stored as anything but a map or switched off as a flag stay as they are, as before.

## 0.1.2 – 2026-12-05

### Added

- `NAME_INVISIBLE` in `MESSAGES` as `mcp_access_name_invisible`.
- `McpAccessServiceProvider::max_lookups_at_once` and `LookupLimit`: how many tokens from one address are looked up at once, 100 unless set.

### Security

- Failed tokens sent at once no longer pass the limit of 30 a minute per address. At most 100 tokens from one address are now looked up at once; more at the same moment get `429`, working ones too. A working token gives its place back when its lookup ends and a failed one keeps it, so a burst of guesses stops after about 100 lookups, and once 30 have failed nothing more is looked up. Clients that send in parallel from one address, such as agents or integrations behind a NAT or a company proxy, get in up to 100 at once and should stay below that, or raise it with `max_lookups_at_once`. When more arrive at once than the cache can hand out places for, those left without one, or whose failure can't be counted for the same reason, get `429` with `Retry-After: 1`, not an error. This uses the framework's `laravel-rust-cache` directly, for its `Bucket` that gives a place back, with the same requirement as `laravel-rust`, so it is the framework's own copy (see Limitations in the README). Every failure counts, so guesses that slip in a few at a time are held to 30 a minute too, and after a burst an address waits about two seconds for each failure over the limit.
- A request with more than one `Authorization` header gets `401`: which one counted was the first, while a proxy in between may have read another.
- The log names who made a change in the browser only for entries made there (`record_from_browser`). A tool with an argument `by`, called through a token, could put any name there.
- `issue` checks the token's name as the pages show it: trimmed, not empty, at most 255 characters, without control or format characters, without any character Unicode marks as default ignorable, such as the combining grapheme joiner (U+034F), variation selectors (U+FE0F) or the Hangul fillers, and without line or paragraph separators (U+2028, U+2029) or the blank braille pattern (U+2800) (`NAME_INVISIBLE`): such a name could hide in it, turn it around on the administrator's page, or look empty or like another one. Zero-width joiners and non-joiners stay allowed, as emoji and some scripts need them. A name with an emoji that carries U+FE0F, such as ❤️, is refused, too. The console's `mcp-access:issue-token` took any name.
- The token limit holds when tokens are issued at the same moment: counting and creating run in one transaction under a lock on the holder's tokens. Before, ten requests at once took a holder from 19 tokens to 21.
- An area's switch that can't be read keeps the area off and logs a warning, and states that aren't a map, are switched off as a flag, aren't JSON or were deleted keep every area off, without replacing the stored value. Before, any unreadable state opened every area and the stored value was replaced. A second flag, `mcp-access_areas_stored`, notes that states were stored, also those an earlier version stored, from the first time they are read, as only a fresh installation opens every area. The MCP endpoint answers such states with every area off, too, not with an error.

## 0.1.1 – 2026-12-05

### Added

- `MESSAGES`, every error of the package with a name to translate it under, such as `mcp_access_area_closed`, so that an application no longer recognises them by their English text.

### Security

- `Issued` no longer shows the plain token in its debug output, and `McpRequest` no longer shows its headers, whose `Authorization` carries the token: a `{:?}` or `tracing::debug!(?request)` in a tool wrote it into the log. Neither shows the hash of the token's secret either; `McpToken`'s own debug output still does, as its type is part of the model's public API (the hash opens nothing).

## 0.1.0 – 2026-12-04

First release. The package grew inside an application and moved into a repository of its own.

### Added

- `POST /mcp`, an MCP endpoint over Streamable HTTP without sessions, for protocol versions 2026-07-28, 2025-11-25 and 2025-06-18, with `tools/list` and `tools/call`, each request checked by the rules of its version: the headers that mirror the body, the client's capabilities in `_meta`, the version in a header after `initialize`, and JSON-RPC's own errors for a body that isn't JSON. A browser may call it only from the application's own pages: another origin, one sent twice or one in other than visible ASCII gets `403`. Clients that speak only 2025-03-26 aren't served. Results of 2026-07-28 name the application as the server and keep the tool list private to the token.
- `Effect`, what a tool does (reads, creates, updates or deletes), which decides who sees it, whether it is logged, and what clients are told in `readOnlyHint`, `destructiveHint` and `idempotentHint`; every tool says `openWorldHint: false`.
- Personal tokens that act as their holder: limited to areas, optionally read-only, with an expiry, stored as SHA-256 hashes, at most 20 working ones per holder by default.
- `McpHolder` for the application's users and any other kind of holder, `Tool` for the application's tools, `Area` for what a token may reach.
- A log of every call that changes something, written in the same transaction, without secrets; `prune` to delete old entries, `record_from_browser` for changes made in the browser.
- One switch for the installation, the feature flag `mcp-access` (`endpoint`), with `mcp-access:enable` and `mcp-access:disable`; apart from it, `McpSettings` keeps each area on, reading only or off, under the flag `mcp-access_areas`.
- `admin_routes`, everyone's tokens at `/mcp/tokens` and the log at `/mcp/actions`, filtered, sorted and paged by the server, with revoking one token or all of a holder's. Whom each person sees and may revoke, the application answers through `McpAdministration`, handed in with `administered_by`; `OwnTokens` answers for applications whose only holders are their users. Without an answer, the pages show nothing.
- `settings_routes`, the settings at `/mcp/settings`.
- Every page answers JSON, and with the `ui` feature an Inertia page, written into the application with `laravel mcp-access:ui`, which replaces only files it wrote itself, and checked with `assert_ui_current`. The wording of the toasts is in `vendor/mcp-access/toasts.ts` of its own, to load with every page. The pages and components use the application's shadcn/ui components and its table, handed in with `McpAccessUi`, which also draws their filters.
- Console commands: `mcp-access:issue-token`, `mcp-access:tokens`, `mcp-access:revoke-token`, `mcp-access:log`, `mcp-access:enable` and `mcp-access:disable`.
- `menu()`, the package's pages as data for the application's menu.
