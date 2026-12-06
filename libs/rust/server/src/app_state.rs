use anyhow::{Context, Result};
use axum::extract::FromRef;
use lorebay_auth::AuthState;
use lorebay_live::LiveState;
use lorebay_mcp::McpState;
use lorebay_notifications::NotificationsState;
use lorebay_types::{Parts, Released};

use crate::web_api_state::WebApiParts;

/// What every route of a server shares: each route-serving crate's state, whole.
#[derive(Clone, Debug)]
pub struct AppState {
    pub(crate) web_api: WebApiParts,
    auth: AuthState,
    live: LiveState,
    mcp: McpState,
    notifications: NotificationsState,
    released: Released,
}

impl AppState {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
        Ok(Self {
            web_api: WebApiParts::new(parts)?,
            auth: lorebay_auth::state(parts)?,
            live: lorebay_live::state(parts),
            mcp: lorebay_mcp::state(parts)?,
            notifications: lorebay_notifications::state(parts),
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
