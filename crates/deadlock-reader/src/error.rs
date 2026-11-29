//! Error type for the reader.

use std::fmt;

/// Everything that can go wrong attaching to and reading the game.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Attaching to, or reading from, the process failed.
    Memory(deadlock_memory::Error),
    /// The schema system could not be walked; field offsets fall back to the baked table.
    SchemaUnresolved(String),
    /// The entity system global was never resolved, so no entity walk is possible.
    EntitySystemUnresolved,
    /// An [`EntityLayout`](crate::entity::EntityLayout) the entity walk cannot run with.
    ///
    /// The layout's fields are public, so a caller can supply a zero stride or an absurd
    /// chunk shift. Those would panic or allocate wildly during a walk, so they are
    /// rejected at the point they are set.
    InvalidLayout(&'static str),
    /// An operation needed a live attachment that has not been established.
    NotAttached,
    /// The target's ABI has no derived constants in this build.
    UnsupportedAbi {
        /// The detected ABI.
        abi: crate::abi::Abi,
    },
}

impl From<deadlock_memory::Error> for Error {
    fn from(e: deadlock_memory::Error) -> Self {
        Error::Memory(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Memory(e) => e.fmt(f),
            Error::SchemaUnresolved(why) => write!(f, "schema unresolved: {why}"),
            Error::EntitySystemUnresolved => write!(f, "entity_system global unresolved"),
            Error::InvalidLayout(why) => write!(f, "invalid entity layout: {why}"),
            Error::NotAttached => write!(f, "not attached to the game process"),
            Error::UnsupportedAbi { abi } => write!(
                f,
                "target is {abi}, for which no signatures or struct layouts have been \
                 derived yet; see the porting notes in README.md"
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Memory(e) => Some(e),
            _ => None,
        }
    }
}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, Error>;
