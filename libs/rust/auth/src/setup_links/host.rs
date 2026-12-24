use lorebay_core::WriteOutcome;
use sea_orm::DatabaseTransaction;

use super::accept::{accept_in, read_context_in};
use super::{Acceptance, SetupLinkAcceptance, SetupLinkAccepted, SetupLinkError};
use crate::AuthState;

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
        .build();
    accept_in(state, transaction, &context, &acceptance).await
}
