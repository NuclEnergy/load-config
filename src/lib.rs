// The example must stay at the top level of the code block: nested in another block,
// its `main` would compile but never run.
#![cfg_attr(
    feature = "json",
    doc = concat!("# Example\n\n```rust\n", include_str!("../examples/basic_usage.rs"), "```")
)]

mod de;
pub mod error;
mod format;
pub mod loader;
mod map;
mod origin;
mod special;
mod value;
#[cfg(feature = "yaml")]
mod yaml;

pub use error::Error;
pub use format::Format;
pub use loader::Loader;
pub use value::Value;
