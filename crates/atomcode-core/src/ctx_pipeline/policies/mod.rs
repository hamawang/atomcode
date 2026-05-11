//! CompressionPolicy implementations.

pub mod bash;
pub mod read;
pub mod grep;
pub mod find;
pub mod default;

pub use bash::BashPolicy;
pub use read::ReadPolicy;
pub use grep::GrepPolicy;
pub use find::FindPolicy;
pub use default::DefaultPolicy;
