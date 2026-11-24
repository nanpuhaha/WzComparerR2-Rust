//! Error types for the WZ reader / dumper.

use std::fmt;
use std::path::PathBuf;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while reading a WZ file or writing a dump.
#[derive(Debug)]
pub enum Error {
    /// Underlying I/O failure, annotated with the path we were working on.
    Io {
        path: Option<PathBuf>,
        source: std::io::Error,
    },

    /// The bytes on disk do not match the expected WZ layout.
    InvalidData(String),

    /// A structurally valid but not-yet-implemented feature (e.g. BC7 textures).
    Unsupported(String),

    /// A referenced node / image / file does not exist.
    NotFound(String),

    /// The caller cancelled the operation.
    Cancelled,
}

impl Error {
    pub fn invalid<S: Into<String>>(msg: S) -> Self {
        Error::InvalidData(msg.into())
    }

    pub fn unsupported<S: Into<String>>(msg: S) -> Self {
        Error::Unsupported(msg.into())
    }

    pub fn not_found<S: Into<String>>(msg: S) -> Self {
        Error::NotFound(msg.into())
    }

    pub fn io<S: Into<String>>(msg: S) -> Self {
        Error::Io {
            path: None,
            source: std::io::Error::other(msg.into()),
        }
    }

    /// Attach a path to an I/O error, if it does not already have one.
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        if let Error::Io { path: None, .. } = &mut self {
            self = Error::Io {
                path: Some(path.into()),
                source: match self {
                    Error::Io { source, .. } => source,
                    _ => unreachable!(),
                },
            };
        }
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io {
                path: Some(p),
                source,
            } => write!(f, "I/O error on '{}': {}", p.display(), source),
            Error::Io { path: None, source } => write!(f, "I/O error: {}", source),
            Error::InvalidData(m) => write!(f, "invalid WZ data: {}", m),
            Error::Unsupported(m) => write!(f, "unsupported: {}", m),
            Error::NotFound(m) => write!(f, "not found: {}", m),
            Error::Cancelled => write!(f, "operation cancelled"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io {
            path: None,
            source: e,
        }
    }
}
