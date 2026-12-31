use std::path::Path;

use serde_core::de::{Deserialize, DeserializeOwned, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::{
    Error,
    map::Map,
    origin::Origins,
    special::{Context, Special},
};

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    #[default]
    None,
    Bool(bool),
    I64(i64),
    I128(i128),
    U64(u64),
    U128(u128),
    Float(f64),
    String(String),
    Dict(Dict),
    List(List),
    /// A `$env` directive naming a variable that is not set, without a `$default`.
    /// It loads into an `Option` as `None` and is an error for any other type.
    UnsetEnv(String),
}

pub(crate) type List = Vec<Value>;
pub(crate) type Dict = Map<String, Value>;

/// The `toml` crate hands a datetime to serde as a map with this single key.
pub(crate) const TOML_DATETIME_KEY: &str = "$__toml_private_datetime";

macro_rules! impl_from {
    ($variant:ident => $($ty:ty),+ $(,)?) => {
        $(
            impl From<$ty> for Value {
                fn from(value: $ty) -> Self {
                    Self::$variant(value.into())
                }
            }
        )+
    };
}

impl_from!(Bool => bool);
impl_from!(I64 => i8, i16, i32, i64);
impl_from!(I128 => i128);
impl_from!(U64 => u8, u16, u32, u64);
impl_from!(U128 => u128);

impl From<isize> for Value {
    fn from(value: isize) -> Self {
        Self::I128(value as i128)
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Self {
        Self::U128(value as u128)
    }
}
impl_from!(Float => f32, f64);
impl_from!(String => String);

impl<'a> From<&'a str> for Value {
    fn from(value: &'a str) -> Self {
        Self::String(value.into())
    }
}

impl<T> From<Option<T>> for Value
where
    T: Into<Self>,
{
    fn from(value: Option<T>) -> Self {
        match value {
            Some(value) => value.into(),
            None => Self::None,
        }
    }
}

impl<T> From<Map<String, T>> for Value
where
    T: Into<Value>,
{
    fn from(values: Map<String, T>) -> Self {
        let values = values.into_iter().map(|(k, v)| (k, v.into())).collect();
        Self::Dict(values)
    }
}

impl<T> From<Vec<T>> for Value
where
    T: Into<Value>,
{
    fn from(values: Vec<T>) -> Self {
        Self::List(values.into_iter().map(T::into).collect())
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::fmt::Write;

        match self {
            Self::None | Self::UnsetEnv(_) => write!(f, "None"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::String(value) => write!(f, "{value}"),
            Self::I64(value) => write!(f, "{value}"),
            Self::U64(value) => write!(f, "{value}"),
            Self::I128(value) => write!(f, "{value}"),
            Self::U128(value) => write!(f, "{value}"),
            Self::Float(value) => write!(f, "{value}"),
            Self::Dict(dict) => {
                let mut s = String::new();
                for (k, v) in dict.iter() {
                    write!(s, "{k}: {v}, ")?;
                }
                write!(f, "{{ {s} }}")
            }
            Self::List(list) => {
                let mut s = String::new();
                for e in list.iter() {
                    write!(s, "{e}, ")?;
                }
                write!(f, "[{s:?}]")
            }
        }
    }
}

impl Value {
    pub fn deserialize_into<T>(&self) -> Result<T, Error>
    where
        T: DeserializeOwned,
    {
        T::deserialize(self.clone())
    }

    pub fn resolve_specials(self, base_dir: Option<&Path>) -> Result<Self, Error> {
        self.resolve_within(base_dir, &mut Context::default())
            .map(|(value, _)| value)
    }

    pub(crate) fn resolve_within(
        self,
        base_dir: Option<&Path>,
        context: &mut Context,
    ) -> Result<(Self, Origins), Error> {
        match self {
            Self::Dict(dict) => Self::resolve_dict_specials(dict, base_dir, context),
            Self::List(list) => {
                let mut resolved = Vec::with_capacity(list.len());
                let mut origins = Origins::default();
                for (index, value) in list.into_iter().enumerate() {
                    let (value, origin) = value
                        .resolve_within(base_dir, context)
                        .map_err(|err| err.in_element(index))?;
                    origins.add_element(index, origin);
                    resolved.push(value);
                }
                Ok((Self::List(resolved), origins))
            }
            value => Ok((value, Origins::default())),
        }
    }

    fn resolve_members(
        members: Dict,
        base_dir: Option<&Path>,
        context: &mut Context,
    ) -> Result<(Dict, Origins), Error> {
        let mut resolved = Map::default();
        let mut origins = Origins::default();
        for (key, value) in members {
            let (value, origin) = value
                .resolve_within(base_dir, context)
                .map_err(|err| err.in_member(&key))?;
            origins.add_member(&key, origin);
            resolved.insert(key, value);
        }
        Ok((resolved, origins))
    }

    fn resolve_dict_specials(
        dict: Dict,
        base_dir: Option<&Path>,
        context: &mut Context,
    ) -> Result<(Self, Origins), Error> {
        let mut directive = None;
        let mut default = None;
        let mut members = Map::default();

        for (key, value) in dict {
            if key == "$default" {
                default = Some(value);
            } else if Special::is_special_key(&key) {
                if let Some((other, _)) = directive {
                    // Without `preserve_order`, the members come in random order.
                    let (first, second) = if other < key {
                        (other, key)
                    } else {
                        (key, other)
                    };
                    return Err(Error::Message(format!(
                        "special members {first} and {second} cannot be combined"
                    )));
                }
                directive = Some((key, value));
            } else {
                members.insert(key, value);
            }
        }

        if default.is_some() && !matches!(&directive, Some((key, _)) if key == "$env") {
            return Err(Error::Message(
                "special member $default can only be used with $env".to_string(),
            ));
        }

        let Some((key, value)) = directive else {
            let (resolved, origins) = Self::resolve_members(members, base_dir, context)?;
            return Ok((Self::Dict(resolved), origins));
        };

        if !members.is_empty() && key != "$path" {
            return Err(Error::Message(format!(
                "special member {key} cannot be combined with other members"
            )));
        }

        let Value::String(raw) = value else {
            return Err(Error::Message(format!(
                "special member {key} expects a string value"
            )));
        };

        let special = match key.as_str() {
            "$path" => Special::new_path(&raw),
            "$env" => Special::new_env(&raw),
            "$text" => Special::new_text(&raw),
            "$glob" => Special::new_glob(&raw),
            "$glob_text" => Special::new_glob_text(&raw),
            _ => unreachable!("checked by is_special_key"),
        };

        let loaded = special.load_value_within(base_dir, context)?;

        if !members.is_empty() {
            let (Self::Dict(base), base_origins) = loaded else {
                return Err(loaded.0.mismatch(
                    "special member $path must load a map to combine it with other members, got",
                ));
            };
            let (overrides, override_origins) = Self::resolve_members(members, base_dir, context)?;
            let (merged, origins) = merge(base, base_origins, overrides, override_origins);
            return Ok((Self::Dict(merged), origins));
        }

        match (loaded, default) {
            ((Self::UnsetEnv(_), _), Some(default)) => default.resolve_within(base_dir, context),
            (loaded, _) => Ok(loaded),
        }
    }

    /// Reports a value of the wrong type. Names only its kind, because the value
    /// itself may be a secret.
    pub(crate) fn mismatch(&self, expectation: &str) -> Error {
        let kind = match self {
            Self::None => "null",
            Self::Bool(_) => "boolean",
            Self::I64(_) | Self::I128(_) | Self::U64(_) | Self::U128(_) => "integer",
            Self::Float(_) => "float",
            Self::String(_) => "string",
            Self::Dict(_) => "map",
            Self::List(_) => "sequence",
            Self::UnsetEnv(name) => {
                return Error::Message(format!(
                    "failed to read environment variable {name}: environment variable not found"
                ));
            }
        };

        Error::Message(format!("{expectation} {kind}"))
    }
}

/// Overrides members of `base`. Maps are merged and anything else is replaced.
fn merge(
    mut base: Dict,
    mut base_origins: Origins,
    overrides: Dict,
    mut override_origins: Origins,
) -> (Dict, Origins) {
    let mut origins = override_origins.same_name();
    for key in base.keys() {
        origins.add_member(key, base_origins.take_member(key));
    }

    for (key, value) in overrides {
        let mut origin = override_origins.take_member(&key);

        match (base.get_mut(&key), value) {
            // An unset variable has nothing to override with.
            (Some(_), Value::UnsetEnv(_)) => continue,
            (Some(Value::Dict(old)), Value::Dict(new)) => {
                (*old, origin) = merge(std::mem::take(old), origins.take_member(&key), new, origin);
            }
            (Some(old), new) => *old = new,
            (None, new) => {
                base.insert(key.clone(), new);
            }
        }

        origins.add_member(&key, origin);
    }

    (base, origins)
}

fn parse_text<T: std::str::FromStr>(text: &str, target: &str) -> Result<T, Error> {
    text.trim().parse().map_err(|_| {
        Error::Message(format!(
            "invalid type for {target}: string that is not a valid {target}"
        ))
    })
}

impl<'de> Deserialize<'de> for Value {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ValueVisitor;

        impl<'de> Visitor<'de> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("any valid configuration value")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(Value::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                Ok(Value::I64(value))
            }

            fn visit_i128<E>(self, value: i128) -> Result<Self::Value, E> {
                Ok(Value::I128(value))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                Ok(Value::U64(value))
            }

            fn visit_u128<E>(self, value: u128) -> Result<Self::Value, E> {
                Ok(Value::U128(value))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
                Ok(Value::Float(value))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde_core::de::Error,
            {
                Ok(Value::String(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                Ok(Value::String(value))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(Value::None)
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(Value::None)
            }

            fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                Deserialize::deserialize(deserializer)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut values = Vec::new();

                while let Some(value) = seq.next_element::<Value>()? {
                    values.push(value);
                }

                Ok(Value::List(values))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut values = Map::default();

                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    values.insert(key, value);
                }

                if values.len() == 1
                    && let Some(datetime @ Value::String(_)) = values.get_mut(TOML_DATETIME_KEY)
                {
                    return Ok(std::mem::take(datetime));
                }

                Ok(Value::Dict(values))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

impl TryFrom<Value> for bool {
    type Error = Error;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::Bool(bool) => Ok(bool),
            Value::I64(i64) => Ok(i64 != 0),
            Value::I128(i128) => Ok(i128 != 0),
            Value::U64(u64) => Ok(u64 != 0),
            Value::U128(u128) => Ok(u128 != 0),
            Value::Float(f64) => Ok(f64 != 0.0),
            Value::String(string) => parse_text(&string, "bool"),
            other => Err(other.mismatch("invalid type for bool:")),
        }
    }
}

impl TryFrom<Value> for String {
    type Error = Error;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::String(string) => Ok(string),
            Value::Bool(bool) => Ok(bool.to_string()),
            Value::I64(i64) => Ok(i64.to_string()),
            Value::I128(i128) => Ok(i128.to_string()),
            Value::U64(u64) => Ok(u64.to_string()),
            Value::U128(u128) => Ok(u128.to_string()),
            // The original text is lost: `1.10` would become "1.1".
            Value::Float(_) => Err(Error::Message(
                "invalid type for string: decimal number, put it in quotes to keep its exact text"
                    .to_string(),
            )),
            other => Err(other.mismatch("invalid type for string:")),
        }
    }
}

impl TryFrom<Value> for f64 {
    type Error = Error;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::I64(i64) => Ok(i64 as f64),
            Value::I128(i128) => Ok(i128 as f64),
            Value::U64(u64) => Ok(u64 as f64),
            Value::U128(u128) => Ok(u128 as f64),
            Value::Float(f64) => Ok(f64),
            Value::String(string) => parse_text(&string, "f64"),
            other => Err(other.mismatch("invalid type for f64:")),
        }
    }
}

impl TryFrom<Value> for f32 {
    type Error = Error;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let float: f64 = value.try_into()?;
        if !float.is_finite() {
            return Err(Error::Message(
                "invalid type for f32: non-finite float".to_string(),
            ));
        }
        if float < f32::MIN as f64 || float > f32::MAX as f64 {
            return Err(Error::Message(
                "invalid type for f32: out of range".to_string(),
            ));
        }
        Ok(float as f32)
    }
}

macro_rules! impl_try_from_for_integers {
    ($($target:ident),+ $(,)?) => {
        $(
            impl TryFrom<Value> for $target {
                type Error = Error;

                fn try_from(value: Value) -> Result<Self, Self::Error> {
                    let target = stringify!($target);

                    match value {
                        Value::I64(int) => int.try_into().ok(),
                        Value::I128(int) => int.try_into().ok(),
                        Value::U64(int) => int.try_into().ok(),
                        Value::U128(int) => int.try_into().ok(),
                        Value::Float(float) => return whole_number(float, target)?.try_into(),
                        Value::String(string) => return parse_text(&string, target),
                        other => {
                            return Err(other.mismatch(&format!("invalid type for {target}:")));
                        }
                    }
                    .ok_or_else(|| {
                        Error::Message(format!("invalid type for {target}: out of range"))
                    })
                }
            }
        )+
    };
}

impl_try_from_for_integers!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

/// Converts a float such as `3306.0` to an integer, refusing to round.
fn whole_number(float: f64, target: &str) -> Result<Value, Error> {
    let problem = if !float.is_finite() {
        "non-finite float"
    } else if float.fract() != 0.0 {
        "number with a fractional part"
    } else if float < i128::MIN as f64 || float >= u128::MAX as f64 {
        "out of range"
    } else if float < 0.0 {
        return Ok(Value::I128(float as i128));
    } else {
        return Ok(Value::U128(float as u128));
    };

    Err(Error::Message(format!(
        "invalid type for {target}: {problem}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "json")]
    #[test]
    fn deserialize_value_keeps_plain_map_before_resolution() {
        let json = serde_json::json!({
            "config": {
                "$path": "tests/database.json"
            }
        });

        let value: Value = serde_json::from_value(json).unwrap();

        let expected = Value::Dict(Map::from([(
            "config".to_string(),
            Value::Dict(Map::from([(
                "$path".to_string(),
                Value::String("tests/database.json".into()),
            )])),
        )]));

        assert_eq!(value, expected);
    }

    #[test]
    fn resolve_specials_rejects_non_string_special_value() {
        let value = Value::Dict(Map::from([(
            "config".to_string(),
            Value::Dict(Map::from([("$path".to_string(), Value::U64(123))])),
        )]));

        let err = value.resolve_specials(None).unwrap_err();
        let msg = err.to_string();

        assert!(msg.contains("special member $path expects a string value"));
    }

    #[cfg(feature = "json")]
    #[test]
    fn resolve_specials_recursively_resolves_special_path() {
        let value = Value::Dict(Map::from([(
            "config".to_string(),
            Value::Dict(Map::from([(
                "$path".to_string(),
                Value::String("tests/database.json".into()),
            )])),
        )]));

        let resolved = value.resolve_specials(None).unwrap();

        let expected = Value::Dict(Map::from([(
            "config".to_string(),
            Value::Dict(Map::from([
                ("host".to_string(), Value::String("127.0.0.1".into())),
                ("port".to_string(), Value::U64(3306)),
                ("username".to_string(), Value::String("mysql".into())),
                (
                    "password".to_string(),
                    Value::String("mysql_password".into()),
                ),
                ("database".to_string(), Value::String("mysql".into())),
            ])),
        )]));

        assert_eq!(resolved, expected);
    }

    #[test]
    fn resolve_specials_propagates_special_resolution_error() {
        let value = Value::Dict(Map::from([(
            "config".to_string(),
            Value::Dict(Map::from([(
                "$path".to_string(),
                Value::String("tests/not-found.json".into()),
            )])),
        )]));

        let err = value.resolve_specials(None).unwrap_err();
        let msg = err.to_string();

        assert!(msg.contains("failed to read tests/not-found.json"));
    }

    #[derive(Debug, serde::Deserialize, PartialEq)]
    struct Database {
        host: String,
        port: u16,
        username: String,
        password: String,
        database: String,
    }

    #[test]
    fn deserialize_value_into_typed_config() {
        let value = Value::Dict(Map::from([
            ("host".to_string(), Value::String("127.0.0.1".to_string())),
            ("port".to_string(), Value::U64(3306)),
            ("username".to_string(), Value::String("mysql".to_string())),
            (
                "password".to_string(),
                Value::String("mysql_password".to_string()),
            ),
            ("database".to_string(), Value::String("mysql".to_string())),
        ]));

        let database: Database = value.deserialize_into().unwrap();

        assert_eq!(
            database,
            Database {
                host: "127.0.0.1".into(),
                port: 3306,
                username: "mysql".into(),
                password: "mysql_password".into(),
                database: "mysql".into(),
            }
        );
    }
}
