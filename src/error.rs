use serde_core::de::{Expected, Unexpected};

#[derive(Debug)]
pub enum Error {
    Frozen,
    NotFound(String),
    Message(String),
}

impl std::error::Error for Error {}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Frozen => write!(f, "configuration is frozen"),
            Error::Message(msg) => write!(f, "{msg}"),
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
