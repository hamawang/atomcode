//! AtomCode anonymous telemetry (v2: 6-event set).

#![forbid(unsafe_code)]

// Like Java: package declarations for each module
pub mod config;
pub mod event;
pub mod identity;
pub mod notice;
pub mod queue;
pub mod runtime;
pub mod scrub;
pub mod sender;

// Like Java public: re-export commonly used types from submodules
pub use config::{CliOverride, ResolvedConfig, TelemetryConfig, TelemetryState};
pub use event::{CodingplanResult, Envelope, Event, Record, RepoHost, RepoOrigin, SessionMode};
pub use runtime::{resolve_provider_host, Counters, CountersSnapshot, CurrentContext, Telemetry};

// Like Java public static final int
pub const SCHEMA_VERSION: u32 = 1;
