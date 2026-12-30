use crate::{Error, value::Value};

/// A configuration file format.
///
/// Loading a format whose feature is not enabled returns an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Json,
    Json5,
    Toml,
    Yaml,
}

// Without any format, only plain text can be loaded and nothing is parsed.
#[cfg_attr(
    not(any(
        feature = "json",
        feature = "json5",
        feature = "toml",
        feature = "yaml"
    )),
    allow(dead_code, unused_variables)
)]
impl Format {
    /// `extension` must be lowercase.
    pub(crate) fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            "json" => Some(Self::Json),
            "json5" => Some(Self::Json5),
            "toml" => Some(Self::Toml),
            "yaml" | "yml" => Some(Self::Yaml),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Json5 => "JSON5",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
        }
    }

    /// Parses `content` without resolving directives. `origin` names it in errors.
    pub(crate) fn parse(self, content: &str, origin: &str) -> Result<Value, Error> {
        match self {
            #[cfg(feature = "json")]
            Self::Json => {
                serde_json::from_str(content).map_err(|err| self.parse_error(origin, err))
            }
            #[cfg(feature = "json5")]
            Self::Json5 => json5::from_str(content).map_err(|err| self.parse_error(origin, err)),
            #[cfg(feature = "toml")]
            Self::Toml => toml::from_str(content)
                .map_err(|err| self.parse_error(origin, describe_toml_error(&err, content))),
            #[cfg(feature = "yaml")]
            Self::Yaml => crate::yaml::parse(content, origin),
            #[cfg(not(all(
                feature = "json",
                feature = "json5",
                feature = "toml",
                feature = "yaml"
            )))]
            _ => Err(Error::Message(format!(
                "{} support is not enabled, cannot load {origin}",
                self.name()
            ))),
        }
    }

    pub(crate) fn parse_error(self, origin: &str, reason: impl std::fmt::Display) -> Error {
        Error::Message(format!(
            "failed to parse {} from {origin}: {reason}",
            self.name()
        ))
    }
}

/// The error's own `Display` prints the offending source line, which may be a secret.
#[cfg(feature = "toml")]
fn describe_toml_error(err: &toml::de::Error, content: &str) -> String {
    let message = err.message();

    match err.span().and_then(|span| content.get(..span.start)) {
        Some(before) => {
            let line = before.matches('\n').count() + 1;
            let column = before.chars().rev().take_while(|ch| *ch != '\n').count() + 1;
            format!("{message} at line {line} column {column}")
        }
        None => message.to_string(),
    }
}
