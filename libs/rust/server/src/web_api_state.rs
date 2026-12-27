use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, NamedAgentError, WEB_API_SURFACE, caller_resolver};
use lorebay_core::{
    Caller, CallerResolver, CreatedAgentSpace, FileStreams, LibraryState, LiveBus, NewSpace,
    PreviewError,
};
use lorebay_http::KeyedWrite;
use lorebay_problem::Problem;
use lorebay_types::{Bases, Parts};
use lorebay_web_api::{
    ClientHints, GrantRequest, IssueItem, LiveSettings, OpenedGrant, OpenedTab, RenewItem,
    UploadSlots, WebApiState,
};
use sea_orm::prelude::DateTimeUtc;
use serde_json::Value;

use crate::AppState;
use crate::agent_tools::create_agent_space;
use crate::preview_grants::{PreviewGrants, TabRenewedEvery};

#[derive(Clone)]
pub(crate) struct WebApiParts {
    library: LibraryState,
    database: lorebay_database::Database,
    caller: Arc<dyn CallerResolver>,
    live_bus: Arc<dyn LiveBus>,
    streams: FileStreams,
    slots: Arc<UploadSlots>,
    clock: Arc<dyn lorebay_types::Clock>,
    agent_timers: lorebay_auth::AgentSignInTimers,
    preview_grants: PreviewGrants,
    pub(crate) live_settings: LiveSettings,
    pub(crate) tab_renewed_every: TabRenewedEvery,
}

impl WebApiParts {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
        let bases = parts.get::<Bases>().context("missing Bases")?;
        Ok(Self {
            database: parts
                .get::<lorebay_database::Database>()
                .context("missing Database")?,
            library: parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
            live_bus: parts
                .get::<Arc<dyn LiveBus>>()
                .context("missing live bus")?,
            caller: caller_resolver(parts, WEB_API_SURFACE)?,
            streams: parts.get::<FileStreams>().context("missing FileStreams")?,
            slots: parts
                .get::<Arc<UploadSlots>>()
                .context("missing UploadSlots")?,
            clock: parts
                .get::<Arc<dyn lorebay_types::Clock>>()
                .context("missing Clock")?,
            agent_timers: parts
                .get::<lorebay_auth::AgentSignInTimers>()
                .context("missing AgentSignInTimers")?,
            preview_grants: PreviewGrants::new(parts)?,
            live_settings: LiveSettings::from_bases(&bases)?,
            tab_renewed_every: parts
                .get::<TabRenewedEvery>()
                .context("missing TabRenewedEvery")?,
        })
    }
}

impl fmt::Debug for WebApiParts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebApiParts")
            .finish_non_exhaustive()
    }
}

impl WebApiState for AppState {
    fn library(&self) -> &LibraryState {
        &self.web_api.library
    }

    fn drain_live_bus(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let web = &self.web_api;
            if let Err(error) = web.live_bus.drain(&web.database, Duration::ZERO).await {
                tracing::warn!(%error, "Could not drain committed display hints");
            }
        })
    }

    fn live_agent_tools(
        &self,
        tenant_id: &str,
        person_id: &str,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        let tenant_id = tenant_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            lorebay_auth::live_agent_tools(
                &self.web_api.database,
                &tenant_id,
                &person_id,
                self.web_api.clock.now(),
                self.web_api.agent_timers.unused,
            )
            .await
        })
    }

    fn agent_hears_next_chat<'a>(
        &'a self,
        caller: &'a Caller,
        agent_id: &'a str,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(lorebay_auth::agent_hears_next_chat(
            &self.web_api.database,
            caller,
            agent_id,
            self.web_api.clock.now(),
        ))
    }

    fn plugin_suggested<'a>(
        &'a self,
        tenant_id: &'a str,
        person_id: &'a str,
        tool: &'a str,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(lorebay_auth::plugin_suggested(
            &self.web_api.database,
            (tenant_id, person_id, tool),
            self.web_api.clock.now(),
            self.web_api.agent_timers.unused,
        ))
    }

    fn create_space_as_agent<'a>(
        &'a self,
        caller: &'a Caller,
        input: NewSpace,
        keyed: Option<KeyedWrite>,
    ) -> BoxFuture<'a, Result<(CreatedAgentSpace, Value), Box<Problem>>> {
        Box::pin(async move {
            let state = AuthState::from_ref(self);
            let session = caller.agent_session_key.as_deref();
            let (created, session_start) =
                create_agent_space(&state, caller, input, keyed, (session, false))
                    .await
                    .map_err(|error| Box::new(Problem::from(error)))?;
            let session_start = lorebay_auth::session_start_response(session_start)
                .map_err(|error| Box::new(error.into_problem()))?;
            let session_start = serde_json::to_value(session_start).map_err(|error| {
                Box::new(Problem::from(NamedAgentError::Internal(error.into())))
            })?;
            Ok((created, session_start))
        })
    }

    fn caller_time_zone(&self, person_id: &str) -> BoxFuture<'_, Result<Option<String>>> {
        let person_id = person_id.to_owned();
        Box::pin(
            async move { lorebay_auth::person_time_zone(&self.web_api.database, &person_id).await },
        )
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.web_api.caller.as_ref()
    }

    fn file_streams(&self) -> &FileStreams {
        &self.web_api.streams
    }

    fn upload_slots(&self) -> &UploadSlots {
        &self.web_api.slots
    }

    fn issue_preview_grants<'a>(
        &'a self,
        caller: &'a Caller,
        namespace: &'a str,
        items: &'a [GrantRequest],
        client_hints: Option<&'a ClientHints>,
    ) -> BoxFuture<'a, Result<Vec<IssueItem>, PreviewError>> {
        Box::pin(
            self.web_api
                .preview_grants
                .issue(caller, namespace, items, client_hints),
        )
    }

    fn renew_preview_grants<'a>(
        &'a self,
        caller: &'a Caller,
        namespace: &'a str,
        tokens: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<RenewItem>, PreviewError>> {
        Box::pin(self.web_api.preview_grants.renew(caller, namespace, tokens))
    }

    fn open_preview_grant<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<OpenedGrant>>> {
        Box::pin(self.web_api.preview_grants.open(token))
    }

    fn open_tab_grant<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<OpenedTab>>> {
        Box::pin(self.web_api.preview_grants.open_tab(token))
    }

    fn renew_tab_grant<'a>(
        &'a self,
        token: &'a str,
        tab_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<DateTimeUtc>, PreviewError>> {
        Box::pin(self.web_api.preview_grants.renew_tab(token, tab_key))
    }
}
