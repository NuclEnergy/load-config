use std::path::{Path, PathBuf};

use serde_core::de::DeserializeOwned;

use crate::{
    Error, Format,
    origin::Origins,
    special::{Context, Special},
    value::Value,
};

#[derive(Debug, Default, Clone)]
pub struct Loader {
    root: Option<PathBuf>,
}

impl Loader {
    pub const fn new() -> Self {
        Self { root: None }
    }

    /// Only allows reading files inside `dir`, after following symlinks.
    ///
    /// Relative paths that are not written in a file are then resolved from `dir`
    /// instead of the working directory. `$env` can still read any variable.
    pub fn root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.root = Some(dir.into());
        self
    }

    pub fn load_path<T>(path: impl AsRef<Path>) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        Self::new().path(&path).load()
    }

    pub fn load_env<T>(name: impl AsRef<str>) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        Self::new().env(&name).load()
    }

    pub fn load_text(path: impl AsRef<Path>) -> Result<String, Error> {
        Self::new().text(&path).load()
    }

    /// Loads configuration from a string, such as one embedded with `include_str!`.
    ///
    /// Relative paths in its directives are resolved from the working directory.
    pub fn load_str<T>(content: impl AsRef<str>, format: Format) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        Self::new().str(&content, format).load()
    }

    pub fn load_value_from_path(path: impl AsRef<Path>) -> Result<Value, Error> {
        Self::new().path(&path).load_value()
    }

    pub fn load_value_from_env(name: impl AsRef<str>) -> Result<Value, Error> {
        Self::new().env(&name).load_value()
    }

    pub fn load_value_from_str(content: impl AsRef<str>, format: Format) -> Result<Value, Error> {
        Self::new().str(&content, format).load_value()
    }

    pub fn path<'a, P: AsRef<Path> + ?Sized>(&self, path: &'a P) -> Source<'a> {
        self.source(Input::Special(Special::Path(path.as_ref())))
    }

    pub fn env<'a, N: AsRef<str> + ?Sized>(&self, name: &'a N) -> Source<'a> {
        self.source(Input::Special(Special::new_env(name.as_ref())))
    }

    pub fn text<'a, P: AsRef<Path> + ?Sized>(&self, path: &'a P) -> Source<'a> {
        self.source(Input::Special(Special::Text(path.as_ref())))
    }

    pub fn str<'a, S: AsRef<str> + ?Sized>(&self, content: &'a S, format: Format) -> Source<'a> {
        self.source(Input::Str(content.as_ref(), format))
    }

    fn source<'a>(&self, input: Input<'a>) -> Source<'a> {
        Source {
            input,
            root: self.root.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source<'a> {
    input: Input<'a>,
    root: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Input<'a> {
    Special(Special<'a>),
    Str(&'a str, Format),
}

impl<'a> Source<'a> {
    pub fn load<T>(&self) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        let (value, origins) = self.resolve()?;
        T::deserialize(value).map_err(|err| err.find_origin(&origins))
    }

    pub fn load_value(&self) -> Result<Value, Error> {
        match self.resolve()?.0 {
            unset @ Value::UnsetEnv(_) => Err(unset.mismatch("")),
            value => Ok(value),
        }
    }

    fn resolve(&self) -> Result<(Value, Origins), Error> {
        let mut context = match &self.root {
            Some(root) => Context::with_root(root)?,
            None => Context::default(),
        };

        match &self.input {
            Input::Special(special) => special.load_value_within(None, &mut context),
            Input::Str(content, format) => format
                .parse(content, "string")?
                .resolve_within(None, &mut context),
        }
    }
}
