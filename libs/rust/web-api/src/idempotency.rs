use std::time::SystemTime;

use lorebay_core::{Caller, Space};
use lorebay_http::{IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall};
use serde::Serialize;
use uuid::Uuid;

use crate::problems::ApiProblem;

pub(crate) fn keyed_write(
    caller: &Caller,
    key: Option<IdempotencyKey>,
    (method, route, ids): (&str, &str, Vec<Uuid>),
    request: Option<&impl Serialize>,
) -> Result<Option<KeyedWrite>, ApiProblem> {
    key.map(|key| {
        let call = RouteCall::builder()
            .method(method)
            .route(route)
            .tenant_id(Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?)
            .object_ids(ids)
            .build();
        let identity = caller_identity(caller)?;
        let digest = request
            .map_or_else(
                || RequestDigest::route_only(&call),
                |request| RequestDigest::of(&call, request),
            )
            .map_err(|error| ApiProblem::internal(&error))?;
        Ok(KeyedWrite::builder()
            .caller(identity)
            .key(key)
            .call(call)
            .digest(digest)
            .received_at(SystemTime::now())
            .build())
    })
    .transpose()
}

fn caller_identity(caller: &Caller) -> Result<IdempotencyCaller, ApiProblem> {
    if let Some(agent) = &caller.agent {
        return Uuid::parse_str(&agent.id)
            .map(IdempotencyCaller::Agent)
            .map_err(|error| ApiProblem::internal(&error));
    }
    let account = caller.account_id.as_deref().ok_or_else(|| {
        ApiProblem::internal(anyhow::anyhow!("Missing caller account identity").as_ref())
    })?;
    Uuid::parse_str(account)
        .map(IdempotencyCaller::Account)
        .map_err(|error| ApiProblem::internal(&error))
}

pub(crate) async fn resolve_write_space(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    operation: lorebay_core::WriteOperation,
) -> Result<String, ApiProblem> {
    Ok(
        resolve_write_space_with_role(state, caller, space, operation)
            .await?
            .id,
    )
}

pub(crate) async fn resolve_write_space_with_role(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    operation: lorebay_core::WriteOperation,
) -> Result<Space, ApiProblem> {
    lorebay_core::authorize_repeat(
        state,
        caller,
        operation,
        lorebay_core::CallTarget::Space(space),
    )
    .await?;
    Ok(lorebay_core::read_space(state, caller, space).await?)
}
