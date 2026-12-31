use std::{
    env::VarError,
    path::{Path, PathBuf},
};

use crate::{Error, format::Format, origin::Origins, value::Value};

/// State shared by everything read during one load.
#[derive(Default)]
pub(crate) struct Context {
    /// Names of the files and environment variables being loaded, outermost first.
    chain: Vec<String>,
    root: Option<Root>,
}

struct Root {
    dir: PathBuf,
    canonical: PathBuf,
}

impl Context {
    pub(crate) fn with_root(dir: &Path) -> Result<Self, Error> {
        let canonical = std::fs::canonicalize(dir).map_err(|err| {
            Error::Message(format!(
                "failed to read root directory {}: {err}",
                dir.display()
            ))
        })?;

        Ok(Self {
            chain: Vec::new(),
            root: Some(Root {
                dir: dir.to_path_buf(),
                canonical,
            }),
        })
    }

    /// `base_dir` is the directory of the file that contains the path, if any.
    fn resolve_path(&self, path: &Path, base_dir: Option<&Path>) -> PathBuf {
        let root_dir = self.root.as_ref().map(|root| root.dir.as_path());

        // Joining an absolute path replaces the base.
        match base_dir.or(root_dir) {
            Some(base_dir) => base_dir.join(path),
            None => path.to_path_buf(),
        }
    }

    /// Returns the path to read from, after checking that it is inside the root directory.
    fn authorize(&self, path: &Path) -> Result<PathBuf, Error> {
        let Some(root) = &self.root else {
            return Ok(path.to_path_buf());
        };

        // Symlinks are followed first, so a link cannot lead outside. A missing file
        // gets the same error, to not reveal which files exist outside.
        std::fs::canonicalize(path)
            .ok()
            .filter(|canonical| canonical.starts_with(&root.canonical))
            .ok_or_else(|| {
                Error::Message(format!(
                    "failed to read {}: not found inside the root directory {}",
                    path.display(),
                    root.dir.display()
                ))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Special<'a> {
    Path(&'a Path),
    Env(&'a str),
    Text(&'a Path),
    Glob(&'a Path),
    GlobText(&'a Path),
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

    pub(crate) fn new_glob_text(pattern: &'a str) -> Self {
        Self::GlobText(Path::new(pattern))
    }

    pub(crate) fn new_env(env: &'a str) -> Self {
        Self::Env(env)
    }

    pub(crate) fn is_special_key(key: &str) -> bool {
        matches!(key, "$path" | "$env" | "$text" | "$glob" | "$glob_text")
    }

    pub(crate) fn load_value_within(
        &self,
        base_dir: Option<&Path>,
        context: &mut Context,
    ) -> Result<(Value, Origins), Error> {
        match self {
            Self::Path(path) => {
                load_value_from_path(&context.resolve_path(path, base_dir), context)
            }
            Self::Env(name) => load_value_from_env(name, context),
            Self::Text(path) => load_text_from_path(&context.resolve_path(path, base_dir), context),
            Self::Glob(pattern) => {
                load_values_from_glob(pattern, base_dir, context, load_value_from_path)
            }
            Self::GlobText(pattern) => {
                load_values_from_glob(pattern, base_dir, context, load_text_from_path)
            }
        }
    }
}

fn load_value_from_env(name: &str, context: &mut Context) -> Result<(Value, Origins), Error> {
    let value = match std::env::var(name) {
        Ok(value) => value,
        // Whether this is an error depends on `$default` and on the type of the field.
        Err(VarError::NotPresent) => {
            return Ok((Value::UnsetEnv(name.to_owned()), Origins::default()));
        }
        // The error's own message prints the value, which may be a secret.
        Err(VarError::NotUnicode(_)) => {
            return Err(Error::Message(format!(
                "failed to read environment variable {name}: value is not valid UTF-8"
            )));
        }
    };

    resolve_source(
        parse_string_like_value(&value),
        None,
        format!("$env {name}"),
        &format!("environment variable {name}"),
        context,
    )
}

/// Resolves the directives inside a loaded source, rejecting a source that is
/// already being loaded further up the chain. `name` is how errors refer to it.
fn resolve_source(
    value: Value,
    base_dir: Option<&Path>,
    source: String,
    name: &str,
    context: &mut Context,
) -> Result<(Value, Origins), Error> {
    if let Some(start) = context.chain.iter().position(|active| *active == source) {
        return Err(Error::Message(format!(
            "circular reference: {} -> {source}",
            context.chain[start..].join(" -> ")
        )));
    }

    context.chain.push(source);
    let (value, origins) = value
        .resolve_within(base_dir, context)
        .map_err(|err| err.with_origin(name))?;
    context.chain.pop();

    Ok((value, origins.or_named(name)))
}

/// Loads every matching file with `load_file`, ordered by file name so that the
/// result does not depend on the platform's directory order.
fn load_values_from_glob(
    pattern: &Path,
    base_dir: Option<&Path>,
    context: &mut Context,
    load_file: impl Fn(&Path, &mut Context) -> Result<(Value, Origins), Error>,
) -> Result<(Value, Origins), Error> {
    let name_pattern = pattern.file_name().unwrap_or_default().to_string_lossy();
    let in_directory = pattern
        .parent()
        .is_some_and(|dir| dir.to_string_lossy().contains('*'));

    if in_directory || name_pattern.contains("**") {
        return Err(Error::Message(format!(
            "invalid glob pattern {}: only * in the file name is supported",
            pattern.display()
        )));
    }

    let resolved = context.resolve_path(pattern, base_dir);
    let dir = match resolved.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let read_error =
        |err| Error::Message(format!("failed to read directory {}: {err}", dir.display()));

    let mut names = Vec::new();
    for entry in std::fs::read_dir(context.authorize(dir)?).map_err(read_error)? {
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
    let mut values = Vec::with_capacity(names.len());
    let mut origins = Origins::default();
    for (index, name) in names.iter().enumerate() {
        let (value, origin) =
            load_file(&dir.join(name), context).map_err(|err| err.in_element(index))?;
        origins.add_element(index, origin);
        values.push(value);
    }

    Ok((Value::List(values), origins))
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

fn read_file(path: &Path, context: &Context) -> Result<String, Error> {
    std::fs::read_to_string(context.authorize(path)?)
        .map_err(|err| Error::Message(format!("failed to read {}: {err}", path.display())))
}

/// Text content is a leaf: it is neither parsed nor scanned for directives.
fn load_text_from_path(path: &Path, context: &mut Context) -> Result<(Value, Origins), Error> {
    let text = read_file(path, context)?;
    let origin = Origins::default().or_named(&path.display().to_string());
    Ok((Value::String(text), origin))
}

fn load_value_from_path(path: &Path, context: &mut Context) -> Result<(Value, Origins), Error> {
    let content = read_file(path, context)?;

    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);

    let Some(ext) = ext else {
        return Err(Error::Message(format!(
            "cannot determine file format for {}; use $text or $glob_text to load it as plain text",
            path.display()
        )));
    };
    let Some(format) = Format::from_extension(&ext) else {
        return Err(Error::Message(format!(
            "unsupported file extension .{ext} for {}; use $text or $glob_text to load it as plain text",
            path.display()
        )));
    };
    let name = path.display().to_string();
    let value = format.parse(&content, &name)?;

    // The same file can be reached through different relative paths or symlinks.
    let source = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string();

    resolve_source(value, path.parent(), source, &name, context)
}

/// Parses JSON, falling back to the verbatim text.
///
/// Decimal numbers such as `1.10` or `1e10` also stay text, because they may be a
/// version or a password. So does an integer or boolean surrounded by whitespace.
/// Numeric and boolean fields parse the text on demand.
#[cfg(feature = "json")]
fn parse_string_like_value(value: &str) -> Value {
    match serde_json::from_str::<Value>(value) {
        Ok(parsed @ (Value::None | Value::String(_) | Value::Dict(_) | Value::List(_))) => parsed,
        Ok(scalar) if !matches!(scalar, Value::Float(_)) && scalar.to_string() == value => scalar,
        _ => Value::String(value.to_owned()),
    }
}

/// Without JSON support an environment variable can only be taken verbatim.
#[cfg(not(feature = "json"))]
fn parse_string_like_value(value: &str) -> Value {
    Value::String(value.to_owned())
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
