//! Tool output compression pipeline. See spec § 4.4-4.10.

pub mod normalizer;

pub use normalizer::{NormalizationRule, NormalizedOutput, Normalizer};
