use std::collections::HashMap;

use load_config::{Format, Loader};

type Ports = HashMap<String, u16>;

#[test]
fn every_format_loads_from_a_string() {
    for (enabled, format, content) in [
        (cfg!(feature = "json"), Format::Json, r#"{"port": 1}"#),
        (cfg!(feature = "json5"), Format::Json5, "{port: 1}"),
        (cfg!(feature = "toml"), Format::Toml, "port = 1"),
        (cfg!(feature = "yaml"), Format::Yaml, "port: 1"),
    ] {
        let loaded = Loader::load_str::<Ports>(content, format);

        if enabled {
            assert_eq!(loaded.unwrap()["port"], 1);
        } else {
            let msg = loaded.unwrap_err().to_string();
            assert!(msg.contains("support is not enabled"), "{msg}");
        }
    }
}

#[cfg(feature = "json")]
#[test]
fn entry_points_accept_owned_and_borrowed_strings() {
    let owned = r#"{"port": 1}"#.to_string();

    assert!(Loader::load_str::<Ports>(&owned, Format::Json).is_ok());
    assert!(
        Loader::new()
            .str(&owned, Format::Json)
            .load::<Ports>()
            .is_ok()
    );
    assert!(Loader::new().str("1", Format::Json).load::<u8>().is_ok());
    assert_eq!(
        Loader::load_value_from_str("1", Format::Json).unwrap(),
        load_config::Value::U64(1)
    );
}

/// Tests run in the package root.
#[cfg(feature = "json")]
#[test]
fn directives_in_a_string_are_relative_to_the_working_directory() {
    let content = r#"{"$path": "tests/database.json"}"#;

    let database: HashMap<String, load_config::Value> =
        Loader::load_str(content, Format::Json).unwrap();

    assert_eq!(database["port"], load_config::Value::U64(3306));
}

#[cfg(feature = "json")]
#[test]
fn syntax_error_names_the_format() {
    let msg = Loader::load_str::<Ports>("{", Format::Json)
        .unwrap_err()
        .to_string();

    assert!(
        msg.starts_with("failed to parse JSON from string: "),
        "{msg}"
    );
}
