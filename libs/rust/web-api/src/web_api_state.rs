use futures_util::future::BoxFuture;

use lorebay_core::{
    Caller, CallerResolver, FileStreams, LibraryState, NewSpace, PreviewError, Space, SpaceError,
};
use lorebay_http::KeyedWrite;
use lorebay_problem::Problem;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{GrantPurpose, GrantRequest, IssueItem, RenewItem, UploadSlots};

/// What a live preview token stands for: its person now, one version and one purpose.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OpenedGrant {
    pub caller: Caller,
    pub version_id: Uuid,
    pub purpose: GrantPurpose,
}

/// Why an agent's create was refused.
#[derive(Debug)]
pub enum AgentSpaceError {
    /// A refusal only an agent can meet, ready to answer.
    Problem(Box<Problem>),
    /// Answered in the words of a person's create.
    Space(SpaceError),
}

/// Supplies per-server dependencies shared by Core Web API and content handlers.
pub trait WebApiState: Clone + Send + Sync + 'static {
    /// Returns the shared Core state through which handlers access content and enforce permissions.
    fn library(&self) -> &LibraryState;

    /// Publishes live hints queued by committed Web API operations.
    fn drain_live_bus(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    /// Lists the caller's unexpired live sign-in tools in most-recent-use order, without writing.
    fn live_agent_tools(
        &self,
        tenant_id: &str,
        person_id: &str,
    ) -> BoxFuture<'_, anyhow::Result<Vec<String>>>;

    /// Creates a space for the agent's sponsor, as the Owner, and admits the agent.
    ///
    /// Returns the space with its session start, and returns both again for a repeated key.
    fn create_space_as_agent<'a>(
        &'a self,
        caller: &'a Caller,
        input: NewSpace,
        keyed: Option<KeyedWrite>,
    ) -> BoxFuture<'a, Result<(Space, Value), AgentSpaceError>>;

    fn caller_time_zone(&self, person_id: &str) -> BoxFuture<'_, anyhow::Result<Option<String>>>;

    /// Accepts both person and agent sign-ins for the Web API surface.
    fn caller_resolver(&self) -> &dyn CallerResolver;

    /// Returns the shared sealed content streams.
    fn file_streams(&self) -> &FileStreams;

    /// Returns the per-process upload admission counters shared by listeners.
    fn upload_slots(&self) -> &UploadSlots;

    /// Issues browser preview grants for a namespace's readable file versions.
    fn issue_preview_grants<'a>(
        &'a self,
        caller: &'a Caller,
        namespace: &'a str,
        items: &'a [GrantRequest],
    ) -> BoxFuture<'a, Result<Vec<IssueItem>, PreviewError>>;

    /// Renews existing browser preview grants against the caller's own session.
    fn renew_preview_grants<'a>(
        &'a self,
        caller: &'a Caller,
        namespace: &'a str,
        tokens: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<RenewItem>, PreviewError>>;

    /// Opens the grant a preview address carries, without counting as a use of its session.
    ///
    /// `None` when the token opens nothing now, whatever the reason. An error is a fault here.
    fn open_preview_grant<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<OpenedGrant>>>;
}
