//! Reference data for Deadlock: hero ids, class names and English display names.
//!
//! Vendored and trimmed copy of upstream `deadlock-data`: only the bundled hero snapshot
//! (`assets/heroes.json`) remains. See `VENDORED.md` in this directory.

#![forbid(unsafe_code)]

#[cfg(not(feature = "bundled"))]
compile_error!("deadlock-data needs the `bundled` roster source.");

pub mod error;
pub mod heroes;
pub mod names;
pub mod source;

pub use error::{Error, Result};
pub use heroes::{Hero, HeroArt, HeroCatalog};
pub use names::Names;
pub use source::{Provenance, Source};

/// Languages Deadlock ships localisation for, as they appear in file names.
///
/// Verified against a retail install, and against **every** bundle rather than one: each
/// of the ten directories `localization::BUNDLES` names holds exactly these 29 and nothing
/// else. That is the claim callers need, because `LocalizationFile::load` takes an
/// arbitrary bundle - a list vouched for by a single bundle would let a valid language and
/// a valid bundle combine into a missing file.
///
/// Named rather than linked because `localization` is behind the `client` feature and this
/// list is not.
pub const LANGUAGES: &[&str] = &[
    "brazilian",
    "bulgarian",
    "czech",
    "danish",
    "dutch",
    "english",
    "finnish",
    "french",
    "german",
    "greek",
    "hungarian",
    "indonesian",
    "italian",
    "japanese",
    "koreana",
    "latam",
    "norwegian",
    "polish",
    "portuguese",
    "romanian",
    "russian",
    "schinese",
    "spanish",
    "swedish",
    "tchinese",
    "thai",
    "turkish",
    "ukrainian",
    "vietnamese",
];

/// The default language when none is specified.
pub const DEFAULT_LANGUAGE: &str = "english";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_list_is_sorted_and_unique() {
        assert!(LANGUAGES.windows(2).all(|w| w[0] < w[1]));
        assert!(LANGUAGES.contains(&DEFAULT_LANGUAGE));
    }
}
