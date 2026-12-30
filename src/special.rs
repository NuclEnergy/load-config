use std::{
    env::VarError,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{Error, map::Map, value::Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Special<'a> {
    #[serde(rename = "$path")]
    Path(&'a Path),
    #[serde(rename = "$env")]
    Env(&'a str),
    #[serde(rename = "$text")]
    Text(&'a Path),
}

impl<'a> Special<'a> {
    pub(crate) fn new_path(path: &'a str) -> Self {
        Self::Path(Path::new(path))
    }

    pub(crate) fn new_text(path: &'a str) -> Self {
        Self::Text(Path::new(path))
    }

    pub(crate) fn new_env(env: &'a str) -> Self {
        Self::Env(env)
    }

    pub(crate) fn is_special_key(key: &str) -> bool {
        matches!(key, "$path" | "$env" | "$text")
    }

    pub(crate) fn load_value(&self) -> Result<Value, Error> {
        self.load_value_within(None, &mut Vec::new())
    }

    /// `chain` names the files and environment variables being loaded, outermost first.
    pub(crate) fn load_value_within(
        &self,
        base_dir: Option<&Path>,
        chain: &mut Vec<String>,
    ) -> Result<Value, Error> {
        match self {
            Self::Path(path) => load_value_from_path(path, base_dir, chain),
            Self::Env(name) => load_value_from_env(name, chain),
            Self::Text(path) => load_text_from_path(path, base_dir),
        }
    }
}

fn load_value_from_env(name: &str, chain: &mut Vec<String>) -> Result<Value, Error> {
    let value = std::env::var(name).map_err(|err| {
        // `VarError::NotUnicode` prints the value, which may be a secret.
        let reason = match err {
            VarError::NotPresent => "environment variable not found",
            VarError::NotUnicode(_) => "value is not valid UTF-8",
        };
        Error::Message(format!(
            "failed to read environment variable {name}: {reason}"
        ))
    })?;

    resolve_source(
        parse_string_like_value(&value),
        None,
        format!("$env {name}"),
        chain,
    )
}

/// Resolves the directives inside a loaded source, rejecting a source that is
/// already being loaded further up the chain.
fn resolve_source(
    value: Value,
    base_dir: Option<&Path>,
    source: String,
    chain: &mut Vec<String>,
) -> Result<Value, Error> {
    if let Some(start) = chain.iter().position(|active| *active == source) {
        return Err(Error::Message(format!(
            "circular reference: {} -> {source}",
            chain[start..].join(" -> ")
        )));
    }

    chain.push(source);
    let resolved = value.resolve_within(base_dir, chain)?;
    chain.pop();

    Ok(resolved)
}

/// Text content is a leaf: it is neither parsed nor scanned for directives.
fn load_text_from_path(path: &Path, base_dir: Option<&Path>) -> Result<Value, Error> {
    let (_, content) = read_file(path, base_dir)?;
    Ok(Value::String(content))
}

fn read_file(path: &Path, base_dir: Option<&Path>) -> Result<(PathBuf, String), Error> {
    let resolved = resolve_path(path, base_dir);
    let content = std::fs::read_to_string(&resolved)
        .map_err(|err| Error::Message(format!("failed to read {}: {err}", resolved.display())))?;

    Ok((resolved, content))
}

fn load_value_from_path(
    path: &Path,
    base_dir: Option<&Path>,
    chain: &mut Vec<String>,
) -> Result<Value, Error> {
    let (resolved, content) = read_file(path, base_dir)?;

    let ext = resolved
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);

    let current_base_dir = resolved.parent();

    let value: Value = match ext.as_deref() {
        Some("json") => {
            #[cfg(feature = "json")]
            {
                serde_json::from_str::<Value>(&content).map_err(|err| {
                    Error::Message(format!(
                        "failed to parse JSON from {}: {err}",
                        resolved.display()
                    ))
                })?
            }
            #[cfg(not(feature = "json"))]
            {
                return Err(Error::Message(format!(
                    "JSON support is not enabled, cannot load {}",
                    resolved.display()
                )));
            }
        }
        Some("json5") => {
            #[cfg(feature = "json5")]
            {
                json5::from_str::<Value>(&content).map_err(|err| {
                    Error::Message(format!(
                        "failed to parse JSON5 from {}: {err}",
                        resolved.display()
                    ))
                })?
            }
            #[cfg(not(feature = "json5"))]
            {
                return Err(Error::Message(format!(
                    "JSON5 support is not enabled, cannot load {}",
                    resolved.display()
                )));
            }
        }
        Some("toml") => {
            #[cfg(feature = "toml")]
            {
                toml::from_str::<Value>(&content).map_err(|err| {
                    Error::Message(format!(
                        "failed to parse TOML from {}: {}",
                        resolved.display(),
                        describe_toml_error(&err, &content)
                    ))
                })?
            }
            #[cfg(not(feature = "toml"))]
            {
                return Err(Error::Message(format!(
                    "TOML support is not enabled, cannot load {}",
                    resolved.display()
                )));
            }
        }
        Some("yaml") | Some("yml") => {
            #[cfg(feature = "yaml")]
            {
                load_yaml_value(&content, &resolved)?
            }
            #[cfg(not(feature = "yaml"))]
            {
                return Err(Error::Message(format!(
                    "YAML loading is not enabled, cannot load {}",
                    resolved.display()
                )));
            }
        }
        Some(ext) => {
            return Err(Error::Message(format!(
                "unsupported file extension .{ext} for {}; use $text to load it as plain text",
                resolved.display()
            )));
        }
        None => {
            return Err(Error::Message(format!(
                "cannot determine file format for {}; use $text to load it as plain text",
                resolved.display()
            )));
        }
    };

    // The same file can be reached through different relative paths or symlinks.
    let source = std::fs::canonicalize(&resolved)
        .unwrap_or_else(|_| resolved.clone())
        .display()
        .to_string();

    resolve_source(value, current_base_dir, source, chain)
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

fn resolve_path(path: &Path, base_dir: Option<&Path>) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(base_dir) = base_dir {
        base_dir.join(path)
    } else {
        path.to_path_buf()
    }
}

/// Parses JSON, falling back to the verbatim text.
///
/// A number or boolean that would not print back as the original text, such as
/// `1.10` or `1e10`, also stays text: it may be a version or a password. Numeric
/// and boolean fields parse it on demand.
#[cfg(feature = "json")]
fn parse_string_like_value(value: &str) -> Value {
    match serde_json::from_str::<Value>(value) {
        Ok(parsed @ (Value::None | Value::String(_) | Value::Dict(_) | Value::List(_))) => parsed,
        Ok(scalar) if scalar.to_string() == value => scalar,
        _ => Value::String(value.to_owned()),
    }
}

/// Without JSON support an environment variable can only be taken verbatim.
#[cfg(not(feature = "json"))]
fn parse_string_like_value(value: &str) -> Value {
    Value::String(value.to_owned())
}

#[cfg(feature = "yaml")]
fn load_yaml_value(content: &str, path: &Path) -> Result<Value, Error> {
    let docs = yaml_rust2::YamlLoader::load_from_str(content).map_err(|err| {
        Error::Message(format!(
            "failed to parse YAML from {}: {err}",
            path.display()
        ))
    })?;

    let Some(doc) = docs.into_iter().next() else {
        return Ok(Value::None);
    };

    yaml_to_value(doc).map_err(|err| {
        Error::Message(format!(
            "failed to convert YAML from {}: {err}",
            path.display()
        ))
    })
}

#[cfg(feature = "yaml")]
fn yaml_to_value(yaml: yaml_rust2::Yaml) -> Result<Value, String> {
    match yaml {
        yaml_rust2::Yaml::Null | yaml_rust2::Yaml::BadValue => Ok(Value::None),
        yaml_rust2::Yaml::Boolean(value) => Ok(Value::Bool(value)),
        yaml_rust2::Yaml::Integer(value) => {
            if value >= 0 {
                Ok(Value::U64(value as u64))
            } else {
                Ok(Value::I64(value))
            }
        }
        yaml_rust2::Yaml::Real(value) => {
            let parsed = value
                .parse::<f64>()
                .map_err(|err| format!("invalid YAML float {value:?}: {err}"))?;
            Ok(Value::Float(parsed))
        }
        yaml_rust2::Yaml::String(value) => Ok(Value::String(value)),
        yaml_rust2::Yaml::Array(values) => values
            .into_iter()
            .map(yaml_to_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List),
        yaml_rust2::Yaml::Hash(map) => {
            let mut values = Map::default();

            for (key, value) in map {
                let key = yaml_key_to_string(key)?;
                let value = yaml_to_value(value)?;
                values.insert(key, value);
            }

            Ok(Value::Dict(values))
        }
        yaml_rust2::Yaml::Alias(alias) => Err(format!("YAML alias {alias} is not supported")),
    }
}

#[cfg(feature = "yaml")]
fn yaml_key_to_string(key: yaml_rust2::Yaml) -> Result<String, String> {
    match key {
        yaml_rust2::Yaml::String(value) => Ok(value),
        yaml_rust2::Yaml::Integer(value) => Ok(value.to_string()),
        yaml_rust2::Yaml::Real(value) => Ok(value),
        yaml_rust2::Yaml::Boolean(value) => Ok(value.to_string()),
        yaml_rust2::Yaml::Null => Ok("null".to_string()),
        yaml_rust2::Yaml::BadValue => Err("invalid YAML mapping key".to_string()),
        yaml_rust2::Yaml::Alias(alias) => Err(format!(
            "YAML alias {alias} is not supported as a mapping key"
        )),
        yaml_rust2::Yaml::Array(_) | yaml_rust2::Yaml::Hash(_) => {
            Err("complex YAML mapping keys are not supported".to_string())
        }
    }
}
