use serde_core::de::{Expected, Unexpected};

#[derive(Debug)]
pub enum Error {
    Frozen,
    NotFound(String),
    Message(String),
    /// A value could not be converted. `path` locates it, as in `services[0].port`.
    Field {
        path: String,
        message: String,
    },
}

impl Error {
    /// Records that the error happened inside the map member `key`.
    pub(crate) fn in_member(self, key: &str) -> Self {
        // Quote keys that would make the path ambiguous, such as host names.
        if key.is_empty() || key.contains(['.', '[', ']', '"', ' ']) {
            self.inside(format!("{key:?}"))
        } else {
            self.inside(key.to_owned())
        }
    }

    /// Records that the error happened inside the list element at `index`.
    pub(crate) fn in_element(self, index: usize) -> Self {
        self.inside(format!("[{index}]"))
    }

    fn inside(self, parent: String) -> Self {
        let join = |path: String| {
            let separator = if path.starts_with('[') { "" } else { "." };
            format!("{parent}{separator}{path}")
        };

        match self {
            Self::Frozen => Self::Frozen,
            Self::NotFound(field) => Self::NotFound(join(field)),
            Self::Field { path, message } => Self::Field {
                path: join(path),
                message,
            },
            Self::Message(message) => Self::Field {
                path: parent,
                message,
            },
        }
    }
}

impl std::error::Error for Error {}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Frozen => write!(f, "configuration is frozen"),
            Error::Message(msg) => write!(f, "{msg}"),
            Error::Field { path, message } => write!(f, "{path}: {message}"),
            Error::NotFound(key) => {
                write!(f, "missing configuration field: {key:?}")
            }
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
        Self::NotFound(field.into())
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

impl serde_core::ser::Error for Error {
    fn custom<T>(msg: T) -> Self
    where
        T: std::fmt::Display,
    {
        Self::Message(msg.to_string())
    }
}
