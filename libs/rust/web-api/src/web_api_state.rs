use futures_util::future::BoxFuture;

use lorebay_core::{Caller, CallerResolver, FileStreams, LibraryState, PreviewError};

use crate::{GrantRequest, IssueItem, RenewItem, UploadSlots};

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
}
