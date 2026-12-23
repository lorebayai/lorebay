use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, NamedAgentError, WEB_API_SURFACE, caller_resolver};
use lorebay_core::{
    Caller, CallerResolver, FileStreams, LibraryState, LiveBus, NewSpace, PreviewError, Space,
    SpaceError,
};
use lorebay_http::KeyedWrite;
use lorebay_problem::Problem;
use lorebay_types::Parts;
use lorebay_web_api::{
    AgentSpaceError, GrantRequest, IssueItem, OpenedGrant, RenewItem, UploadSlots, WebApiState,
};
use serde_json::Value;

use crate::AppState;
use crate::agent_tools::create_agent_space;
use crate::preview_grants::PreviewGrants;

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
}

impl WebApiParts {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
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
            slots: Arc::new(UploadSlots::default()),
            clock: parts
                .get::<Arc<dyn lorebay_types::Clock>>()
                .context("missing Clock")?,
            agent_timers: parts
                .get::<lorebay_auth::AgentSignInTimers>()
                .context("missing AgentSignInTimers")?,
            preview_grants: PreviewGrants::new(parts)?,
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

    fn create_space_as_agent<'a>(
        &'a self,
        caller: &'a Caller,
        input: NewSpace,
        keyed: Option<KeyedWrite>,
    ) -> BoxFuture<'a, Result<(Space, Value), AgentSpaceError>> {
        Box::pin(async move {
            let state = AuthState::from_ref(self);
            let session = caller.agent_session_key.as_deref();
            create_agent_space(&state, caller, input, keyed, session)
                .await
                .map(|(created, session_start)| (created.space, session_start))
                .map_err(|error| agent_space_error(&state, error))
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
    ) -> BoxFuture<'a, Result<Vec<IssueItem>, PreviewError>> {
        Box::pin(self.web_api.preview_grants.issue(caller, namespace, items))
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
}

fn agent_space_error(state: &AuthState, error: NamedAgentError) -> AgentSpaceError {
    match error {
        NamedAgentError::Departure { source, .. } => agent_space_error(state, *source),
        NamedAgentError::SpaceFailure(error) => AgentSpaceError::Space(error),
        NamedAgentError::Database(error) => AgentSpaceError::Space(SpaceError::Database(error)),
        NamedAgentError::Internal(error) => AgentSpaceError::Space(SpaceError::Internal(error)),
        other => {
            let mut problem = Problem::from(other);
            let server_name = &state.library.settings().server_name;
            lorebay_http::fill_server_problem_detail(&mut problem, server_name);
            AgentSpaceError::Problem(Box::new(problem))
        }
    }
}
