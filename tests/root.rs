#![cfg(feature = "json")]

use std::path::PathBuf;

use load_config::{Error, Format, Loader};

/// Creates `<name>/conf` as the root, with files inside, outside, and next to it.
fn create_tree(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);

    for (path, content) in [
        ("outside.json", r#""outside""#),
        ("conf-other/a.json", r#""outside""#),
        ("conf/a.json", r#""inside""#),
        ("conf/link_target.json", r#""inside""#),
        ("conf/sub/up.json", r#"{"$path": "../a.json"}"#),
        ("conf/sub/escape.json", r#"{"$path": "../../outside.json"}"#),
    ] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dir
}

fn load_directive(dir: &std::path::Path, key: &str, path: &str) -> Result<String, Error> {
    let content = format!(r#"[{{"{key}": {path:?}}}]"#);
    Loader::new()
        .root(dir.join("conf"))
        .str(&content, Format::Json)
        .load::<(String,)>()
        .map(|(text,)| text)
}

#[test]
fn relative_paths_start_at_the_root() {
    let dir = create_tree("root_relative");
    let loader = Loader::new().root(dir.join("conf"));

    assert_eq!(loader.path("a.json").load::<String>().unwrap(), "inside");
    assert_eq!(
        loader.text("a.json").load::<String>().unwrap(),
        r#""inside""#
    );
    assert_eq!(load_directive(&dir, "$path", "a.json").unwrap(), "inside");

    unsafe { std::env::set_var("LOAD_CONFIG_TEST_ROOT", r#"{"$path": "a.json"}"#) };
    let text: String = loader.env("LOAD_CONFIG_TEST_ROOT").load().unwrap();
    assert_eq!(text, "inside");

    let globbed: Vec<String> = loader
        .str(r#"{"$glob": "a*.json"}"#, Format::Json)
        .load()
        .unwrap();
    assert_eq!(globbed, ["inside"]);
}

#[test]
fn paths_that_stay_inside_the_root_are_allowed() {
    let dir = create_tree("root_inside");
    let absolute = dir.join("conf/a.json");

    for path in [
        "sub/up.json",
        "sub/../a.json",
        "../conf/a.json",
        absolute.to_str().unwrap(),
    ] {
        assert_eq!(
            load_directive(&dir, "$path", path).unwrap(),
            "inside",
            "{path}"
        );
    }
}

#[track_caller]
fn assert_refused(result: Result<String, Error>) {
    let msg = result.unwrap_err().to_string();
    assert!(msg.contains("not found inside the root directory"), "{msg}");
}

#[test]
fn files_outside_the_root_are_refused() {
    let dir = create_tree("root_outside");
    let absolute = dir.join("outside.json");

    for path in [
        "../outside.json",
        "../conf-other/a.json",
        "sub/escape.json",
        absolute.to_str().unwrap(),
        // A file that does not exist looks the same as one that does.
        "../missing.json",
    ] {
        assert_refused(load_directive(&dir, "$path", path));
    }
    assert_refused(load_directive(&dir, "$text", "../outside.json"));
    assert_refused(load_directive(&dir, "$glob", "../*.json"));
    assert_refused(load_directive(&dir, "$glob_text", "../*.json"));

    let loader = Loader::new().root(dir.join("conf"));
    assert_refused(loader.path(&absolute).load());
    assert_refused(loader.text(&absolute).load());
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_leave_the_root() {
    use std::os::unix::fs::symlink;

    let dir = create_tree("root_symlink");
    symlink("link_target.json", dir.join("conf/good.json")).unwrap();
    symlink("../outside.json", dir.join("conf/bad.json")).unwrap();
    symlink("../conf-other", dir.join("conf/bad_dir")).unwrap();

    assert_eq!(
        load_directive(&dir, "$path", "good.json").unwrap(),
        "inside"
    );
    assert_refused(load_directive(&dir, "$path", "bad.json"));
    assert_refused(load_directive(&dir, "$text", "bad.json"));
    assert_refused(load_directive(&dir, "$path", "bad_dir/a.json"));
    assert_refused(load_directive(&dir, "$glob", "bad*.json"));
    assert_refused(load_directive(&dir, "$glob_text", "bad*.json"));
    assert_refused(load_directive(&dir, "$glob", "bad_dir/*.json"));

    // The root itself may be a symlink.
    symlink("conf", dir.join("conf-link")).unwrap();
    let text: String = Loader::new()
        .root(dir.join("conf-link"))
        .path("a.json")
        .load()
        .unwrap();
    assert_eq!(text, "inside");
}

#[test]
fn missing_root_returns_error() {
    let msg = Loader::new()
        .root("tests/missing-root")
        .str("1", Format::Json)
        .load::<u8>()
        .unwrap_err()
        .to_string();

    assert!(
        msg.starts_with("failed to read root directory tests/missing-root"),
        "{msg}"
    );
}
