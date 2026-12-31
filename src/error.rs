use serde_core::de::{Expected, Unexpected};

use crate::origin::Origins;

/// An error while loading configuration.
///
/// `path` locates the value, as in `services[0].port`, and is empty at the top level.
/// `origin` is the file or environment variable the value came from, if known.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A required field is missing.
    #[non_exhaustive]
    NotFound {
        path: String,
        origin: Option<String>,
    },
    /// A value or directive is not valid.
    #[non_exhaustive]
    Field {
        path: String,
        message: String,
        origin: Option<String>,
    },
    /// An error that does not belong to a single value, such as an unreadable file.
    Message(String),
}

/// Writes a map key as it appears in a path.
pub(crate) fn member_segment(key: &str) -> String {
    // Quote keys that would make the path ambiguous, such as host names.
    if key.is_empty() || key.contains(['.', '[', ']', '"', ' ']) {
        format!("{key:?}")
    } else {
        key.to_owned()
    }
}

impl Error {
    /// Records that the error happened inside the map member `key`.
    pub(crate) fn in_member(self, key: &str) -> Self {
        self.inside(member_segment(key))
    }

    /// Records that the error happened inside the list element at `index`.
    pub(crate) fn in_element(self, index: usize) -> Self {
        self.inside(format!("[{index}]"))
    }

    fn inside(self, parent: String) -> Self {
        let join = |path: String| {
            let separator = if path.is_empty() || path.starts_with('[') {
                ""
            } else {
                "."
            };
            format!("{parent}{separator}{path}")
        };

        match self {
            Self::NotFound { path, origin } => Self::NotFound {
                path: join(path),
                origin,
            },
            Self::Field {
                path,
                message,
                origin,
            } => Self::Field {
                path: join(path),
                message,
                origin,
            },
            Self::Message(message) => Self::Field {
                path: parent,
                message,
                origin: None,
            },
        }
    }

    /// Records where the value came from, unless that is already known.
    pub(crate) fn with_origin(self, name: &str) -> Self {
        match self {
            Self::NotFound { path, origin } => Self::NotFound {
                path,
                origin: origin.or_else(|| Some(name.to_owned())),
            },
            Self::Field {
                path,
                message,
                origin,
            } => Self::Field {
                path,
                message,
                origin: origin.or_else(|| Some(name.to_owned())),
            },
            Self::Message(message) => Self::Field {
                path: String::new(),
                message,
                origin: Some(name.to_owned()),
            },
        }
    }

    /// Looks up where the value came from by its path.
    pub(crate) fn find_origin(self, origins: &Origins) -> Self {
        let path = match &self {
            Self::NotFound { path, .. } | Self::Field { path, .. } => path,
            Self::Message(_) => "",
        };

        match origins.find(path) {
            Some(name) => self.with_origin(name),
            None => self,
        }
    }
}

impl std::error::Error for Error {}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let origin = match self {
            Error::Message(message) => return write!(f, "{message}"),
            Error::NotFound { path, origin } => {
                write!(f, "missing configuration field: {path:?}")?;
                origin
            }
            Error::Field {
                path,
                message,
                origin,
            } => {
                if !path.is_empty() {
                    write!(f, "{path}: ")?;
                }
                write!(f, "{message}")?;
                origin
            }
        };

        match origin {
            Some(origin) => write!(f, " (in {origin})"),
            None => Ok(()),
        }
    }
}

// serde's default messages quote the offending value. Configuration often holds
// secrets, so only the kind of value is reported.
impl serde_core::de::Error for Error {
    fn custom<T>(msg: T) -> Self
    where
        T: std::fmt::Display,
    {
        Self::Message(msg.to_string())
    }

    fn invalid_type(unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self::Message(format!(
            "invalid type: {}, expected {expected}",
            describe(unexpected)
        ))
    }

    fn invalid_value(unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self::Message(format!(
            "invalid value: {}, expected {expected}",
            describe(unexpected)
        ))
    }

    fn missing_field(field: &'static str) -> Self {
        Self::NotFound {
            path: field.into(),
            origin: None,
        }
    }
}

fn describe(unexpected: Unexpected<'_>) -> String {
    match unexpected {
        Unexpected::Bool(_) => "boolean".to_string(),
        Unexpected::Unsigned(_) | Unexpected::Signed(_) => "integer".to_string(),
        Unexpected::Float(_) => "floating point".to_string(),
        Unexpected::Char(_) => "character".to_string(),
        Unexpected::Str(_) => "string".to_string(),
        other => other.to_string(),
    }
}
