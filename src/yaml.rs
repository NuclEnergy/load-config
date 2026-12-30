use std::{collections::HashMap, path::Path};

use yaml_rust2::{
    Event, Yaml, YamlLoader,
    parser::{EventReceiver, Parser},
};

use crate::{Error, map::Map, value::Value};

/// Limit on the data copied by aliases, counted as one per node plus its text length.
/// Without it, a few hundred bytes of nested aliases expand to gigabytes.
const MAX_ALIAS_COPIES: usize = 1_000_000;

/// Measures how much data the aliases copy, without copying it.
#[derive(Default)]
struct AliasCopies {
    total: usize,
    /// Expanded size of each anchored node.
    anchors: HashMap<usize, usize>,
    /// Anchor and size so far of the sequences and mappings being read.
    open: Vec<(usize, usize)>,
}

impl AliasCopies {
    fn add_node(&mut self, anchor: usize, size: usize) {
        // Anchor ids start at 1.
        if anchor > 0 {
            self.anchors.insert(anchor, size);
        }
        if let Some((_, parent_size)) = self.open.last_mut() {
            *parent_size = parent_size.saturating_add(size);
        }
    }
}

impl EventReceiver for AliasCopies {
    fn on_event(&mut self, event: Event) {
        match event {
            Event::Scalar(text, _, anchor, _) => self.add_node(anchor, 1 + text.len()),
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                self.open.push((anchor, 1));
            }
            Event::SequenceEnd | Event::MappingEnd => {
                if let Some((anchor, size)) = self.open.pop() {
                    self.add_node(anchor, size);
                }
            }
            Event::Alias(anchor) => {
                let size = self.anchors.get(&anchor).copied().unwrap_or(1);
                self.total = self.total.saturating_add(size);
                self.add_node(0, size);
            }
            _ => {}
        }
    }
}

pub(crate) fn load_yaml_value(content: &str, path: &Path) -> Result<Value, Error> {
    let parse_error = |err| {
        Error::Message(format!(
            "failed to parse YAML from {}: {err}",
            path.display()
        ))
    };

    // The loader copies the anchored value for every alias, so check the size first.
    if content.contains('*') {
        let mut copies = AliasCopies::default();
        Parser::new_from_str(content)
            .load(&mut copies, true)
            .map_err(parse_error)?;

        if copies.total > MAX_ALIAS_COPIES {
            return Err(Error::Message(format!(
                "failed to load YAML from {}: its aliases expand to too much data",
                path.display()
            )));
        }
    }

    let docs = YamlLoader::load_from_str(content).map_err(parse_error)?;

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

fn yaml_to_value(yaml: Yaml) -> Result<Value, Error> {
    match yaml {
        Yaml::Null => Ok(Value::None),
        // Produced for `!!int abc` and for an alias inside its own anchor.
        Yaml::BadValue => Err(Error::Message(
            "invalid YAML value: it does not match its tag or refers to itself".to_string(),
        )),
        Yaml::Boolean(value) => Ok(Value::Bool(value)),
        Yaml::Integer(value) => {
            if value >= 0 {
                Ok(Value::U64(value as u64))
            } else {
                Ok(Value::I64(value))
            }
        }
        Yaml::Real(text) => yaml_real_to_value(text),
        Yaml::String(value) => Ok(Value::String(value)),
        Yaml::Array(values) => values
            .into_iter()
            .enumerate()
            .map(|(index, value)| yaml_to_value(value).map_err(|err| err.in_element(index)))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List),
        Yaml::Hash(map) => {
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
        Yaml::Alias(alias) => Err(Error::Message(format!(
            "YAML alias {alias} is not supported"
        ))),
    }
}

/// `yaml-rust2` also reports integers outside the `i64` range as `Real`.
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
    Yaml::Real(text)
        .as_f64()
        .map(Value::Float)
        .ok_or_else(|| Error::Message("invalid YAML float".to_string()))
}

fn yaml_key_to_string(key: Yaml) -> Result<String, Error> {
    match key {
        Yaml::String(value) => Ok(value),
        Yaml::Integer(value) => Ok(value.to_string()),
        Yaml::Real(value) => Ok(value),
        Yaml::Boolean(value) => Ok(value.to_string()),
        Yaml::Null => Ok("null".to_string()),
        Yaml::BadValue => Err(Error::Message("invalid YAML mapping key".to_string())),
        Yaml::Alias(alias) => Err(Error::Message(format!(
            "YAML alias {alias} is not supported as a mapping key"
        ))),
        Yaml::Array(_) | Yaml::Hash(_) => Err(Error::Message(
            "complex YAML mapping keys are not supported".to_string(),
        )),
    }
}
