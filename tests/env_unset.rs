#![cfg(feature = "json")]

use std::{collections::HashMap, fmt::Debug, path::PathBuf};

use load_config::{Error, Loader, Value};
use serde::{Deserialize, de::DeserializeOwned};

/// `LOAD_CONFIG_TEST_UNSET` is never set by any test.
fn load<T: DeserializeOwned>(name: &str, content: &str) -> Result<T, Error> {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).unwrap();
    Loader::load_path(path)
}

#[derive(Debug, Deserialize, PartialEq)]
struct Optional {
    port: Option<u16>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Flattened {
    #[serde(flatten)]
    inner: Optional,
}

#[derive(Debug, Deserialize)]
enum Mode {
    Fast,
}

#[test]
fn unset_variable_is_none_for_optional_fields() {
    let content = r#"{"port": {"$env": "LOAD_CONFIG_TEST_UNSET"}}"#;

    assert_eq!(
        load::<Optional>("unset_option.json", content).unwrap(),
        Optional { port: None }
    );
    assert_eq!(
        load::<Flattened>("unset_flatten.json", content).unwrap(),
        Flattened {
            inner: Optional { port: None }
        }
    );
    assert_eq!(
        Loader::load_env::<Option<u16>>("LOAD_CONFIG_TEST_UNSET").unwrap(),
        None
    );
}

#[track_caller]
fn assert_names_field_and_variable<T: DeserializeOwned + Debug>(file: &str) {
    let content = r#"{"field": {"$env": "LOAD_CONFIG_TEST_UNSET"}}"#;

    let msg = load::<HashMap<String, T>>(file, content)
        .unwrap_err()
        .to_string();
    assert!(
        msg.starts_with(
            "field: failed to read environment variable LOAD_CONFIG_TEST_UNSET: \
             environment variable not found (in "
        ),
        "{msg}"
    );
}

#[test]
fn unset_variable_is_an_error_for_required_fields() {
    assert_names_field_and_variable::<u16>("unset_u16.json");
    assert_names_field_and_variable::<bool>("unset_bool.json");
    assert_names_field_and_variable::<f64>("unset_f64.json");
    assert_names_field_and_variable::<String>("unset_string.json");
    assert_names_field_and_variable::<()>("unset_unit.json");
    assert_names_field_and_variable::<Vec<u8>>("unset_vec.json");
    assert_names_field_and_variable::<Optional>("unset_struct.json");
    assert_names_field_and_variable::<Mode>("unset_enum.json");
}

#[test]
fn load_value_keeps_the_name_of_the_unset_variable() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unset_value.json");
    std::fs::write(&path, r#"[{"$env": "LOAD_CONFIG_TEST_UNSET"}]"#).unwrap();

    let value = Loader::load_value_from_path(path).unwrap();
    let unset = Value::UnsetEnv("LOAD_CONFIG_TEST_UNSET".to_string());
    assert_eq!(value, Value::List(vec![unset]));
    assert_eq!(value.deserialize_into::<Vec<Option<u8>>>().unwrap(), [None]);

    // Asking for the variable itself leaves nothing to return.
    let msg = Loader::load_value_from_env("LOAD_CONFIG_TEST_UNSET")
        .unwrap_err()
        .to_string();
    assert!(msg.contains("environment variable not found"), "{msg}");
}

#[test]
fn default_replaces_an_unset_variable() {
    let port: u16 = load(
        "default_number.json",
        r#"{"$env": "LOAD_CONFIG_TEST_UNSET", "$default": 3306}"#,
    )
    .unwrap();
    assert_eq!(port, 3306);

    // The order of the members does not matter.
    let optional: Optional = load(
        "default_map.json",
        r#"{"$default": {"port": 1}, "$env": "LOAD_CONFIG_TEST_UNSET"}"#,
    )
    .unwrap();
    assert_eq!(optional, Optional { port: Some(1) });

    let none: Option<u16> = load(
        "default_null.json",
        r#"{"$env": "LOAD_CONFIG_TEST_UNSET", "$default": null}"#,
    )
    .unwrap();
    assert_eq!(none, None);
}

#[test]
fn default_can_be_another_directive() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("default_text.txt");
    std::fs::write(path, "from file").unwrap();

    let text: String = load(
        "default_directive.json",
        r#"{
            "$env": "LOAD_CONFIG_TEST_UNSET",
            "$default": {
                "$env": "LOAD_CONFIG_TEST_UNSET",
                "$default": {"$text": "default_text.txt"}
            }
        }"#,
    )
    .unwrap();

    assert_eq!(text, "from file");
}

#[test]
fn default_is_ignored_when_the_variable_is_set() {
    unsafe {
        std::env::set_var("LOAD_CONFIG_TEST_SET", "8080");
        std::env::set_var("LOAD_CONFIG_TEST_EMPTY", "");
    }

    // The unused default is not even resolved.
    let port: u16 = load(
        "default_unused.json",
        r#"{"$env": "LOAD_CONFIG_TEST_SET", "$default": {"$path": "missing.json"}}"#,
    )
    .unwrap();
    assert_eq!(port, 8080);

    // An empty variable is set.
    let text: String = load(
        "default_empty.json",
        r#"{"$env": "LOAD_CONFIG_TEST_EMPTY", "$default": "default"}"#,
    )
    .unwrap();
    assert_eq!(text, "");
}

#[test]
fn default_only_works_with_env() {
    for (name, content, expected) in [
        (
            "default_path.json",
            r#"{"$path": "a.json", "$default": 1}"#,
            "special member $path cannot be combined with other members",
        ),
        (
            "default_extra.json",
            r#"{"$env": "A", "$default": 1, "port": 2}"#,
            "special member $env cannot be combined with other members",
        ),
        (
            "default_alone.json",
            r#"{"$default": 1}"#,
            "special member $default can only be used with $env",
        ),
    ] {
        let msg = load::<u16>(name, content).unwrap_err().to_string();
        assert!(msg.starts_with(expected), "{msg}");
    }
}
