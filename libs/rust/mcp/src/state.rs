use std::fmt;

use anyhow::{Context, Result};
use rmcp::transport::StreamableHttpService;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;

use lorebay_core::LibraryState;
use lorebay_types::Parts;

use crate::{McpServer, transport};

/// What the MCP routes' handlers share: Core's state and the built transport.
#[derive(Clone)]
pub struct McpState {
    pub(crate) library: LibraryState,
    pub(crate) transport: StreamableHttpService<McpServer, NeverSessionManager>,
}

impl fmt::Debug for McpState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("McpState").finish_non_exhaustive()
    }
}

/// Fails when LibraryState is missing or its public URL has no host or port.
pub fn state(parts: &Parts) -> Result<McpState> {
    let library = parts
        .get::<LibraryState>()
        .context("missing LibraryState")?;
    let transport = transport(&library, REQUEST_CARD_DISPLAY_NAME)?;
    Ok(McpState { library, transport })
}

const REQUEST_CARD_DISPLAY_NAME: &str = "Lorebay";
