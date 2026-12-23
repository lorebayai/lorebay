use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_types::{HashKey, Secret};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::session;
use crate::{AccountFeature, AccountFlow, AuthState, FlowMode};

/// The longest a recovery lasts after the sign-in that proved it.
pub(crate) const RECOVERY_WINDOW: TimeDelta = TimeDelta::hours(1);

/// A new proof: the reference for the browser, its hash for the session, and when it lapses.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RecoveryProof {
    pub reference: Secret<String>,
    pub hash: String,
    pub expires_at: DateTime<Utc>,
}

/// Who runs recovery here, where the account store offers it.
pub(crate) fn recovery_flow(state: &AuthState) -> Option<FlowMode> {
    let store = &state.identity.account_store;
    store.flow_mode(AccountFlow::Recovery).filter(|flow| {
        store
            .capabilities()
            .features
            .contains(&AccountFeature::Recovery)
            && (*flow == FlowMode::Hosted || store.clone().database_accounts().is_some())
    })
}

pub(crate) fn mint(
    hash_key: &HashKey,
    expires_at: DateTime<Utc>,
) -> Result<RecoveryProof, getrandom::Error> {
    let mut bytes = [0; REFERENCE_BYTES];
    getrandom::fill(&mut bytes)?;
    let reference = Secret::from(URL_SAFE_NO_PAD.encode(bytes));
    Ok(RecoveryProof::builder()
        .hash(hash_reference(hash_key, &reference))
        .reference(reference)
        .expires_at(expires_at)
        .build())
}

pub(crate) fn hash_reference(hash_key: &HashKey, reference: &Secret<String>) -> String {
    hash_key.keyed_hash(REFERENCE_LABEL, reference.expose())
}

/// The session holds an unspent, unexpired proof for this reference that no other key holds.
pub(crate) fn holds_proof(
    session: &session::Model,
    account_id: Uuid,
    reference_hash: &str,
    key: Uuid,
    now: DateTime<Utc>,
) -> bool {
    session.account_id == account_id
        && session.ended_at.is_none()
        && session.recovery_hash.as_deref() == Some(reference_hash)
        && session
            .recovery_expires_at
            .is_some_and(|expires_at| expires_at > now)
        && session.recovery_key.is_none_or(|held| held == key)
}

const REFERENCE_BYTES: usize = 32;
const REFERENCE_LABEL: &str = "auth.recovery_reference";
