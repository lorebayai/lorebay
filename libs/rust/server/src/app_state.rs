use std::sync::Arc;

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::FromRef;
use lorebay_auth::AuthState;
use lorebay_live::LiveState;
use lorebay_mcp::McpState;
use lorebay_notifications::NotificationsState;
use lorebay_types::{Bases, Parts, Released};

use crate::ServerConfig;
use crate::openapi::Documents;
use crate::web_api_state::WebApiParts;
use crate::web_proxy::WebProxy;

/// What every route of a server shares: each route-serving crate's state, whole.
#[derive(Clone, Debug)]
pub struct AppState {
    pub(crate) bases: Bases,
    pub(crate) documents: Arc<Documents>,
    pub(crate) web_api: WebApiParts,
    pub(crate) web_proxy: Option<WebProxy>,
    auth: AuthState,
    live: LiveState,
    mcp: McpState,
    notifications: NotificationsState,
    released: Released,
    discovery: Bytes,
}

impl AppState {
    pub(crate) fn new(parts: &Parts, config: &ServerConfig) -> Result<Self> {
        Ok(Self {
            documents: parts
                .get::<Arc<Documents>>()
                .context("missing OpenAPI documents")?,
            discovery: parts.get::<Bytes>().context("missing discovery")?,
            bases: parts.get::<Bases>().context("missing Bases")?,
            web_api: WebApiParts::new(parts)?,
            web_proxy: WebProxy::new(config, &parts.get::<Bases>().context("missing Bases")?)?,
            auth: lorebay_auth::state(parts)?,
            live: lorebay_live::state(parts)?,
            mcp: lorebay_mcp::state(parts)?,
            notifications: lorebay_notifications::state(parts)?,
            released: parts.get::<Released>().context("missing Released")?,
        })
    }
}

impl FromRef<AppState> for AuthState {
    fn from_ref(state: &AppState) -> Self {
        state.auth.clone()
    }
}

impl FromRef<AppState> for LiveState {
    fn from_ref(state: &AppState) -> Self {
        state.live.clone()
    }
}

impl FromRef<AppState> for McpState {
    fn from_ref(state: &AppState) -> Self {
        state.mcp.clone()
    }
}

impl FromRef<AppState> for NotificationsState {
    fn from_ref(state: &AppState) -> Self {
        state.notifications.clone()
    }
}

impl FromRef<AppState> for Released {
    fn from_ref(state: &AppState) -> Self {
        state.released.clone()
    }
}

impl FromRef<AppState> for Bytes {
    fn from_ref(state: &AppState) -> Self {
        state.discovery.clone()
    }
}
