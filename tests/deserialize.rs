#![cfg(feature = "json")]

use std::{collections::HashMap, fmt::Debug, path::PathBuf};

use load_config::{Error, Loader};
use serde::{Deserialize, de::DeserializeOwned};

fn load<T: DeserializeOwned>(name: &str, content: &str) -> Result<T, Error> {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).unwrap();
    Loader::load_path(path)
}

#[derive(Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
enum Level {
    Info,
    Warn,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Fast,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Storage {
    Memory,
    File(String),
    Pair(u8, u8),
    S3 { bucket: String },
}

#[derive(Debug, Deserialize, PartialEq, Eq, Hash)]
struct Id(String);

#[test]
fn map_keys_can_be_any_scalar_type() {
    let ports: HashMap<u16, String> = load("key_u16.json", r#"{"8080": "web"}"#).unwrap();
    assert_eq!(ports[&8080], "web");

    let offsets: HashMap<i8, u8> = load("key_i8.json", r#"{"-1": 1}"#).unwrap();
    assert_eq!(offsets[&-1], 1);

    let flags: HashMap<bool, u8> = load("key_bool.json", r#"{"true": 1}"#).unwrap();
    assert_eq!(flags[&true], 1);

    let levels: HashMap<Level, u8> = load("key_enum.json", r#"{"info": 1, "warn": 2}"#).unwrap();
    assert_eq!(levels[&Level::Info], 1);
    assert_eq!(levels[&Level::Warn], 2);

    let ids: HashMap<Id, u8> = load("key_newtype.json", r#"{"a": 1}"#).unwrap();
    assert_eq!(ids[&Id("a".to_string())], 1);

    assert!(load::<HashMap<u16, u8>>("key_bad.json", r#"{"web": 1}"#).is_err());
}

#[test]
fn enum_variants_in_every_shape() {
    let storages: Vec<Storage> = load(
        "enum_shapes.json",
        r#"["memory", {"file": "/tmp"}, {"pair": [1, 2]}, {"s3": {"bucket": "b"}}]"#,
    )
    .unwrap();

    assert_eq!(
        storages,
        [
            Storage::Memory,
            Storage::File("/tmp".to_string()),
            Storage::Pair(1, 2),
            Storage::S3 {
                bucket: "b".to_string()
            },
        ]
    );
}

#[test]
fn unknown_enum_variant_uses_serde_other_or_lists_the_choices() {
    let modes: Vec<Mode> = load("enum_other.json", r#"["fast", "warp"]"#).unwrap();
    assert_eq!(modes, [Mode::Fast, Mode::Unknown]);

    let msg = load::<Level>("enum_unknown.json", r#""debug""#)
        .unwrap_err()
        .to_string();
    assert!(msg.contains("`info`") && msg.contains("`warn`"), "{msg}");
}

#[track_caller]
fn assert_hides_secret<T: Debug>(result: Result<T, Error>) {
    let err = result.unwrap_err();
    for msg in [err.to_string(), format!("{err:?}")] {
        assert!(!msg.contains("hunter2"), "secret leaked: {msg}");
    }
}

#[derive(Debug, Deserialize)]
struct Port {
    #[allow(dead_code)]
    port: u16,
}

#[derive(Debug, Deserialize)]
struct Flattened {
    #[serde(flatten)]
    #[allow(dead_code)]
    inner: Port,
}

#[test]
fn type_errors_do_not_reveal_values() {
    let text = r#""hunter2""#;
    assert_hides_secret(load::<bool>("secret_bool.json", text));
    assert_hides_secret(load::<i8>("secret_i8.json", text));
    assert_hides_secret(load::<i128>("secret_i128.json", text));
    assert_hides_secret(load::<u16>("secret_u16.json", text));
    assert_hides_secret(load::<u128>("secret_u128.json", text));
    assert_hides_secret(load::<f64>("secret_f64.json", text));
    assert_hides_secret(load::<char>("secret_char.json", text));
    assert_hides_secret(load::<()>("secret_unit.json", text));
    assert_hides_secret(load::<Vec<u8>>("secret_seq.json", text));
    assert_hides_secret(load::<Port>("secret_struct.json", text));

    let map = r#"{"user": "root", "password": "hunter2"}"#;
    assert_hides_secret(load::<Vec<String>>("secret_map.json", map));
    assert_hides_secret(load::<String>("secret_map_string.json", map));

    // Flattened fields go through serde's own error messages.
    let flattened = r#"{"port": "hunter2"}"#;
    assert_hides_secret(load::<Flattened>("secret_flatten.json", flattened));
}

#[cfg(feature = "toml")]
#[test]
fn toml_syntax_error_gives_the_position_without_the_line() {
    let result = load::<Port>("secret.toml", "user = \"root\"\npassword = hunter2\n");

    let msg = result.as_ref().unwrap_err().to_string();
    assert!(msg.contains("at line 2 column 12"), "{msg}");
    assert_hides_secret(result);
}

#[cfg(unix)]
#[test]
fn non_utf8_env_error_does_not_reveal_the_value() {
    use std::os::unix::ffi::OsStrExt;

    let value = std::ffi::OsStr::from_bytes(b"hunter2\xff");
    unsafe { std::env::set_var("LOAD_CONFIG_TEST_NON_UTF8", value) };

    assert_hides_secret(Loader::load_env::<String>("LOAD_CONFIG_TEST_NON_UTF8"));
}
