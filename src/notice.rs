use laravel::prelude::*;

/// What the package tells a client in place of a tool's result when the tool doesn't get to do its work, by a key to
/// translate it under and its English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// The tool answered `404`: what it was asked for isn't there, or not for this holder.
    NotFound,
    /// The tool answered `403`: the holder may not do it.
    Forbidden,
    /// Too many attempts, and how long to wait isn't known.
    TooManyAttempts,
    /// Too many attempts, and one second to wait.
    TryAgainInASecond,
    /// Too many attempts, with `:seconds` to wait, always more than one, which the package fills in after translating.
    TryAgainIn,
    /// Anything else went wrong, which is reported and not shown.
    Failed,
}

impl Notice {
    /// Every notice, for an application that checks it translates them all.
    pub const ALL: &'static [Notice] = &[
        Notice::NotFound,
        Notice::Forbidden,
        Notice::TooManyAttempts,
        Notice::TryAgainInASecond,
        Notice::TryAgainIn,
        Notice::Failed,
    ];

    /// The key to translate it under, such as `mcp-access.not_found`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Notice::NotFound => "mcp-access.not_found",
            Notice::Forbidden => "mcp-access.forbidden",
            Notice::TooManyAttempts => "mcp-access.too_many_attempts",
            Notice::TryAgainInASecond => "mcp-access.try_again_in_a_second",
            Notice::TryAgainIn => "mcp-access.try_again_in",
            Notice::Failed => "mcp-access.failed",
        }
    }

    /// Its English.
    #[must_use]
    pub const fn english(self) -> &'static str {
        match self {
            Notice::NotFound => "Not found.",
            Notice::Forbidden => "You may not do that.",
            Notice::TooManyAttempts => "Too many attempts. Try again in a moment.",
            Notice::TryAgainInASecond => "Too many attempts. Try again in 1 second.",
            Notice::TryAgainIn => "Too many attempts. Try again in :seconds seconds.",
            Notice::Failed => "Something went wrong.",
        }
    }

    /// The notice for a tool's error with `status`.
    pub(crate) fn for_status(status: StatusCode) -> Self {
        match status {
            StatusCode::NOT_FOUND => Notice::NotFound,
            StatusCode::FORBIDDEN => Notice::Forbidden,
            _ => Notice::Failed,
        }
    }
}
