use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::Caller;
use lorebay_types::Surface;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

/// Runs one call of a tool with the caller and the call's arguments, and returns its result.
pub type McpToolHandler =
    Arc<dyn Fn(Caller, Value) -> BoxFuture<'static, Result<Value>> + Send + Sync>;

/// Optional formatter splitting a handler result into `structuredContent` and a text block.
pub type McpResultFormatter = Arc<dyn Fn(Value) -> (Value, Option<String>) + Send + Sync>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ToolOrigin {
    Core,
    #[default]
    HostExtension,
    ServerBuiltIn,
}

/// A host's own MCP tool, listed and called beside Core's.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct McpTool {
    /// Unique among the server's tools, with the host's prefix in front, such as `ref_list_reviews`.
    pub name: String,
    #[builder(default = ToolOrigin::HostExtension)]
    pub origin: ToolOrigin,
    pub description: String,
    /// The JSON Schema object of the tool's arguments.
    pub input_schema: Map<String, Value>,
    /// The surface whose release lists the tool; `None` for a tool no surface gates.
    #[builder(default = None)]
    pub surface: Option<Surface>,
    /// Alternate description and input schema listed for callers in a Personal namespace.
    #[builder(default = None)]
    pub personal_listing: Option<(String, Map<String, Value>)>,
    /// Marks a read-only built-in or host tool so chat clients can list it without write prompts.
    #[builder(default = false)]
    pub read_only: bool,
    #[builder(setter(!into))]
    pub handler: McpToolHandler,
    /// Optional formatter turning a handler result into structured content and a text block.
    #[builder(default = None, setter(!into))]
    pub result_formatter: Option<McpResultFormatter>,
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

#[derive(Clone, Debug, thiserror::Error, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[error("{detail}")]
pub struct McpToolFailure {
    pub code: String,
    pub detail: String,
    #[builder(default = Vec::new())]
    pub errors: Vec<lorebay_problem::InvalidFieldDocument>,
    #[builder(default = None)]
    pub notice: Option<String>,
    #[builder(default = None)]
    pub reason: Option<String>,
    /// A value the refused call can be made again with, such as a free slug.
    #[builder(default = None)]
    pub suggestion: Option<String>,
}

impl From<lorebay_problem::Problem> for McpToolFailure {
    fn from(problem: lorebay_problem::Problem) -> Self {
        Self {
            code: problem.code.code.into(),
            detail: problem.detail.english(),
            errors: problem.errors.iter().map(|error| error.english()).collect(),
            notice: None,
            reason: problem.reason.map(Into::into),
            suggestion: problem.suggestion.map(|suggestion| suggestion.english()),
        }
    }
}
