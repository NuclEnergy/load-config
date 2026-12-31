#![cfg(feature = "json")]

use std::path::PathBuf;

use load_config::{Error, Loader, Value};
use serde::de::DeserializeOwned;

const BASE: &str = r#"{
    "name": "base",
    "ports": [1, 2],
    "db": {"host": "localhost", "port": 5432, "tls": {"cert": "base", "verify": true}}
}"#;

/// Loads `app.json` from a directory with the given files.
fn load<T: DeserializeOwned>(dir: &str, files: &[(&str, &str)]) -> Result<T, Error> {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    let _ = std::fs::remove_dir_all(&root);
    for (name, content) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    Loader::load_path(root.join("app.json"))
}

#[track_caller]
fn assert_loads(dir: &str, files: &[(&str, &str)], expected: &str) {
    let value: Value = load(dir, files).unwrap();
    let expected: Value = serde_json::from_str(expected).unwrap();
    assert_eq!(value, expected);
}

#[test]
fn maps_are_merged_and_other_values_replaced() {
    let app = r#"{
        "$path": "base.json",
        "name": "app",
        "ports": [3],
        "db": {"host": "db.internal", "tls": {"cert": "app"}},
        "extra": {"new": true}
    }"#;

    assert_loads(
        "override_merge",
        &[("app.json", app), ("base.json", BASE)],
        r#"{
            "name": "app",
            "ports": [3],
            "db": {"host": "db.internal", "port": 5432, "tls": {"cert": "app", "verify": true}},
            "extra": {"new": true}
        }"#,
    );
}

#[test]
fn a_map_replaces_other_values_and_is_replaced_by_them() {
    assert_loads(
        "override_types",
        &[
            (
                "app.json",
                r#"{"a": null, "b": {"x": 1}, "$path": "base.json"}"#,
            ),
            ("base.json", r#"{"a": {"x": 1}, "b": 2, "c": 3}"#),
        ],
        r#"{"a": null, "b": {"x": 1}, "c": 3}"#,
    );
}

#[test]
fn overrides_can_be_chained_and_nested() {
    assert_loads(
        "override_chain",
        &[
            ("app.json", r#"{"svc": {"$path": "env/prod.json", "c": 3}}"#),
            ("env/prod.json", r#"{"$path": "../base.json", "b": 2}"#),
            ("base.json", r#"{"a": 1, "b": 1, "c": 1}"#),
        ],
        r#"{"svc": {"a": 1, "b": 2, "c": 3}}"#,
    );
}

#[test]
fn directives_in_overrides_are_resolved_before_merging() {
    assert_loads(
        "override_directive",
        &[
            (
                "app.json",
                r#"{"$path": "conf/base.json", "db": {"$path": "db.json"}}"#,
            ),
            ("conf/base.json", r#"{"db": {"host": "base", "port": 1}}"#),
            ("db.json", r#"{"host": "app"}"#),
        ],
        r#"{"db": {"host": "app", "port": 1}}"#,
    );
}

#[test]
fn unset_variable_keeps_the_loaded_value() {
    unsafe { std::env::set_var("LOAD_CONFIG_TEST_OVERRIDE", "2") };

    assert_loads(
        "override_env",
        &[
            (
                "app.json",
                r#"{
                    "$path": "base.json",
                    "unset": {"$env": "LOAD_CONFIG_TEST_UNSET"},
                    "set": {"$env": "LOAD_CONFIG_TEST_OVERRIDE"},
                    "default": {"$env": "LOAD_CONFIG_TEST_UNSET", "$default": 3},
                    "new": {"$env": "LOAD_CONFIG_TEST_UNSET"}
                }"#,
            ),
            ("base.json", r#"{"unset": 1, "set": 1, "default": 1}"#),
        ],
        r#"{"unset": 1, "set": 2, "default": 3, "new": null}"#,
    );
}

#[cfg(feature = "toml")]
#[test]
fn toml_tables_override_a_file_at_the_top_level() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(root.join("override_base.json"), BASE).unwrap();
    let path = root.join("override_app.toml");
    std::fs::write(
        &path,
        "\"$path\" = \"override_base.json\"\nname = \"app\"\n[db]\nport = 1\n",
    )
    .unwrap();

    let Value::Dict(app) = Loader::load_value_from_path(path).unwrap() else {
        panic!("expected a map");
    };
    let Value::Dict(db) = &app["db"] else {
        panic!("expected a map");
    };
    assert_eq!(app["name"], Value::from("app"));
    assert_eq!(db["port"], Value::I64(1));
    assert_eq!(db["host"], Value::from("localhost"));
}

#[track_caller]
fn assert_error<T: DeserializeOwned>(dir: &str, app: &str, base: &str, expected: &str) {
    let msg = match load::<T>(dir, &[("app.json", app), ("base.json", base)]) {
        Ok(_) => panic!("expected an error"),
        Err(err) => err.to_string(),
    };
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    assert_eq!(msg.replace(&format!("{}/", root.display()), ""), expected);
}

#[test]
fn invalid_combinations_return_errors() {
    assert_error::<Value>(
        "override_list",
        r#"{"$path": "base.json", "a": 1}"#,
        "[1]",
        "special member $path must load a map to combine it with other members, got sequence \
         (in app.json)",
    );
    assert_error::<Value>(
        "override_two_directives",
        r#"{"$path": "base.json", "$env": "A"}"#,
        "{}",
        "special members $env and $path cannot be combined (in app.json)",
    );
}

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
struct Config {
    db: Db,
}

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
struct Db {
    host: String,
    port: u16,
}

#[test]
fn errors_name_the_file_that_set_each_field() {
    // Kept from the base file.
    assert_error::<Config>(
        "override_origin_base",
        r#"{"$path": "base.json", "db": {"host": "h"}}"#,
        r#"{"db": {"host": "b", "port": 70000}}"#,
        "db.port: invalid type for u16: out of range (in base.json)",
    );
    // Overridden, although the base file has a valid value.
    assert_error::<Config>(
        "override_origin_app",
        r#"{"$path": "base.json", "db": {"port": 70000}}"#,
        r#"{"db": {"host": "b", "port": 1}}"#,
        "db.port: invalid type for u16: out of range (in app.json)",
    );
    // In neither file: the one that combines them is the place to add it.
    assert_error::<Config>(
        "override_origin_missing",
        r#"{"$path": "base.json", "db": {"port": 1}}"#,
        r#"{"db": {}}"#,
        r#"missing configuration field: "db.host" (in app.json)"#,
    );
}
