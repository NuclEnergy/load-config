# load-config

A flexible configuration loader for Rust that supports loading typed configs from files and environment variables, with support for special inline directives like `$path`, `$glob`, and `$env`.

`load-config` is designed for configuration composition. You can keep your main config small and reference external files or environment variables directly inside the config tree.

## Features

- Load strongly typed configs with `serde`
- Load config from:
  - files
  - environment variables
  - strings
- Resolve inline special directives:
  - `$path`
  - `$glob`
  - `$env`
  - `$text`
- Recursive config composition
- Relative `$path` resolution based on the current file location
- Supports multiple input formats through feature flags

## Installation

Add this to your `Cargo.toml`:

```toml
[dependencies]
load-config = "0.3"
serde = { version = "1", features = ["derive"] }
```

If you want to control enabled formats, you can disable default features and opt in explicitly:

```toml
[dependencies]
load-config = { version = "0.3", default-features = false, features = ["json", "toml", "yaml"] }
serde = { version = "1", features = ["derive"] }
```

## Quick Start

### Load from a file

```rust
use load_config::Loader;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Config {
    name: String,
}

fn main() -> Result<(), load_config::Error> {
    let config = Loader::load_path::<Config>("examples/config.json")?;
    println!("{config:?}");
    Ok(())
}
```

If `examples/config.json` contains:

```json
{
  "name": "John Doe"
}
```

then it will deserialize into:

```rust
Config {
    name: "John Doe".into(),
}
```

### Load from an environment variable

```rust
use load_config::Loader;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Config {
    name: String,
}

fn main() -> Result<(), load_config::Error> {
    unsafe {
        std::env::set_var("APP_CONFIG", "{\"name\": \"John Doe\"}");
    }

    let config = Loader::load_env::<Config>("APP_CONFIG")?;
    println!("{config:?}");
    Ok(())
}
```

## Special Directives

### `$path`

Use `$path` to replace the current node with the contents of another config file.

Input:

```json
{
  "config": {
    "$path": "config.toml"
  }
}
```

If `config.toml` contains:

```toml
name = "John Doe"
```

the final resolved structure becomes:

```json
{
  "config": {
    "name": "John Doe"
  }
}
```

### `$glob`

Use `$glob` to replace the current node with a list of config files. It is the same as writing one `$path` per file.

Input:

```json
{
  "services": { "$glob": "services/*.toml" }
}
```

If `services` contains `orders.toml` and `users.toml`, this is equivalent to:

```json
{
  "services": [
    { "$path": "services/orders.toml" },
    { "$path": "services/users.toml" }
  ]
}
```

- Files are sorted by name, so the order is the same on every machine. Names are compared as text: `10.toml` comes before `2.toml`, so use prefixes such as `01-` and `02-` when the order matters
- The files are never merged. At the top level of a file, `$glob` turns the whole file into a list, which loads into a `Vec<T>`
- `*` is the only wildcard, and only in the file name. `services/*/a.toml` and `**` are errors
- Matching nothing is an error, and so is matching a file with an unsupported extension. Prefer `*.toml` over `*`
- Directories and hidden files are skipped. Start the pattern with `.` to match hidden files
- A pattern that matches the file it is written in is a circular reference. Keep the matched files in their own directory
- In YAML, quote patterns that start with `*`: `$glob: "*.toml"`

### `$env`

Use `$env` to replace the current node with the contents of an environment variable.

Input:

```json
{
  "port": {
    "$env": "APP_PORT"
  }
}
```

If:

```text
APP_PORT=3306
```

then the resolved result can deserialize as:

```json
{
  "port": 3306
}
```

- Objects, arrays, and quoted strings are parsed as JSON when the `json` feature is enabled
- `String` fields receive the exact text, so a version `1.10` or a password `1e10` is not changed
- Numeric and boolean fields parse the text

When the variable is not set:

- An `Option` field is `None`
- Any other field is an error that names the variable
- `$default` provides a value instead. It can be any value, including another directive:

```json
{
  "port": { "$env": "APP_PORT", "$default": 3306 },
  "password": { "$env": "APP_PASSWORD", "$default": { "$text": "password.txt" } }
}
```

A variable that is set to an empty string counts as set.

### `$text`

Use `$text` to replace the current node with the contents of a UTF-8 text file as a string. The file extension does not matter, so it works for `.pem`, `.crt`, `.key`, or files with no extension.

Input:

```json
{
  "tls": {
    "cert": { "$text": "certs/server.pem" },
    "key": { "$text": "certs/server.key" }
  }
}
```

`cert` and `key` can then deserialize into `String` fields.

- Relative paths are resolved the same way as `$path`
- The content is kept exactly as it is, including trailing newlines and line endings
- The content is not parsed: a file containing `3306` stays the string `"3306"`, and directives inside it are not resolved
- Files that are not valid UTF-8 return an error

### Nested Composition

Special directives can be nested and are resolved recursively.

- A directive must be the only field in its object, except for `$default` next to `$env`. Any other field is an error
- A file or environment variable that ends up loading itself returns a `circular reference` error

For example:

```toml
[database]
"$path" = "database.json"
```

If `database.json` contains:

```json
{
  "host": "127.0.0.1",
  "port": 3306,
  "username": "mysql",
  "password": "mysql_password",
  "database": "mysql"
}
```

then the `database` field will be replaced by the contents of `database.json`.

The same also works in YAML:

```yaml
database:
  $path: "database.json"
```

Supported file extensions:

- `.yaml`
- `.yml`

Example:

```yaml
database:
  host: 127.0.0.1
  port: 3306
  enabled: true
```

Notes about YAML support:

- YAML mappings are converted into the crate's internal `Value::Dict`
- YAML sequences are converted into `Value::List`
- YAML integers, booleans, strings, and floats are supported
- Relative `$path` references inside YAML files are resolved relative to the YAML file location
- Complex YAML mapping keys are not supported
- Anchors and aliases are supported, but merge keys (`<<`) are an error
- Every alias copies its anchor. A file whose aliases copy more than about 1 MB in total is an error, so that a small file cannot use up the memory
- A file must contain a single YAML document
- A value that does not match its tag, such as `!!int abc`, is an error

Notes about TOML support:

- Dates and times load as text, such as `"1979-05-27T07:32:00Z"`, into a `String` or any type that deserializes from a string
- `toml::value::Datetime` fields work too

## Public API

The main entry point is `Loader`.

### Typed loading

```rust
let config = Loader::load_path::<MyConfig>("config.toml")?;
let config = Loader::load_env::<MyConfig>("APP_CONFIG")?;
```

### Load from a string

Useful for tests and for defaults that are embedded in the program:

```rust
use load_config::{Format, Loader};

let config = Loader::load_str::<MyConfig>(include_str!("default.toml"), Format::Toml)?;
```

### Load into an intermediate value tree

```rust
let value = Loader::load_value_from_path("config.toml")?;
let value = Loader::load_value_from_env("APP_CONFIG")?;
let value = Loader::load_value_from_str("port = 3306", Format::Toml)?;
```

All of them return a `load_config::Value`. A `$env` directive whose variable is not set appears in it as `Value::UnsetEnv`.

### Load a plain text file

```rust
let pem: String = Loader::load_text("certs/server.pem")?;
```

### Restrict file access to a directory

By default, `$path`, `$text`, and `$glob` can read any file the process can. Set a root directory to refuse everything outside of it:

```rust
let loader = Loader::new().root("/etc/my-app");

let config = loader.path("config.toml").load::<MyConfig>()?;
```

- Symlinks are followed before the check, so a link cannot lead outside
- Relative paths that are not written in a file, such as `config.toml` above, start at the root instead of the working directory
- A file outside the root and a missing file give the same error
- `$env` is not restricted: a configuration file can still read any environment variable
- Shortcuts such as `Loader::load_path` have no root

### Builder-style entry

```rust
let loader = Loader::new();

let config = loader.path("config.toml").load::<MyConfig>()?;
let config = loader.env("APP_CONFIG").load::<MyConfig>()?;
let config = loader.str("port = 3306", Format::Toml).load::<MyConfig>()?;
let pem = loader.text("certs/server.pem").load::<String>()?;
```

## Supported Formats

The crate currently exposes feature flags for:

- `json`
- `json5`
- `toml`
- `yaml`
- `preserve_order`

Default features enable all of the above format-related flags.

Format status:

- `json`: implemented
- `json5`: implemented
- `toml`: implemented
- `yaml`: implemented

## Error Handling

Most APIs return:

```rust
Result<T, load_config::Error>
```

Common errors include:

- file not found
- unsupported extension
- parse failures
- invalid special directive shape
- circular references
- `$glob` patterns that match no files
- missing environment variables without a `$default`, unless the field is an `Option`
- type conversion failures during deserialization
- unsupported YAML constructs such as complex mapping keys, merge keys, or multiple documents

Conversion errors start with the path of the field:

```text
web.ports[1].port: invalid type for u16: out of range
```

The path is also available in code as `Error::Field { path, .. }`, or `Error::NotFound(path)` for a missing field. Errors inside a `#[serde(flatten)]` or untagged field name the closest field outside of it.

A decimal number does not load into a `String` field, because its exact text is lost: `version: 1.10` would become `"1.1"`. Put it in quotes. Integers do load into strings, but YAML drops leading zeros, so quote values such as `"007"` as well.

Type and syntax errors name the kind of value that was found, not the value itself, so that secrets do not end up in logs. Two exceptions: an unknown enum variant is quoted, and custom `Deserialize` implementations write their own messages.

## Relative Path Resolution

When using `$path`, `$glob`, or `$text` inside a loaded file, relative paths are resolved relative to the file that contains the directive, not the process working directory.

For example:

- `tests/config.toml` contains `$path = "database.json"`
- it resolves to `tests/database.json`

The same rule applies to YAML files.

Directives in an environment variable or in a string passed to `load_str` have no containing file. Their relative paths are resolved from the root directory if there is one, and from the process working directory otherwise.

This makes configuration composition predictable and portable.

## Example

Given:

`config.toml`

```toml
[database]
"$path" = "database.json"
```

`database.json`

```json
{
  "host": "127.0.0.1",
  "port": 3306,
  "username": "mysql",
  "password": "mysql_password",
  "database": "mysql"
}
```

and:

```rust
use load_config::Loader;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Config {
    database: Database,
}

#[derive(Debug, Deserialize)]
struct Database {
    host: String,
    port: u16,
    username: String,
    password: String,
    database: String,
}

fn main() -> Result<(), load_config::Error> {
    let config = Loader::load_path::<Config>("config.toml")?;
    println!("{config:?}");
    Ok(())
}
```

the `database` field will be loaded from `database.json`.

A YAML version of the same config also works:

```yaml
database:
  $path: "database.json"
```

## Feature Notes

This crate is still evolving. Before publishing broadly, you should verify that the feature flags match the current implementation in your release:

- `json` is implemented
- `json5` is implemented
- `toml` is implemented
- `yaml` is implemented

If you are preparing a crates.io release, make sure the README and crate metadata stay in sync with actual functionality.

## License

[MIT](LICENSE)
