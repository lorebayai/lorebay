//! Logging and OpenTelemetry export.

pub use config::*;
pub use otlp::*;

mod config;
mod otlp;
mod trace_ids;
