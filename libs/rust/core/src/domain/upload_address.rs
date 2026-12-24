use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use uuid::Uuid;

use super::agent_file_stores::check_part_admission;
use super::stored::{stored_id, wire_time};
use super::time::now_millis;
use crate::repository::AgentFileVersionRepository;
use crate::{ActorChannel, AgentFileError, Caller, CallerError, FileAt, LibraryState, TenantError};

/// The agent a store's upload address `key` stands for, to send that store's bytes and nothing else.
/// `None` for another key, store, space or file, and wherever that agent's own token could not send
/// a part that may still be committed. `at` takes the IDs the address holds.
pub async fn upload_address_caller(
    state: &LibraryState,
    at: FileAt<'_>,
    store: &str,
    key: &str,
) -> Result<Option<Caller>, AgentFileError> {
    let Some(caller) = signed_caller(state, &at, store, key).await? else {
        return Ok(None);
    };
    match check_part_admission(state, &caller, &at, store).await {
        Ok(()) => Ok(Some(caller)),
        Err(error) if error.is_server_fault() => Err(error),
        // Whoever holds a stale address learns no name from its refusal.
        Err(_) => Ok(None),
    }
}

/// The signed-in agent `key` names, while the store is open at `at`.
async fn signed_caller(
    state: &LibraryState,
    at: &FileAt<'_>,
    store: &str,
    key: &str,
) -> Result<Option<Caller>, AgentFileError> {
    let Some((store, sign_in)) =
        stored_id(store).and_then(|store| Some((store, signer(state, store, key)?)))
    else {
        return Ok(None);
    };
    let now = now_millis()?;
    state
        .run_server_read(async |handle| {
            let row = AgentFileVersionRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_id(store, false)
                .await?;
            let Some(row) = row.filter(|row| {
                row.completed_at.is_none()
                    && row.refused_at.is_none()
                    && row.erased_at.is_none()
                    && row
                        .expires_at
                        .is_some_and(|expires| wire_time(expires) > now)
                    && row.space_id.to_string() == at.space
                    && row.file_id.to_string() == at.file
            }) else {
                return Ok(None);
            };
            let Some(agent) = row.agent_id else {
                return Ok(None);
            };
            let caller = state
                .signed_in_agent(handle.transaction(), row.tenant_id, sign_in, agent)
                .await;
            match caller {
                Ok(caller) => Ok(caller.map(|caller| Caller {
                    channel: Some(ActorChannel::WebApi),
                    ..caller
                })),
                Err(error) if error.is::<CallerError>() || error.is::<TenantError>() => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
        .await
}

/// The key in a store's upload address: the sign-in that asked for it, signed with the store.
pub(super) fn upload_key(state: &LibraryState, store: Uuid, sign_in: Uuid) -> String {
    let mut key = sign_in.as_bytes().to_vec();
    key.extend(state.upload_address_mac(store, sign_in));
    URL_SAFE_NO_PAD.encode(key)
}

/// The sign-in a `key` names, when this server signed it for `store`.
fn signer(state: &LibraryState, store: Uuid, key: &str) -> Option<Uuid> {
    let bytes = URL_SAFE_NO_PAD.decode(key).ok()?;
    let (sign_in, mac) = bytes.split_first_chunk()?;
    let sign_in = Uuid::from_bytes(*sign_in);
    verify_slices_are_equal(&state.upload_address_mac(store, sign_in), mac).ok()?;
    Some(sign_in)
}
