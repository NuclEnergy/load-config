use serde_core::de::{self, IntoDeserializer, value::StrDeserializer};

use crate::{
    Error,
    value::{Dict, TOML_DATETIME_KEY, Value},
};

impl<'de> de::Deserializer<'de> for Value {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Self::None => visitor.visit_unit(),
            Self::Bool(b) => visitor.visit_bool(b),
            Self::I64(i) => visitor.visit_i64(i),
            Self::I128(i) => visitor.visit_i128(i),
            Self::U64(u) => visitor.visit_u64(u),
            Self::U128(u) => visitor.visit_u128(u),
            Self::Float(f) => visitor.visit_f64(f),
            Self::String(s) => visitor.visit_string(s),
            Self::Dict(map) => visitor.visit_map(MapAccess::new(map)),
            Self::List(values) => visit_list(values, visitor),
        }
    }

    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_bool(bool::try_from(self)?)
    }

    fn deserialize_i8<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_i8(i8::try_from(self)?)
    }

    fn deserialize_i16<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_i16(i16::try_from(self)?)
    }

    fn deserialize_i32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_i32(i32::try_from(self)?)
    }

    fn deserialize_i64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_i64(i64::try_from(self)?)
    }

    fn deserialize_i128<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_i128(i128::try_from(self)?)
    }

    fn deserialize_u8<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_u8(u8::try_from(self)?)
    }

    fn deserialize_u16<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_u16(u16::try_from(self)?)
    }

    fn deserialize_u32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_u32(u32::try_from(self)?)
    }

    fn deserialize_u64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_u64(u64::try_from(self)?)
    }

    fn deserialize_u128<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_u128(u128::try_from(self)?)
    }

    fn deserialize_f32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_f32(f32::try_from(self)?)
    }

    fn deserialize_f64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_f64(f64::try_from(self)?)
    }

    fn deserialize_char<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let string = String::try_from(self)?;
        let mut chars = string.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => visitor.visit_char(ch),
            _ => Err(Error::Message(
                "invalid type for char: expected a single character string".to_string(),
            )),
        }
    }

    fn deserialize_str<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let string = String::try_from(self)?;
        visitor.visit_string(string)
    }

    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_string(String::try_from(self)?)
    }

    fn deserialize_bytes<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Value::String(s) => visitor.visit_byte_buf(s.into_bytes()),
            Value::List(values) => {
                let bytes = values
                    .into_iter()
                    .map(u8::try_from)
                    .collect::<Result<Vec<_>, _>>()?;
                visitor.visit_byte_buf(bytes)
            }
            other => Err(Error::Message(format!(
                "invalid type for bytes: expected string or sequence, got {}",
                other.kind()
            ))),
        }
    }

    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Value::None => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_unit<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Value::None => visitor.visit_unit(),
            other => Err(Error::Message(format!(
                "invalid type for unit: expected null, got {}",
                other.kind()
            ))),
        }
    }

    fn deserialize_unit_struct<V>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Value::List(values) => visit_list(values, visitor),
            other => Err(Error::Message(format!(
                "invalid type for sequence: expected list, got {}",
                other.kind()
            ))),
        }
    }

    fn deserialize_tuple<V>(self, _len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self {
            Value::Dict(map) => visitor.visit_map(MapAccess::new(map)),
            other => Err(Error::Message(format!(
                "invalid type for map: expected dict, got {}",
                other.kind()
            ))),
        }
    }

    fn deserialize_struct<V>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        // `toml::value::Datetime` expects the map that `Value` replaced with a string.
        if fields == [TOML_DATETIME_KEY] && matches!(self, Value::String(_)) {
            let datetime = Dict::from_iter([(TOML_DATETIME_KEY.to_string(), self)]);
            return visitor.visit_map(MapAccess::new(datetime));
        }

        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V>(
        self,
        name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_enum(EnumAccess { value: self, name })
    }

    fn deserialize_identifier<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_string(visitor)
    }

    fn deserialize_ignored_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_unit()
    }
}

/// Fails if the visitor leaves elements behind, as a tuple does with a longer list.
fn visit_list<'de, V>(values: Vec<Value>, visitor: V) -> Result<V::Value, Error>
where
    V: de::Visitor<'de>,
{
    let len = values.len();
    let mut access = SeqAccess::new(values);
    let visited = visitor.visit_seq(&mut access)?;

    if access.elements.len() == 0 {
        Ok(visited)
    } else {
        Err(de::Error::invalid_length(len, &"fewer elements"))
    }
}

struct MapAccess {
    entries: <Dict as IntoIterator>::IntoIter,
    current: Option<(String, Value)>,
}

impl MapAccess {
    fn new(map: Dict) -> Self {
        Self {
            entries: map.into_iter(),
            current: None,
        }
    }
}

impl<'de> de::MapAccess<'de> for MapAccess {
    type Error = Error;

    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: de::DeserializeSeed<'de>,
    {
        let Some((key, value)) = self.entries.next() else {
            return Ok(None);
        };

        // Going through `Value` lets keys be numbers, booleans, enums and newtypes.
        let parsed = seed
            .deserialize(Value::String(key.clone()))
            .map_err(|err| err.in_member(&key))?;
        self.current = Some((key, value));

        Ok(Some(parsed))
    }

    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let (key, value) = self
            .current
            .take()
            .ok_or_else(|| Error::Message("missing map value".to_string()))?;
        seed.deserialize(value).map_err(|err| err.in_member(&key))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len())
    }
}

struct SeqAccess {
    elements: std::iter::Enumerate<std::vec::IntoIter<Value>>,
}

impl SeqAccess {
    fn new(elements: Vec<Value>) -> Self {
        Self {
            elements: elements.into_iter().enumerate(),
        }
    }
}

impl<'de> de::SeqAccess<'de> for SeqAccess {
    type Error = Error;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        match self.elements.next() {
            Some((index, value)) => seed
                .deserialize(value)
                .map(Some)
                .map_err(|err| err.in_element(index)),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        let (lower, upper) = self.elements.size_hint();
        match upper {
            Some(upper) if lower == upper => Some(upper),
            _ => None,
        }
    }
}

struct EnumAccess {
    value: Value,
    name: &'static str,
}

impl<'de> de::EnumAccess<'de> for EnumAccess {
    type Error = Error;
    type Variant = Self;

    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let variant = match &self.value {
            Value::String(name) => Some(name),
            Value::Dict(table) if table.len() == 1 => table.keys().next(),
            _ => None,
        }
        .ok_or_else(|| {
            Error::Message(format!(
                "value of enum {} should be represented by either string or table with exactly one key",
                self.name
            ))
        })?;

        // Unknown names are left to serde, which knows about `#[serde(other)]`.
        let deserializer: StrDeserializer<'_, Error> = variant.as_str().into_deserializer();
        let variant = seed.deserialize(deserializer)?;

        Ok((variant, self))
    }
}

impl<'de> de::VariantAccess<'de> for EnumAccess {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Self::Error> {
        match self.value {
            Value::String(_) => Ok(()),
            Value::Dict(ref t) if t.len() == 1 => Ok(()),
            _ => Err(Error::Message(format!(
                "invalid unit variant representation for enum {}",
                self.name
            ))),
        }
    }

    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        match self.value {
            Value::Dict(t) => {
                let (name, value) = t.into_iter().next().ok_or_else(|| {
                    Error::Message(format!(
                        "missing newtype variant value for enum {}",
                        self.name
                    ))
                })?;
                seed.deserialize(value).map_err(|err| err.in_member(&name))
            }
            _ => Err(Error::Message(format!(
                "invalid newtype variant representation for enum {}",
                self.name
            ))),
        }
    }

    fn tuple_variant<V>(self, _len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self.value {
            Value::Dict(t) => {
                let (name, value) = t.into_iter().next().ok_or_else(|| {
                    Error::Message(format!(
                        "missing tuple variant value for enum {}",
                        self.name
                    ))
                })?;
                de::Deserializer::deserialize_seq(value, visitor)
                    .map_err(|err| err.in_member(&name))
            }
            _ => Err(Error::Message(format!(
                "invalid tuple variant representation for enum {}",
                self.name
            ))),
        }
    }

    fn struct_variant<V>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        match self.value {
            Value::Dict(t) => {
                let (name, value) = t.into_iter().next().ok_or_else(|| {
                    Error::Message(format!(
                        "missing struct variant value for enum {}",
                        self.name
                    ))
                })?;
                de::Deserializer::deserialize_map(value, visitor)
                    .map_err(|err| err.in_member(&name))
            }
            _ => Err(Error::Message(format!(
                "invalid struct variant representation for enum {}",
                self.name
            ))),
        }
    }
}
