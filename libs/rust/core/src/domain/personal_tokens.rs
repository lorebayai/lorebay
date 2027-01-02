use std::collections::BTreeMap;
use std::sync::Arc;

use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::PersonRequestError;
use super::request_ask::{lock_tenant_opening, open_host_request};
use super::stored::require_stored_id;
use crate::entitlements::host_reason_values;
use crate::repository::{MemberRepository, PersonRepository, PersonRequestRepository};
use crate::{
    AskHostRequest, AskHostTarget, Caller, HeldJoin, HostRequestKind, HostRequestWords,
    LibraryState, RequestForm, RequestText, RouteAsk, TokenIdentity, Write, WriteOperation,
    notification_names_in,
};

#[derive(Clone, Debug)]
pub enum TokenRequestState {
    Approved,
    Stopped,
    Waiting(String),
}

async fn hold_kind_and_waiter(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    held: &HeldJoin,
) -> anyhow::Result<(Arc<dyn HostRequestKind>, Uuid)> {
    let kind = state
        .settings()
        .request_kinds
        .get(&held.kind)
        .filter(|kind| kind.form() == RequestForm::Approval)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Token hold needs a registered Approval kind"))?;
    anyhow::ensure!(
        held.request.is_none(),
        "A new token hold must open its own request"
    );
    anyhow::ensure!(
        host_reason_values(&state.settings().catalogs, held.code, &held.line).is_some(),
        "Token hold reason must come from a registered catalog"
    );
    let ask = RouteAsk {
        tenant_id: require_stored_id(&caller.tenant_id)?,
        agent: None,
        sponsor: require_stored_id(caller.person_id())?,
        space: None,
    };
    let waiter = kind
        .route(tx, &ask)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Host kind `{}` named no recipient", held.kind))?;
    Ok((kind, waiter))
}

/// Takes the Host-hold locks for a token creation approval in the design's lock order.
pub async fn lock_token_hold(
    write: &Write<'_>,
    caller: &Caller,
    held: &HeldJoin,
) -> Result<(), PersonRequestError> {
    let (kind, waiter) =
        hold_kind_and_waiter(write.state(), write.transaction(), caller, held).await?;
    lock_tenant_opening(write, caller, kind.changes_people()).await?;
    PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .share_ids(
            &caller.tenant_id,
            &[caller.person_id().to_owned(), waiter.to_string()],
        )
        .await?;
    Ok(())
}

/// Locks a personal token's space roster for a control approval without refusing on missing rows.
pub async fn lock_personal_token_space_roster(
    write: &Write<'_>,
    space: Uuid,
) -> Result<(), PersonRequestError> {
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space.to_string())
        .await?;
    Ok(())
}

/// Opens the Host's approval in the token creation transaction, with no agent or space.
pub async fn hold_personal_token(
    write: &mut Write<'_>,
    caller: &Caller,
    token: &TokenIdentity,
    held: &HeldJoin,
) -> anyhow::Result<Uuid> {
    let (kind, waiter) =
        hold_kind_and_waiter(write.state(), write.transaction(), caller, held).await?;
    let requested = open_host_request(
        write,
        caller,
        AskHostRequest::builder()
            .kind(held.kind.clone())
            .to(waiter.to_string())
            .target(Some(AskHostTarget {
                kind: "token".into(),
                id: token.id.clone(),
                title: RequestText::plain(token.name.clone()),
            }))
            .words(HostRequestWords::Approval {
                action: RequestText::coded(held.code, held.line.clone()),
                values: Vec::new(),
                meanwhile: None,
            })
            .build(),
        (kind.as_ref(), WriteOperation::AskApproval),
    )
    .await?;
    Ok(require_stored_id(&requested.request.details.id)?)
}

/// Reads token approvals and their current waiters in one tenant without crossing Auth's table boundary.
pub async fn token_requests_in(
    tx: &DatabaseTransaction,
    tenant: &str,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, TokenRequestState>, DbErr> {
    let tenant = require_stored_id(tenant)?;
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .by_ids(ids)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant)
        .collect::<Vec<_>>();
    let waiters: Vec<_> = rows.iter().filter_map(|row| row.waits_on).collect();
    let names = notification_names_in(tx, &waiters).await?;
    rows.into_iter()
        .map(|row| {
            let state = if row.status == "pending" {
                TokenRequestState::Waiting(
                    row.waits_on
                        .and_then(|id| names.get(&id).cloned())
                        .ok_or_else(|| DbErr::Type("Token request has no waiter".into()))?,
                )
            } else if row.status == "resolved"
                && row.resolution_decision.as_deref() == Some("approve_request")
            {
                TokenRequestState::Approved
            } else {
                TokenRequestState::Stopped
            };
            Ok((row.id, state))
        })
        .collect()
}
