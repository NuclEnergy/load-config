use std::path::Path;

use serde_core::de::DeserializeOwned;

use crate::{Error, special::Special, value::Value};

#[derive(Debug, Default, Clone, Copy)]
pub struct Loader;

impl Loader {
    pub const fn new() -> Self {
        Self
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

    pub fn load_value_from_path(path: impl AsRef<Path>) -> Result<Value, Error> {
        Self::new().path(&path).load_value()
    }

    pub fn load_value_from_env(name: impl AsRef<str>) -> Result<Value, Error> {
        Self::new().env(&name).load_value()
    }

    pub fn path<'a, P: AsRef<Path> + ?Sized>(&self, path: &'a P) -> Source<'a> {
        Source {
            special: Special::Path(path.as_ref()),
        }
    }

    pub fn env<'a, N: AsRef<str> + ?Sized>(&self, name: &'a N) -> Source<'a> {
        Source {
            special: Special::new_env(name.as_ref()),
        }
    }

    pub fn text<'a, P: AsRef<Path> + ?Sized>(&self, path: &'a P) -> Source<'a> {
        Source {
            special: Special::Text(path.as_ref()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source<'a> {
    special: Special<'a>,
}

impl<'a> Source<'a> {
    pub fn load<T>(&self) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        T::deserialize(self.special.load_value()?)
    }

    pub fn load_value(&self) -> Result<Value, Error> {
        match self.special.load_value()? {
            unset @ Value::UnsetEnv(_) => Err(unset.mismatch("")),
            value => Ok(value),
        }
    }
}
