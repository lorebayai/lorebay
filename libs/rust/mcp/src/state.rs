use std::fmt;
use std::sync::Arc;

use anyhow::{Context, Result};
use rmcp::transport::StreamableHttpService;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use url::Url;

use lorebay_core::{FileStreams, LibraryState, RequestSizes};
use lorebay_database::Database;
use lorebay_http::WriteOutcomeObserver;
use lorebay_types::{Bases, Parts, Released};

use crate::registry::ToolRegistry;
use crate::{McpServer, McpTool, Settings, transport};

/// What the MCP routes' handlers share: Core's state, the built transport and the bases an address needs.
#[derive(Clone)]
pub struct McpState {
    pub(crate) database: Database,
    pub(crate) library: LibraryState,
    pub(crate) tools: Arc<ToolRegistry>,
    pub(crate) transport: StreamableHttpService<McpServer, NeverSessionManager>,
    pub(crate) web: Url,
}

impl McpState {
    /// Returns every registered tool's schema JSON along with its optional release surface.
    #[doc(hidden)]
    pub fn described_tools(&self, released: &Released) -> Vec<serde_json::Value> {
        self.tools.described(released)
    }
}

impl fmt::Debug for McpState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("McpState").finish_non_exhaustive()
    }
}

/// Fails when Bases, Database, FileStreams, LibraryState, Released or RequestSizes is missing, the public URL has no host or port, a host tool's name is a duplicate or has no prefix, or a request-card locale table is missing or invalid.
pub fn state(parts: &Parts) -> Result<McpState> {
    let library = parts
        .get::<LibraryState>()
        .context("missing LibraryState")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let host_tools = parts.get::<Vec<McpTool>>().unwrap_or_default();
    let numbers = parts.get::<Settings>().unwrap_or_default();
    let tools = Arc::new(ToolRegistry::new(host_tools, library.settings(), numbers)?);
    let streams = parts.get::<FileStreams>().context("missing FileStreams")?;
    let body_limit = parts
        .get::<RequestSizes>()
        .context("missing RequestSizes")?
        .mcp;
    let write_outcome_observer = parts.get::<Arc<dyn WriteOutcomeObserver>>();
    let transport = transport(
        &library,
        streams,
        tools.clone(),
        released,
        write_outcome_observer,
        (REQUEST_CARD_DISPLAY_NAME, body_limit),
    )?;
    Ok(McpState {
        database: parts.get::<Database>().context("missing Database")?,
        library,
        tools,
        transport,
        web: parts.get::<Bases>().context("missing Bases")?.web,
    })
}

const REQUEST_CARD_DISPLAY_NAME: &str = "Lorebay";
