use std::fmt;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::FromRef;
use lorebay_audit::AuditExportBatch;
use lorebay_auth::AuthState;
use lorebay_core::RequestSizes;
use lorebay_http::{HttpLimits, LargeBodies, ProblemSettings, WriteOutcomeObserver};
use lorebay_live::LiveState;
use lorebay_mcp::McpState;
use lorebay_messages::Catalogs;
use lorebay_notifications::NotificationsState;
use lorebay_problem::ExitCodes;
use lorebay_types::{Bases, Parts, Released};
use lorebay_web_api::WebApiState;
use uuid::Uuid;

use crate::capacity::ServerLimits;
use crate::openapi::Documents;
use crate::skill::SkillDocument;
use crate::web_api_state::WebApiParts;
use crate::web_proxy::WebProxy;
use crate::{HostFiles, ServerConfig};

/// What every route of a server shares: each route-serving crate's state, whole.
#[derive(Clone)]
pub struct AppState {
    pub(crate) audit_export: AuditExportBatch,
    pub(crate) bases: Bases,
    pub(crate) documents: Arc<Documents>,
    pub(crate) web_api: WebApiParts,
    pub(crate) web_proxy: Option<WebProxy>,
    pub(crate) write_outcome: Option<Arc<dyn WriteOutcomeObserver>>,
    auth: AuthState,
    live: LiveState,
    mcp: McpState,
    notifications: NotificationsState,
    released: Released,
    discovery: Bytes,
    skill: SkillDocument,
    catalogs: Arc<Catalogs>,
    accept_language_entries: usize,
    limits: HttpLimits,
    pub(crate) request_sizes: RequestSizes,
    large_bodies: LargeBodies,
}

impl AppState {
    /// Sealed file access under `ext/tenants/<tenant_id>/` for a Host-authorized tenant.
    pub fn host_files(&self, tenant_id: Uuid) -> HostFiles {
        let streams = self.file_streams();
        HostFiles::new(Arc::clone(&streams.blobs), streams.keys.clone(), tenant_id)
    }

    pub(crate) fn new(parts: &Parts, config: &ServerConfig) -> Result<Self> {
        let limits = parts.get::<HttpLimits>().context("missing HttpLimits")?;
        let request_sizes = parts
            .get::<RequestSizes>()
            .context("missing RequestSizes")?;
        Ok(Self {
            request_sizes,
            large_bodies: LargeBodies::new(request_sizes.mcp),
            audit_export: parts
                .get::<AuditExportBatch>()
                .context("missing AuditExportBatch")?,
            documents: parts
                .get::<Arc<Documents>>()
                .context("missing OpenAPI documents")?,
            discovery: parts.get::<Bytes>().context("missing discovery")?,
            skill: parts.get::<SkillDocument>().context("missing skill")?,
            bases: parts.get::<Bases>().context("missing Bases")?,
            web_api: WebApiParts::new(parts)?,
            write_outcome: parts.get::<Arc<dyn WriteOutcomeObserver>>(),
            web_proxy: WebProxy::new(
                config,
                &parts.get::<Bases>().context("missing Bases")?,
                (
                    limits,
                    parts
                        .get::<ServerLimits>()
                        .context("missing ServerLimits")?,
                ),
            )?,
            auth: lorebay_auth::state(parts)?,
            live: lorebay_live::state(parts)?,
            mcp: lorebay_mcp::state(parts)?,
            notifications: lorebay_notifications::state(parts)?,
            released: parts.get::<Released>().context("missing Released")?,
            catalogs: parts
                .get::<Arc<Catalogs>>()
                .context("missing message catalogs")?,
            accept_language_entries: config.http.accept_language_entries(),
            limits,
        })
    }

    pub(crate) fn problem_settings(&self, exit_codes: ExitCodes) -> ProblemSettings {
        ProblemSettings::builder()
            .exit_codes(exit_codes)
            .host(self.library().settings().server_name.clone())
            .catalogs(self.catalogs.clone())
            .accept_language_entries(self.accept_language_entries)
            .limits(self.limits)
            .large_bodies(Some(self.large_bodies.clone()))
            .build()
    }

    pub(crate) fn described_tools(&self) -> Vec<serde_json::Value> {
        self.mcp.described_tools(&self.released)
    }

    pub(crate) fn openapi_default(&self) -> anyhow::Result<(serde_json::Value, serde_json::Value)> {
        Ok((
            serde_json::to_value(&self.documents.full)?,
            serde_json::to_value(&self.documents.public)?,
        ))
    }
}

impl fmt::Debug for AppState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppState")
            .field("bases", &self.bases)
            .field("released", &self.released)
            .finish_non_exhaustive()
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

impl FromRef<AppState> for SkillDocument {
    fn from_ref(state: &AppState) -> Self {
        state.skill.clone()
    }
}
