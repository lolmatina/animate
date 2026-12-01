use std::fmt;

/// A file could not be decoded or migrated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// Malformed JSON or a value that does not match the schema. The message
    /// includes the line and column when they are known.
    Json(String),
    /// `version` is 0. Versions start at 1.
    InvalidVersion,
    /// The file was written by a newer version of AniMate.
    TooNew { found: u32, supported: u32 },
    /// A migration step rejected the file.
    Migration { from: u32, message: String },
}

impl FormatError {
    pub(crate) fn json(err: serde_json::Error) -> Self {
        Self::Json(err.to_string())
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(message) => write!(f, "invalid file: {message}"),
            Self::InvalidVersion => write!(f, "invalid file: version must be 1 or higher"),
            Self::TooNew { found, supported } => write!(
                f,
                "file version {found} is newer than this runtime supports (up to {supported})"
            ),
            Self::Migration { from, message } => {
                write!(f, "cannot upgrade file from version {from}: {message}")
            }
        }
    }
}

impl std::error::Error for FormatError {}
