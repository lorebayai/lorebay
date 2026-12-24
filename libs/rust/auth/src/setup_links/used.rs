use anyhow::Result;
use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SetupLinkJoined;

/// Keeps a Host's own records in step with the setup links it issued.
pub trait SetupLinkUsedCallback: Send + Sync {
    /// Runs on each fresh acceptance that uses a link, before in-write consumers; a retry after a rollback runs it again.
    /// Do database work on `transaction` only; on an error, whoever began the transaction must roll it back.
    fn setup_link_used<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>>;
}

/// A setup link its acceptance has just used; `joined` is `Added` for a person who rejoins.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkUsed<'a> {
    pub tenant_id: Uuid,
    pub link: Uuid,
    pub account_id: Uuid,
    pub joined: &'a SetupLinkJoined,
    /// The spaces this acceptance added the person to.
    pub spaces: &'a [Uuid],
}
