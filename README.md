# load-config

[![CI](https://github.com/NuclEnergy/load-config/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/NuclEnergy/load-config/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/load-config)](https://crates.io/crates/load-config)
[![docs.rs](https://img.shields.io/docsrs/load-config)](https://docs.rs/load-config)
[![Rust version](https://img.shields.io/crates/msrv/load-config)](https://github.com/NuclEnergy/load-config/blob/main/Cargo.toml)
[![License](https://img.shields.io/crates/l/load-config)](https://github.com/NuclEnergy/load-config/blob/main/LICENSE)

Load typed configuration from JSON, JSON5, TOML, YAML, environment variables, or strings. A config file can pull in other files and variables. A value that does not fit its type, such as `3306.7` for a port, is an error instead of being rounded.

```toml
# config.toml
name = "my-app"
port = { "$env" = "APP_PORT", "$default" = 8080 }
database = { "$path" = "database.json" }
services = { "$glob" = "services/*.toml" }
certificate = { "$text" = "certs/server.pem" }
```

```rust
use load_config::Loader;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Config {
    name: String,
    port: u16,
    database: Database,
    services: Vec<Service>,
    certificate: String,
}

#[derive(Debug, Deserialize)]
struct Database {
    host: String,
}

#[derive(Debug, Deserialize)]
struct Service {
    name: String,
}

fn main() -> Result<(), load_config::Error> {
    let config: Config = Loader::load_path("config.toml")?;
    println!("{config:?}");
    Ok(())
}
```

## Install

```toml
[dependencies]
load-config = "0.4"
serde = { version = "1", features = ["derive"] }
```

All features are on by default: `json`, `json5`, `toml`, `yaml`, and `preserve_order`, which keeps keys in file order. To choose, set `default-features = false`.

## Directives

| Directive | Is replaced by |
|---|---|
| `{ "$path": "database.json" }` | The contents of another config file |
| `{ "$glob": "services/*.toml" }` | A list with every matching config file |
| `{ "$env": "APP_PORT" }` | The value of an environment variable |
| `{ "$text": "server.pem" }` | The exact contents of a UTF-8 file, as a string |
| `{ "$glob_text": "certs/*.pem" }` | A list with the exact contents of every matching UTF-8 file |

Directives work in every format and at any level, including the top level of a file. Loaded files can contain directives too.

- Relative paths start at the file that contains the directive.
- A directive must be the only field in its object, except for overrides next to `$path` and `$default` next to `$env`.
- Circular references are an error.

### `$path`

Fields next to `$path` override the loaded file:

```toml
# production.toml
"$path" = "base.toml"
port = { "$env" = "APP_PORT" }

[database]
host = "db.internal"
```

- Maps are merged, so the other `database` fields of `base.toml` stay. Lists and other values are replaced.
- If an `$env` variable is not set, the value from the loaded file stays.
- Overrides can be chained: `base.toml` can have a `$path` of its own.

### `$env`

- If the variable is not set, `$default` is used. It can be any value, even another directive. Without it, an `Option` field is `None` and any other field is an error. An empty variable counts as set.
- `String` fields get the exact text. Numeric and boolean fields parse it.
- Objects, arrays, and quoted strings are parsed as JSON, which needs the `json` feature.

### `$glob` and `$glob_text`

- `*` is the only wildcard, and only in the file name. Hidden files and directories are skipped.
- Files are sorted by name as text, so `10.toml` comes before `2.toml`. They are never merged.
- Matching no files is an error. So is matching a file that is not a supported format, or for `$glob_text`, not UTF-8.
- In YAML, quote a pattern that starts with `*`.

## Loading

```rust
let config: Config = Loader::load_path("config.toml")?;
let config: Config = Loader::load_env("APP_CONFIG")?;
let config: Config = Loader::load_str(r#"name = "my-app""#, Format::Toml)?;
let certificate: String = Loader::load_text("certs/server.pem")?;

// Without a type, as a tree of values
let value: Value = Loader::load_value_from_path("config.toml")?;

// Refuse to read files outside a directory
let config: Config = Loader::new().root("/etc/my-app").path("config.toml").load()?;
```

Relative paths in code, variables, and strings start at the working directory, or at the root if there is one. The root check follows symlinks. It does not restrict `$env`.

## Conversions

Values that would change silently are errors instead:

- `3306.7` does not load into an integer, but `3306.0` does.
- An unquoted `1.10` does not load into a `String`, because it would become `"1.1"`. Quote it. Also quote values such as `"007"` in YAML, which drops leading zeros.
- YAML merge keys (`<<`), multiple documents, complex keys, and aliases that copy more than about 1 MB are not supported.

TOML dates load into a `String` or `toml::value::Datetime`.

## Errors

Errors name the field, and the file or variable that its value came from:

```text
services[3].port: invalid type for u16: out of range (in services/orders.toml)
```

`Error::Field` and `Error::NotFound` hold both as `path` and `origin`. For a `#[serde(flatten)]` field, serde only reports the struct around it, so the origin may be missing. Messages leave out the value, which may be a secret, except for unknown enum variants and errors from custom `Deserialize` implementations.

## License

[MIT](LICENSE)
