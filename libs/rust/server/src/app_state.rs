use axum::extract::FromRef;
use lorebay_auth::AuthState;
use lorebay_live::LiveState;
use lorebay_mcp::McpState;
use lorebay_notifications::NotificationsState;
use lorebay_renderer::RendererState;
use lorebay_types::Parts;
use lorebay_web_api::ApiState;

/// What every route of a server shares: each route-serving crate's state, whole.
#[derive(Clone, Debug)]
pub struct AppState {
    api: ApiState,
    auth: AuthState,
    live: LiveState,
    mcp: McpState,
    notifications: NotificationsState,
    renderer: RendererState,
}

impl AppState {
    pub(crate) fn new(parts: &Parts) -> Self {
        Self {
            api: lorebay_web_api::state(parts),
            auth: lorebay_auth::state(parts),
            live: lorebay_live::state(parts),
            mcp: lorebay_mcp::state(parts),
            notifications: lorebay_notifications::state(parts),
            renderer: lorebay_renderer::state(parts),
        }
    }
}

impl FromRef<AppState> for ApiState {
    fn from_ref(state: &AppState) -> Self {
        state.api.clone()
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

impl FromRef<AppState> for RendererState {
    fn from_ref(state: &AppState) -> Self {
        state.renderer.clone()
    }
}
