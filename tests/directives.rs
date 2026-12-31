#![cfg(feature = "json")]

use std::{collections::HashMap, path::PathBuf};

use load_config::{Loader, Value};

/// Writes files into a directory of their own and returns the directory.
fn write_files(dir: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    let _ = std::fs::remove_dir_all(&dir);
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

    let (chain, origin) = msg.split_once(" (in ").unwrap();
    assert!(chain.starts_with("b.a[0]: circular reference: "), "{msg}");
    assert_eq!(chain.matches("a.json").count(), 2, "{msg}");
    assert_eq!(chain.matches("b.json").count(), 1, "{msg}");
    assert!(origin.ends_with("b.json)"), "{msg}");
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
        "[0]: circular reference: $env LOAD_CONFIG_TEST_CYCLE_A \
         -> $env LOAD_CONFIG_TEST_CYCLE_B -> $env LOAD_CONFIG_TEST_CYCLE_A \
         (in environment variable LOAD_CONFIG_TEST_CYCLE_B)"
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
    for directive in ["$env", "$text", "$glob", "$glob_text"] {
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

            let path = dir.join("a.json");
            let origin = path.display().to_string();
            assert_eq!(
                load_error(path),
                format!(
                    "db: special member {directive} cannot be combined with other members \
                     (in {origin})"
                )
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

#[test]
fn glob_loads_matching_files_sorted_by_name() {
    let dir = write_files(
        "glob_sorted",
        &[
            ("root.json", r#"{"services": {"$glob": "services/*.json"}}"#),
            ("services/b.json", r#""b""#),
            ("services/2.json", r#""2""#),
            ("services/a.json", r#""a""#),
            ("services/10.json", r#""10""#),
            ("services/.hidden.json", "not json"),
            ("services/a.json.bak", "not json"),
            ("services/directory.json/c.json", "not json"),
        ],
    );

    let config: HashMap<String, Vec<String>> = Loader::load_path(dir.join("root.json")).unwrap();

    assert_eq!(config["services"], ["10", "2", "a", "b"]);
}

#[test]
fn glob_at_the_top_level_makes_the_file_a_list() {
    let dir = write_files(
        "glob_root",
        &[
            ("root.json", r#"{"$glob": "items/*.json"}"#),
            ("items/a.json", "1"),
            ("items/b.json", "2"),
        ],
    );

    let items: Vec<u8> = Loader::load_path(dir.join("root.json")).unwrap();

    assert_eq!(items, [1, 2]);
}

#[test]
fn directives_in_globbed_files_are_relative_to_those_files() {
    let dir = write_files(
        "glob_nested",
        &[
            ("root.json", r#"{"$glob": "items/*.json"}"#),
            ("items/a.json", r#"{"$path": "shared/value.json"}"#),
            ("items/b.json", r#"{"$path": "shared/value.json"}"#),
            ("items/shared/value.json", "7"),
        ],
    );

    let items: Vec<u8> = Loader::load_path(dir.join("root.json")).unwrap();

    assert_eq!(items, [7, 7]);
}

#[test]
fn glob_without_matches_returns_error() {
    let dir = write_files(
        "glob_empty",
        &[
            ("no_match.json", r#"{"$glob": "items/*.toml"}"#),
            ("no_directory.json", r#"{"$glob": "missing/*.json"}"#),
            ("items/a.json", "1"),
        ],
    );

    let msg = load_error(dir.join("no_match.json"));
    assert!(msg.starts_with("no files match "), "{msg}");
    assert!(msg.contains("*.toml (in "), "{msg}");

    let msg = load_error(dir.join("no_directory.json"));
    assert!(msg.starts_with("failed to read directory "), "{msg}");
}

#[test]
fn glob_rejects_wildcards_outside_the_file_name() {
    for pattern in ["*/a.json", "**/*.json", "items/**", "items/**.json"] {
        let content = format!(r#"{{"$glob": "{pattern}"}}"#);
        let dir = write_files(
            "glob_pattern",
            &[("root.json", &content), ("items/a.json", "1")],
        );

        let msg = load_error(dir.join("root.json"));
        let expected =
            format!("invalid glob pattern {pattern}: only * in the file name is supported (in ");
        assert!(msg.starts_with(&expected), "{msg}");
    }
}

#[test]
fn glob_reports_files_it_cannot_load() {
    let dir = write_files(
        "glob_unsupported",
        &[
            ("root.json", r#"{"$glob": "items/*"}"#),
            ("items/a.json", "1"),
            ("items/notes.txt", "text"),
        ],
    );

    let msg = load_error(dir.join("root.json"));

    assert!(msg.contains("unsupported file extension .txt"), "{msg}");
}

#[test]
fn glob_text_loads_matching_files_verbatim() {
    let dir = write_files(
        "glob_text",
        &[
            ("root.json", r#"{"texts": {"$glob_text": "texts/*"}}"#),
            ("texts/b.pem", "first\r\nsecond\n"),
            ("texts/a.json", r#"{"$path": "missing.json"}"#),
            ("texts/no_extension", "3306"),
            ("texts/.hidden", "hidden"),
            ("texts/directory/c.pem", "nested"),
        ],
    );

    let config: HashMap<String, Vec<String>> = Loader::load_path(dir.join("root.json")).unwrap();

    assert_eq!(
        config["texts"],
        [r#"{"$path": "missing.json"}"#, "first\r\nsecond\n", "3306"]
    );
}

#[test]
fn glob_text_names_the_file_it_cannot_read() {
    let dir = write_files(
        "glob_text_binary",
        &[
            ("root.json", r#"{"certs": {"$glob_text": "certs/*"}}"#),
            ("certs/a.pem", "text"),
        ],
    );
    std::fs::write(dir.join("certs/b.der"), [0x30, 0x82, 0xff, 0xfe]).unwrap();

    let msg = load_error(dir.join("root.json"));

    assert!(msg.starts_with("certs[1]: failed to read "), "{msg}");
    assert!(msg.contains("b.der"), "{msg}");
}

#[cfg(unix)]
#[test]
fn glob_follows_symlinks_and_reports_broken_ones() {
    let dir = write_files(
        "glob_symlink",
        &[
            ("root.json", r#"{"$glob": "items/*.json"}"#),
            ("items/a.json", "1"),
            ("target.json", "2"),
        ],
    );

    std::os::unix::fs::symlink("../target.json", dir.join("items/b.json")).unwrap();
    let items: Vec<u8> = Loader::load_path(dir.join("root.json")).unwrap();
    assert_eq!(items, [1, 2]);

    std::os::unix::fs::symlink("../missing.json", dir.join("items/c.json")).unwrap();
    let msg = load_error(dir.join("root.json"));
    assert!(
        msg.contains("failed to read") && msg.contains("c.json"),
        "{msg}"
    );
}

#[test]
fn glob_that_matches_its_own_file_is_circular() {
    let dir = write_files("glob_self", &[("root.json", r#"{"$glob": "*.json"}"#)]);

    let msg = load_error(dir.join("root.json"));

    assert!(msg.starts_with("[0]: circular reference: "), "{msg}");
}

/// Tests run in the package root, where the pattern has no directory part.
#[cfg(feature = "toml")]
#[test]
fn glob_in_env_is_relative_to_the_working_directory() {
    unsafe { std::env::set_var("LOAD_CONFIG_TEST_GLOB", r#"{"$glob": "Cargo.t*"}"#) };

    let value = Loader::load_value_from_env("LOAD_CONFIG_TEST_GLOB").unwrap();

    let Value::List(files) = value else {
        panic!("expected a list");
    };
    assert_eq!(files.len(), 1);
}
