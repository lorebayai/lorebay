use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use futures_util::future::BoxFuture;
use uuid::Uuid;

// TODO(#355): implement over the account store and Core's people reads.
/// Batched recipient reads for the notifications pipeline and delivery.
pub trait RecipientDirectory: Send + Sync {
    /// Each person's account, through the link that outlives a removal.
    ///
    /// An absent or purged link may be omitted. Return an error if the read failed or is incomplete.
    fn accounts<'a>(
        &'a self,
        tenant_id: Uuid,
        person_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Uuid>>>;

    /// The accounts among these whose deletion has started.
    fn deleting<'a>(&'a self, account_ids: &'a [Uuid]) -> BoxFuture<'a, Result<HashSet<Uuid>>>;

    /// Each account's profile time zone, an IANA name.
    fn time_zones<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>>;

    /// Each account's verified email address.
    fn verified_addresses<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>>;

    /// The address an `account.email_changed` event replaced, while it is kept.
    fn previous_address(&self, event_id: Uuid) -> BoxFuture<'_, Result<Option<String>>>;

    /// The tenant ID and person ID of each account's Personal namespace.
    fn personal_namespaces<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, (Uuid, Uuid)>>>;

    /// Each account's active tenant and person IDs, including its Personal namespace.
    #[expect(
        clippy::type_complexity,
        reason = "The port exposes account, tenant and person IDs directly."
    )]
    fn tenants<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>>>;

    /// Display names by ID of people, agents, spaces and orgs.
    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>>;
}
