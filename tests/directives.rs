#![cfg(feature = "json")]

use std::path::PathBuf;

use load_config::{Loader, Value};

/// Writes files into a directory of their own and returns the directory.
fn write_files(dir: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    for (name, content) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dir
}

fn load_error(path: PathBuf) -> String {
    Loader::load_value_from_path(path).unwrap_err().to_string()
}

#[test]
fn circular_path_reports_the_whole_chain() {
    let dir = write_files(
        "circular_path",
        &[
            ("a.json", r#"{"b": {"$path": "sub/b.json"}}"#),
            ("sub/b.json", r#"{"a": [{"$path": "../a.json"}]}"#),
        ],
    );

    let msg = load_error(dir.join("a.json"));

    assert!(msg.starts_with("circular reference: "), "{msg}");
    assert_eq!(msg.matches("a.json").count(), 2, "{msg}");
    assert_eq!(msg.matches("b.json").count(), 1, "{msg}");
}

#[test]
fn file_that_loads_itself_is_circular() {
    let dir = write_files("circular_self", &[("a.json", r#"{"$path": "a.json"}"#)]);

    let msg = load_error(dir.join("a.json"));

    assert!(msg.starts_with("circular reference: "), "{msg}");
}

#[test]
fn circular_env_returns_error() {
    unsafe {
        std::env::set_var(
            "LOAD_CONFIG_TEST_CYCLE_A",
            r#"{"$env": "LOAD_CONFIG_TEST_CYCLE_B"}"#,
        );
        std::env::set_var(
            "LOAD_CONFIG_TEST_CYCLE_B",
            r#"[{"$env": "LOAD_CONFIG_TEST_CYCLE_A"}]"#,
        );
    }

    let msg = Loader::load_value_from_env("LOAD_CONFIG_TEST_CYCLE_A")
        .unwrap_err()
        .to_string();

    assert_eq!(
        msg,
        "circular reference: $env LOAD_CONFIG_TEST_CYCLE_A \
         -> $env LOAD_CONFIG_TEST_CYCLE_B -> $env LOAD_CONFIG_TEST_CYCLE_A"
    );
}

#[test]
fn same_file_can_be_used_twice_without_being_circular() {
    let dir = write_files(
        "shared_file",
        &[
            (
                "a.json",
                r#"{"x": {"$path": "shared.json"}, "y": {"$path": "shared.json"}}"#,
            ),
            ("shared.json", r#""shared""#),
        ],
    );

    let Value::Dict(root) = Loader::load_value_from_path(dir.join("a.json")).unwrap() else {
        panic!("expected a map");
    };

    assert_eq!(root["x"], Value::String("shared".to_string()));
    assert_eq!(root["y"], Value::String("shared".to_string()));
}

#[test]
fn directive_with_siblings_is_rejected() {
    for directive in ["$path", "$env", "$text"] {
        for (name, content) in [
            (
                "first",
                format!(r#"{{"db": {{"{directive}": "x", "port": 1}}}}"#),
            ),
            (
                "last",
                format!(r#"{{"db": {{"port": 1, "{directive}": "x"}}}}"#),
            ),
        ] {
            let dir = write_files(&format!("siblings_{name}"), &[("a.json", &content)]);

            assert_eq!(
                load_error(dir.join("a.json")),
                format!("special member {directive} cannot be combined with other members")
            );
        }
    }
}

#[test]
fn builder_accepts_string_literals() {
    let loader = Loader::new();

    assert!(loader.path("tests/database.json").load_value().is_ok());
    assert!(loader.text("tests/database.json").load::<String>().is_ok());
    assert!(loader.env("LOAD_CONFIG_TEST_UNSET").load_value().is_err());
}
