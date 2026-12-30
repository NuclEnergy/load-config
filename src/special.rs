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
    #[serde(rename = "$glob")]
    Glob(&'a Path),
}

impl<'a> Special<'a> {
    pub(crate) fn new_path(path: &'a str) -> Self {
        Self::Path(Path::new(path))
    }

    pub(crate) fn new_text(path: &'a str) -> Self {
        Self::Text(Path::new(path))
    }

    pub(crate) fn new_glob(pattern: &'a str) -> Self {
        Self::Glob(Path::new(pattern))
    }

    pub(crate) fn new_env(env: &'a str) -> Self {
        Self::Env(env)
    }

    pub(crate) fn is_special_key(key: &str) -> bool {
        matches!(key, "$path" | "$env" | "$text" | "$glob")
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
            Self::Glob(pattern) => load_values_from_glob(pattern, base_dir, chain),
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

/// Loads every matching file as `$path` would, ordered by file name so that the
/// result does not depend on the platform's directory order.
fn load_values_from_glob(
    pattern: &Path,
    base_dir: Option<&Path>,
    chain: &mut Vec<String>,
) -> Result<Value, Error> {
    let name_pattern = pattern.file_name().unwrap_or_default().to_string_lossy();
    let in_directory = pattern
        .parent()
        .is_some_and(|dir| dir.to_string_lossy().contains('*'));

    if in_directory || name_pattern.contains("**") {
        return Err(Error::Message(format!(
            "invalid $glob pattern {}: only * in the file name is supported",
            pattern.display()
        )));
    }

    let resolved = resolve_path(pattern, base_dir);
    let dir = match resolved.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let read_error =
        |err| Error::Message(format!("failed to read directory {}: {err}", dir.display()));

    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(read_error)? {
        let name = entry.map_err(read_error)?.file_name();
        let text = name.to_string_lossy();
        let is_hidden = text.starts_with('.') && !name_pattern.starts_with('.');

        // Only directories are skipped: a broken symlink should fail to load, not vanish.
        if !is_hidden && matches_wildcard(&name_pattern, &text) && !dir.join(&name).is_dir() {
            names.push(name);
        }
    }

    if names.is_empty() {
        return Err(Error::Message(format!(
            "no files match {}",
            resolved.display()
        )));
    }

    names.sort();
    names
        .iter()
        .map(|name| load_value_from_path(&dir.join(name), None, chain))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::List)
}

/// Matches `name` against a pattern in which `*` stands for any run of characters.
fn matches_wildcard(pattern: &str, name: &str) -> bool {
    let Some((prefix, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let (middle, suffix) = rest.rsplit_once('*').unwrap_or(("", rest));

    let Some(mut remaining) = name
        .strip_prefix(prefix)
        .and_then(|name| name.strip_suffix(suffix))
    else {
        return false;
    };

    for part in middle.split('*') {
        let Some(start) = remaining.find(part) else {
            return false;
        };
        remaining = &remaining[start + part.len()..];
    }

    true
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

    let convert = || {
        let mut docs = docs.into_iter();
        let doc = docs.next();

        if docs.next().is_some() {
            return Err(Error::Message(
                "multiple YAML documents in one file are not supported".to_string(),
            ));
        }

        doc.map_or(Ok(Value::None), yaml_to_value)
    };

    convert().map_err(|err| {
        Error::Message(format!(
            "failed to convert YAML from {}: {err}",
            path.display()
        ))
    })
}

#[cfg(feature = "yaml")]
fn yaml_to_value(yaml: yaml_rust2::Yaml) -> Result<Value, Error> {
    match yaml {
        yaml_rust2::Yaml::Null => Ok(Value::None),
        // Produced for `!!int abc` and for an alias inside its own anchor.
        yaml_rust2::Yaml::BadValue => Err(Error::Message(
            "invalid YAML value: it does not match its tag or refers to itself".to_string(),
        )),
        yaml_rust2::Yaml::Boolean(value) => Ok(Value::Bool(value)),
        yaml_rust2::Yaml::Integer(value) => {
            if value >= 0 {
                Ok(Value::U64(value as u64))
            } else {
                Ok(Value::I64(value))
            }
        }
        yaml_rust2::Yaml::Real(text) => yaml_real_to_value(text),
        yaml_rust2::Yaml::String(value) => Ok(Value::String(value)),
        yaml_rust2::Yaml::Array(values) => values
            .into_iter()
            .enumerate()
            .map(|(index, value)| yaml_to_value(value).map_err(|err| err.in_element(index)))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List),
        yaml_rust2::Yaml::Hash(map) => {
            let mut values = Map::default();

            for (key, value) in map {
                let key = yaml_key_to_string(key)?;
                if key == "<<" {
                    return Err(Error::Message(
                        "YAML merge keys (<<) are not supported".to_string(),
                    ));
                }

                let value = yaml_to_value(value).map_err(|err| err.in_member(&key))?;
                values.insert(key, value);
            }

            Ok(Value::Dict(values))
        }
        yaml_rust2::Yaml::Alias(alias) => Err(Error::Message(format!(
            "YAML alias {alias} is not supported"
        ))),
    }
}

/// `yaml-rust2` also reports integers outside the `i64` range as `Real`.
#[cfg(feature = "yaml")]
fn yaml_real_to_value(text: String) -> Result<Value, Error> {
    if text.parse::<i64>().is_err() {
        if let Ok(int) = text.parse() {
            return Ok(Value::U64(int));
        }
        if let Ok(int) = text.parse() {
            return Ok(Value::U128(int));
        }
        if let Ok(int) = text.parse() {
            return Ok(Value::I128(int));
        }
    }

    // Unlike `str::parse`, this knows the YAML spellings `.inf` and `.nan`.
    yaml_rust2::Yaml::Real(text)
        .as_f64()
        .map(Value::Float)
        .ok_or_else(|| Error::Message("invalid YAML float".to_string()))
}

#[cfg(feature = "yaml")]
fn yaml_key_to_string(key: yaml_rust2::Yaml) -> Result<String, Error> {
    match key {
        yaml_rust2::Yaml::String(value) => Ok(value),
        yaml_rust2::Yaml::Integer(value) => Ok(value.to_string()),
        yaml_rust2::Yaml::Real(value) => Ok(value),
        yaml_rust2::Yaml::Boolean(value) => Ok(value.to_string()),
        yaml_rust2::Yaml::Null => Ok("null".to_string()),
        yaml_rust2::Yaml::BadValue => Err(Error::Message("invalid YAML mapping key".to_string())),
        yaml_rust2::Yaml::Alias(alias) => Err(Error::Message(format!(
            "YAML alias {alias} is not supported as a mapping key"
        ))),
        yaml_rust2::Yaml::Array(_) | yaml_rust2::Yaml::Hash(_) => Err(Error::Message(
            "complex YAML mapping keys are not supported".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::matches_wildcard;

    #[test]
    fn wildcard_matching() {
        for (pattern, name, expected) in [
            ("*", "a.toml", true),
            ("*.toml", "a.toml", true),
            ("*.toml", ".toml", true),
            ("*.toml", "a.toml.bak", false),
            ("a*", "a", true),
            ("a*a", "a", false),
            ("a*a", "aa", true),
            ("svc-*.json", "svc-orders.json", true),
            ("svc-*.json", "orders.json", false),
            ("*-api-*.json", "orders-api-v1.json", true),
            ("*-api-*.json", "orders-api.json", false),
            ("a*b*c*d", "a1b2c3d", true),
            ("a*b*c*d", "a1c2b3d", false),
            ("*配置*", "数据库配置.toml", true),
            ("a.toml", "a.toml", true),
            ("a.toml", "b.toml", false),
        ] {
            assert_eq!(
                matches_wildcard(pattern, name),
                expected,
                "{pattern} {name}"
            );
        }
    }
}
