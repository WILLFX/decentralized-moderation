//! Shared browser effects and presentation; application workflows stay in their role modules.
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod coordination;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod presentation;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod registration;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod token_amounts;
pub(crate) mod transport;
pub(crate) mod versioning;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod versions;
#[cfg(any(
    feature = "publisher",
    feature = "moderator",
    feature = "browser-check"
))]
pub(crate) mod wallet;

pub(crate) type BrowserResult<T> = std::result::Result<T, &'static str>;
