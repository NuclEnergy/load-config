#![cfg(feature = "json")]

use std::{collections::HashMap, fmt::Debug, path::PathBuf};

use load_config::{Error, Format, Loader};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct Service {
    port: u16,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct Flattened {
    #[serde(flatten)]
    service: Service,
    other: Option<Service>,
}

/// Loads `app.json` from a directory with the given files. Returns the error with
/// that directory removed.
#[track_caller]
fn error<T: DeserializeOwned + Debug>(dir: &str, files: &[(&str, &str)]) -> String {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    let _ = std::fs::remove_dir_all(&root);
    for (name, content) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    Loader::load_path::<T>(root.join("app.json"))
        .unwrap_err()
        .to_string()
        .replace(&format!("{}/", root.display()), "")
}

#[test]
fn conversion_errors_name_the_file_that_holds_the_value() {
    let files = [
        (
            "app.json",
            r#"{"a": {"port": 1}, "b": {"$path": "b.json"}}"#,
        ),
        ("b.json", r#"{"port": 70000}"#),
    ];
    assert_eq!(
        error::<HashMap<String, Service>>("origin_path", &files),
        "b.port: invalid type for u16: out of range (in b.json)"
    );

    let files = [
        (
            "app.json",
            r#"{"a": {"port": 70000}, "b": {"$path": "b.json"}}"#,
        ),
        ("b.json", r#"{"port": 1}"#),
    ];
    assert_eq!(
        error::<HashMap<String, Service>>("origin_outer", &files),
        "a.port: invalid type for u16: out of range (in app.json)"
    );

    assert_eq!(
        error::<u8>("origin_root", &[("app.json", "300")]),
        "invalid type for u8: out of range (in app.json)"
    );
}

#[test]
fn globbed_elements_name_their_own_file() {
    let files = [
        ("app.json", r#"{"services": {"$glob": "services/*.json"}}"#),
        ("services/a.json", r#"{"port": 1}"#),
        ("services/b.json", r#"{"port": "x"}"#),
        ("services/c.json", r#"{}"#),
    ];
    assert_eq!(
        error::<HashMap<String, Vec<Service>>>("origin_glob", &files),
        "services[1].port: invalid type for u16: string that is not a valid u16 \
         (in services/b.json)"
    );
}

#[test]
fn missing_fields_name_the_file_that_should_have_them() {
    let files = [
        ("app.json", r#"{"example.com": {"$path": "b.json"}}"#),
        ("b.json", "{}"),
    ];
    assert_eq!(
        error::<HashMap<String, Service>>("origin_missing", &files),
        r#"missing configuration field: "\"example.com\".port" (in b.json)"#
    );
}

#[test]
fn text_files_and_variables_are_origins_too() {
    let files = [
        ("app.json", r#"{"port": {"$text": "port.txt"}}"#),
        ("port.txt", "none"),
    ];
    assert_eq!(
        error::<Service>("origin_text", &files),
        "port: invalid type for u16: string that is not a valid u16 (in port.txt)"
    );

    unsafe { std::env::set_var("LOAD_CONFIG_TEST_ORIGIN", "none") };
    let files = [(
        "app.json",
        r#"{"port": {"$env": "LOAD_CONFIG_TEST_ORIGIN"}}"#,
    )];
    assert_eq!(
        error::<Service>("origin_env", &files),
        "port: invalid type for u16: string that is not a valid u16 \
         (in environment variable LOAD_CONFIG_TEST_ORIGIN)"
    );
}

#[test]
fn directive_errors_name_the_file_that_contains_the_directive() {
    let files = [
        ("app.json", r#"{"b": {"$path": "sub/b.json"}}"#),
        ("sub/b.json", r#"{"c": [{"$path": "missing.json"}]}"#),
    ];
    let msg = error::<HashMap<String, Service>>("origin_directive", &files);

    assert!(
        msg.starts_with("b.c[0]: failed to read sub/missing.json: "),
        "{msg}"
    );
    assert!(msg.ends_with(" (in sub/b.json)"), "{msg}");
}

#[test]
fn a_string_has_no_origin() {
    let msg = Loader::load_str::<Service>(r#"{"port": "x"}"#, Format::Json)
        .unwrap_err()
        .to_string();

    assert_eq!(
        msg,
        "port: invalid type for u16: string that is not a valid u16"
    );
}

/// serde reports a flattened field as an error of the whole struct.
#[test]
fn ambiguous_origins_are_left_out() {
    let files = [
        ("app.json", r#"{"port": "x", "other": {"$path": "b.json"}}"#),
        ("b.json", r#"{"port": 1}"#),
    ];
    assert_eq!(
        error::<Flattened>("origin_flatten", &files),
        "invalid type: string, expected u16"
    );
}

#[test]
fn path_and_origin_are_available_in_code() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("origin_fields.json");
    std::fs::write(&path, r#"{"port": "x"}"#).unwrap();

    match Loader::load_path::<Service>(&path).unwrap_err() {
        Error::Field {
            path: field,
            origin,
            ..
        } => {
            assert_eq!(field, "port");
            assert_eq!(origin, Some(path.display().to_string()));
        }
        err => panic!("unexpected error: {err:?}"),
    }
}
