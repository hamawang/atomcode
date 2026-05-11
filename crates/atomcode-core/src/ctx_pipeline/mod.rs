//! Tool output compression pipeline. See spec § 4.4-4.10.

pub mod normalizer;
pub mod dangerous;
pub mod dangerous_rules;
pub mod preserve;
pub mod policy;
pub mod pipeline;
pub mod metrics;
pub mod policies;

pub use normalizer::{NormalizationRule, NormalizedOutput, Normalizer};
pub use dangerous::{DangerousMatcher, DangerousMatch, DangerousRegistry, PreserveSpec};
pub use policy::{CompressionPolicy, CompressionMeta, CompressOutcome, ContentKind};
pub use pipeline::{ToolOutputPipeline, ProcessedOutput, PipelineInitError};
pub use metrics::PipelineMetrics;
pub use preserve::PreserveExecutor;
pub use policies::{BashPolicy, ReadPolicy, GrepPolicy, FindPolicy, DefaultPolicy};
