#![cfg(feature = "yaml")]

use std::path::PathBuf;

use load_config::{Error, Loader, Value};
use serde::de::DeserializeOwned;

fn write_file(name: &str, content: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn load<T: DeserializeOwned>(name: &str, content: &str) -> Result<T, Error> {
    Loader::load_path(write_file(name, content))
}

#[track_caller]
fn assert_error(name: &str, content: &str, expected: &str) {
    let msg = Loader::load_value_from_path(write_file(name, content))
        .unwrap_err()
        .to_string();
    assert!(
        msg.ends_with(expected),
        "expected {expected:?}, got {msg:?}"
    );
}

#[test]
fn special_floats() {
    let floats: Vec<f64> = load("floats.yaml", "[.inf, -.inf, .nan, 1.5, 1e3]").unwrap();

    assert_eq!(floats[..2], [f64::INFINITY, f64::NEG_INFINITY]);
    assert!(floats[2].is_nan());
    assert_eq!(floats[3..], [1.5, 1000.0]);
}

#[test]
fn large_integers_are_exact() {
    let content = "[9223372036854775809, 18446744073709551615]";
    let ints: Vec<u64> = load("large_u64.yaml", content).unwrap();
    assert_eq!(ints, [9223372036854775809, u64::MAX]);

    let int: u128 = load("large_u128.yaml", "18446744073709551617").unwrap();
    assert_eq!(int, 18446744073709551617);

    let int: i128 = load("large_i128.yaml", "-9223372036854775809").unwrap();
    assert_eq!(int, -9223372036854775809);
}

#[test]
fn tag_mismatch_returns_error() {
    let expected = "db.ports[1]: invalid YAML value: it does not match its tag or refers to itself";
    assert_error("tag_int.yaml", "db:\n  ports: [1, !!int abc]\n", expected);
    assert_error("tag_float.yaml", "db:\n  ports: [1, !!float x]\n", expected);

    assert_eq!(load::<u8>("tag_valid.yaml", "!!int 7").unwrap(), 7);
    assert_eq!(load::<String>("tag_str.yaml", "!!str 7").unwrap(), "7");
}

#[test]
fn multiple_documents_return_error() {
    assert_error(
        "documents.yaml",
        "a: 1\n---\nb: 2\n",
        "multiple YAML documents in one file are not supported",
    );

    // Document markers around a single document are fine.
    assert_eq!(load::<u8>("one_document.yaml", "---\n7\n...\n").unwrap(), 7);
}

#[test]
fn merge_keys_return_error() {
    assert_error(
        "merge.yaml",
        "base: &base {host: h}\ndb:\n  <<: *base\n  port: 1\n",
        "db: YAML merge keys (<<) are not supported",
    );
}

#[test]
fn aliases_repeat_the_anchored_value() {
    let content = "base: &base {port: 1}\ncopies: [*base, *base]\n";
    let path = write_file("alias.yaml", content);
    let Value::Dict(root) = Loader::load_value_from_path(path).unwrap() else {
        panic!("expected a map");
    };

    let base = &root["base"];
    assert_eq!(
        root["copies"],
        Value::List(vec![base.clone(), base.clone()])
    );
}

#[test]
fn aliases_that_expand_too_much_return_error() {
    let expected = "its aliases expand to too much data";

    // Each level repeats the previous one ten times: 10^50 nodes from 2 KB.
    let mut nested = "a0: &a0 [x]\n".to_string();
    for level in 1..50 {
        let previous = vec![format!("*a{}", level - 1); 10].join(", ");
        nested += &format!("a{level}: &a{level} [{previous}]\n");
    }
    assert_error("bomb_nested.yaml", &nested, expected);

    // A single long text repeated many times.
    let long = format!(
        "text: &t {}\nlist: [{}]\n",
        "x".repeat(10_000),
        "*t, ".repeat(200)
    );
    assert_error("bomb_text.yaml", &long, expected);

    // A shared block used by a thousand entries is ordinary.
    let shared = format!(
        "base: &b {{host: localhost, port: 5432, tags: [a, b, c]}}\nlist: [{}]\n",
        "*b, ".repeat(1000)
    );
    assert!(Loader::load_value_from_path(write_file("shared.yaml", &shared)).is_ok());
}

#[test]
fn empty_file_and_yml_extension() {
    assert_eq!(load::<Option<u8>>("empty.yaml", "").unwrap(), None);
    assert_eq!(load::<u8>("short.yml", "7").unwrap(), 7);
}
