use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::Caller;
use lorebay_types::Surface;
use serde_json::Value;
use typed_builder::TypedBuilder;

/// Runs one call of a tool with the caller and the call's arguments, and returns its result.
pub type McpToolHandler =
    Arc<dyn Fn(Caller, Value) -> BoxFuture<'static, Result<Value>> + Send + Sync>;

/// A host's own MCP tool, listed and called beside Core's.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct McpTool {
    /// Unique among the server's tools; carries the host's prefix.
    pub name: String,
    pub description: String,
    /// The JSON Schema of the tool's arguments.
    pub input_schema: Value,
    /// The surface whose release lists the tool; `None` for a tool no surface gates.
    #[builder(default = None)]
    pub surface: Option<Surface>,
    #[builder(setter(!into))]
    pub handler: McpToolHandler,
}

impl Debug for McpTool {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("McpTool")
            .field("name", &self.name)
            .field("description", &self.description)
            .field("input_schema", &self.input_schema)
            .field("surface", &self.surface)
            .finish_non_exhaustive()
    }
}
