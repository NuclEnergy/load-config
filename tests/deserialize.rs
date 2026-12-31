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

#[derive(Debug, Deserialize)]
struct Service {
    #[allow(dead_code)]
    ports: Vec<Port>,
}

#[track_caller]
fn assert_error<T: DeserializeOwned + Debug>(name: &str, content: &str, expected: &str) {
    let msg = load::<T>(name, content).unwrap_err().to_string();
    assert!(
        msg.starts_with(expected),
        "expected {expected:?}, got {msg:?}"
    );
}

#[test]
fn errors_name_the_field() {
    assert_error::<HashMap<String, Service>>(
        "path_nested.json",
        r#"{"web": {"ports": [{"port": 1}, {"port": 70000}]}}"#,
        "web.ports[1].port: invalid type for u16: out of range",
    );
    assert_error::<Vec<Vec<u8>>>(
        "path_list.json",
        "[[1], [2, 300]]",
        "[1][1]: invalid type for u8",
    );
    assert_error::<Port>(
        "path_null.json",
        r#"{"port": null}"#,
        "port: invalid type for u16: null",
    );
    assert_error::<HashMap<u16, u8>>(
        "path_key.json",
        r#"{"web": 1}"#,
        "web: invalid type for u16",
    );
    assert_error::<HashMap<String, Port>>(
        "path_quoted.json",
        r#"{"example.com": {"port": "x"}}"#,
        r#""example.com".port: invalid type for u16"#,
    );

    // There is no field to name at the top level.
    assert_error::<u8>("path_root.json", "300", "invalid type for u8: out of range");
}

#[test]
fn errors_name_fields_inside_enum_variants() {
    assert_error::<Vec<Storage>>(
        "path_newtype.json",
        r#"[{"file": []}]"#,
        "[0].file: invalid type for string: sequence",
    );
    assert_error::<Vec<Storage>>(
        "path_tuple.json",
        r#"[{"pair": [1, 300]}]"#,
        "[0].pair[1]: invalid type for u8",
    );
    assert_error::<Vec<Storage>>(
        "path_struct.json",
        r#"[{"s3": {"bucket": {}}}]"#,
        "[0].s3.bucket: invalid type for string: map",
    );
}

#[test]
fn missing_field_error_carries_the_full_path() {
    let err = load::<HashMap<String, Service>>("path_missing.json", r#"{"web": {"ports": [{}]}}"#)
        .unwrap_err();

    assert!(
        matches!(&err, Error::NotFound { path, .. } if path == "web.ports[0].port"),
        "{err:?}"
    );
}

#[test]
fn numbers_are_never_rounded_or_clamped() {
    assert_eq!(load::<u16>("whole.json", "3306.0").unwrap(), 3306);
    assert_eq!(load::<i8>("whole_negative.json", "-128.0").unwrap(), -128);
    assert_eq!(
        load::<u64>("max_u64.json", "18446744073709551615").unwrap(),
        u64::MAX
    );
    assert_eq!(
        load::<i64>("min_i64.json", "-9223372036854775808").unwrap(),
        i64::MIN
    );

    let fraction = "number with a fractional part";
    let range = "out of range";
    assert_error::<u16>(
        "round_up.json",
        "3306.7",
        &format!("invalid type for u16: {fraction}"),
    );
    assert_error::<u64>(
        "round_zero.json",
        "-0.4",
        &format!("invalid type for u64: {fraction}"),
    );
    assert_error::<u16>(
        "negative.json",
        "-1",
        &format!("invalid type for u16: {range}"),
    );
    // One past i64::MAX, u64::MAX, and u128::MAX, which floats represent exactly.
    assert_error::<i64>(
        "over_i64.json",
        "9223372036854775808.0",
        &format!("invalid type for i64: {range}"),
    );
    assert_error::<u64>(
        "over_u64.json",
        "18446744073709551616.0",
        &format!("invalid type for u64: {range}"),
    );
    assert_error::<u128>(
        "over_u128.json",
        "340282366920938463463374607431768211456.0",
        &format!("invalid type for u128: {range}"),
    );
    assert_error::<i128>(
        "over_i128.json",
        "1e300",
        &format!("invalid type for i128: {range}"),
    );
}

#[test]
fn decimals_do_not_load_into_strings() {
    let expected = "version: invalid type for string: decimal number, put it in quotes";

    assert_error::<HashMap<String, String>>("version.json", r#"{"version": 1.10}"#, expected);
    #[cfg(feature = "toml")]
    assert_error::<HashMap<String, String>>("version.toml", "version = 1.10", expected);
    #[cfg(feature = "yaml")]
    assert_error::<HashMap<String, String>>("version.yaml", "version: 1.10", expected);

    let quoted: String = load("version_quoted.json", r#""1.10""#).unwrap();
    assert_eq!(quoted, "1.10");
    // Integers have only one spelling in JSON, so nothing is lost.
    assert_eq!(load::<String>("integer.json", "3306").unwrap(), "3306");
}

#[test]
fn booleans_are_not_numbers() {
    assert_error::<u16>("bool_u16.json", "true", "invalid type for u16: boolean");
    assert_error::<f64>("bool_f64.json", "true", "invalid type for f64: boolean");

    // `DEBUG=1` is a common way to write a flag.
    assert!(load::<bool>("one.json", "1").unwrap());
    assert!(!load::<bool>("zero.json", "0").unwrap());
}

#[test]
fn lists_must_have_the_length_of_the_tuple() {
    assert_eq!(load::<(u8, u8)>("tuple.json", "[1, 2]").unwrap(), (1, 2));

    assert_error::<(u8, u8)>("tuple_long.json", "[1, 2, 3]", "invalid length 3");
    assert_error::<(u8, u8)>("tuple_short.json", "[1]", "invalid length 1");
    assert_error::<[u8; 2]>("array_long.json", "[1, 2, 3]", "invalid length 3");
    assert_error::<Vec<Storage>>(
        "variant_long.json",
        r#"[{"pair": [1, 2, 3]}]"#,
        "[0].pair: invalid length 3",
    );
}

#[cfg(feature = "toml")]
#[test]
fn toml_datetimes_load_as_text_or_as_datetime() {
    #[derive(Debug, Deserialize)]
    struct Config<T> {
        dates: Vec<T>,
    }

    let texts = [
        "1979-05-27T07:32:00Z",
        "1979-05-27T07:32:00.5+08:00",
        "1979-05-27T07:32:00",
        "1979-05-27",
        "07:32:00",
    ];
    let content = format!("dates = [{}]\n", texts.join(", "));

    let config: Config<String> = load("datetime_text.toml", &content).unwrap();
    assert_eq!(config.dates, texts);

    let config: Config<toml::value::Datetime> = load("datetime_typed.toml", &content).unwrap();
    let typed: Vec<String> = config.dates.iter().map(ToString::to_string).collect();
    assert_eq!(typed, texts);
}
