use chrono::{DateTime, Utc};
use lorebay_core::WriteOutcome;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::accept::{AcceptanceSpaces, accept_in, read_context_in};
use super::{Acceptance, SetupLinkAcceptance, SetupLinkAccepted, SetupLinkError};
use crate::AuthState;
use crate::repository::setup_link::SetupLinkRepository;

/// Call directly on a bounded Host transaction; commit the outcome once with finish_write, or roll back.
/// Runs the sole Core entry internally; AlreadyIn consumes the link, adding its spaces and no person event.
pub async fn accept_setup_link_in_transaction(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    request: SetupLinkAcceptance,
) -> Result<WriteOutcome<SetupLinkAccepted>, SetupLinkError> {
    let context = read_context_in(state, transaction, &request).await?;
    let acceptance = Acceptance::builder()
        .link(request.link)
        .code(request.code)
        .revision(request.revision)
        .key(None)
        .spaces(AcceptanceSpaces::Further {
            ids: request.spaces,
            ceiling: request.space_role_ceiling,
        })
        .build();
    accept_in(state, transaction, &context, &acceptance).await
}

/// Ends the tenant's unused address-bound links among `ids` in the Host's write.
/// The Host authorizes and records the change and takes `lock_tenant_for_person_change` first.
pub async fn end_setup_links_in(
    tx: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<(), SetupLinkError> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    Ok(SetupLinkRepository { connection: tx }
        .end_in_tenant(tenant, ids, now)
        .await?)
}
