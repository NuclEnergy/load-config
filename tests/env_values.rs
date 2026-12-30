use load_config::Loader;
use serde::de::DeserializeOwned;

/// Each test uses its own variable, because tests run in parallel.
fn load_env<T: DeserializeOwned>(name: &str, value: &str) -> Result<T, load_config::Error> {
    unsafe { std::env::set_var(name, value) };
    Loader::load_env(name)
}

#[test]
fn string_field_keeps_the_exact_text() {
    for text in [
        "1.5",
        "1.10",
        "1e10",
        "12345678901234567890123",
        " 42 ",
        "007",
        "3306",
        "true",
        "plain",
        r#"back\slash "quoted""#,
        "line\nbreak\ttab",
        "全角\u{3000}空格",
        "e\u{301}",
        "👨\u{200d}👩\u{200d}👧",
        "\u{feff}bom",
        "\u{1b}[0m",
    ] {
        let loaded: String = load_env("LOAD_CONFIG_TEST_EXACT", text).unwrap();
        assert_eq!(loaded, text);
    }
}

#[test]
fn numeric_and_bool_fields_parse_the_text() {
    const NAME: &str = "LOAD_CONFIG_TEST_SCALAR";

    assert_eq!(load_env::<u16>(NAME, "3306").unwrap(), 3306);
    assert_eq!(load_env::<u16>(NAME, " 3306\n").unwrap(), 3306);
    assert_eq!(load_env::<i32>(NAME, "-5").unwrap(), -5);
    assert_eq!(load_env::<f64>(NAME, "1.10").unwrap(), 1.1);
    assert_eq!(load_env::<f64>(NAME, "1e10").unwrap(), 1e10);
    assert_eq!(
        load_env::<u128>(NAME, "12345678901234567890123").unwrap(),
        12345678901234567890123
    );
    assert!(load_env::<bool>(NAME, "true").unwrap());
    assert!(!load_env::<bool>(NAME, "false").unwrap());

    assert!(load_env::<u16>(NAME, "70000").is_err());
    assert!(load_env::<u16>(NAME, "-1").is_err());
    assert!(load_env::<u16>(NAME, "").is_err());
}

#[cfg(feature = "json")]
#[test]
fn json_values_are_still_parsed() {
    const NAME: &str = "LOAD_CONFIG_TEST_JSON";

    assert_eq!(load_env::<Vec<u16>>(NAME, "[1, 2]").unwrap(), [1, 2]);
    assert_eq!(load_env::<String>(NAME, r#""quoted""#).unwrap(), "quoted");
    assert_eq!(load_env::<Option<u16>>(NAME, "null").unwrap(), None);
}
