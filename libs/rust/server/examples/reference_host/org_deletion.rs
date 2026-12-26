use std::sync::OnceLock;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use lorebay_auth::{
    AuthProblem, AuthState, OrgDeletion, TenantDeletionError, VerifiedCaller,
    delete_org_tenant_checked_in_write, preview_delete_tenant,
};
use lorebay_core::{
    Caller, CallerError, FreshAction, FreshAsk, FreshNeed, TenantError, resolve_tenant,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall, RunKey, WriteOutcome, claim_write, find_outcome, find_unresolved_outcome,
    idempotency_layer, server_internal,
};
use lorebay_messages::Message;
use lorebay_problem::ProblemDocument;
use lorebay_server::AppState;
use lorebay_storage::{ErasureRecord, Scope, ScopeKind, covering_tombstones, journal_entry};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use self::confirmation::{SlugMismatch, confirmed_org};
use super::routes::{invalid, problem, require_idempotency_key};

mod confirmation;

const DELETE_ROUTE: &str = "/v1/ref/namespaces/{namespace}";

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct DeletionPreviewResponse {
    spaces: u64,
    goals: u64,
    tasks: u64,
    knowledge_entries: u64,
    files: u64,
    people: u64,
    agents: u64,
    lines: Vec<String>,
    refusal: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ConfirmDeletion {
    confirm_slug: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeletionRequest {
    namespace: String,
    confirm_slug: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct DeletionResponse {
    outcome: WriteOutcome,
    id: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/namespaces/{namespace}/deletion-preview",
            get(deletion_preview),
        )
        .route(
            "/namespaces/{namespace}",
            delete(delete_org).layer(idempotency_layer()),
        )
}

#[utoipa::path(get, path = "/v1/ref/namespaces/{namespace}/deletion-preview", operation_id = "org_deletion_preview",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")), responses(
        (status = 200, description = "The counts, host lines and optional refusal", body = DeletionPreviewResponse),
        (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only or ref.admin_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "tenant.personal_namespace", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(super) async fn deletion_preview(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
) -> Result<Json<DeletionPreviewResponse>, AuthProblem> {
    caller.person()?;
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(TenantError::from)?;
    let tenant = resolve_tenant(&tx, &namespace).await?;
    let preview = preview_delete_tenant(&auth, &tx, &caller.library_caller(), &tenant.id)
        .await
        .map_err(deletion_problem)?;
    tx.commit().await.map_err(TenantError::from)?;
    Ok(Json(DeletionPreviewResponse {
        spaces: preview.counts.spaces,
        goals: preview.counts.goals,
        tasks: preview.counts.tasks,
        knowledge_entries: preview.counts.knowledge_entries,
        files: preview.counts.files,
        people: preview.counts.people,
        agents: preview.counts.agents,
        lines: preview.host.lines.iter().map(Message::english).collect(),
        refusal: preview.host.refusal.map(|refusal| refusal.code.to_owned()),
    }))
}

#[utoipa::path(delete, path = "/v1/ref/namespaces/{namespace}", operation_id = "delete_org", request_body = ConfirmDeletion,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = String, Header, description = "Required UUIDv7")), responses(
        (status = 200, description = "The deletion outcome and tenant ID", body = DeletionResponse),
        (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only, ref.admin_only or session.fresh_sign_in_required", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "tenant.personal_namespace", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed, idempotency.key_reused or idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(super) async fn delete_org(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    key: Option<IdempotencyKey>,
    Json(body): Json<ConfirmDeletion>,
) -> Result<(StatusCode, Json<DeletionResponse>), AuthProblem> {
    let person = caller.person()?;
    let key = require_idempotency_key(key)?;
    let account = Uuid::parse_str(&person.account_id).map_err(|_| server_internal())?;
    let holder = RunKey {
        caller: IdempotencyCaller::Account(account),
        key,
    };
    let request = DeletionRequest {
        namespace,
        confirm_slug: body.confirm_slug,
    };
    let call = RouteCall::builder()
        .method("DELETE")
        .route(DELETE_ROUTE)
        .build();
    let received_at = auth.clock.now();
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(TenantError::from)?;
    let tenant = match resolve_tenant(&tx, &request.namespace).await {
        Ok(tenant) => tenant,
        Err(TenantError::NotFound) => {
            let (id, receipt) = find_unresolved_outcome(&tx, holder, &call, &request, received_at)
                .await?
                .ok_or(TenantError::NotFound)?;
            tx.commit().await.map_err(TenantError::from)?;
            return replay(&auth, id, receipt).await;
        }
        Err(error) => return Err(error.into()),
    };
    let id = Uuid::parse_str(&tenant.id).map_err(|_| server_internal())?;
    let call = RouteCall {
        tenant_id: Some(id),
        ..call
    };
    let digest = RequestDigest::of(&call, &request).map_err(anyhow::Error::from)?;
    let keyed = KeyedWrite {
        caller: holder.caller,
        key,
        call,
        digest,
        received_at,
    };
    let receipt = find_outcome(&tx, &keyed).await?;
    tx.commit().await.map_err(TenantError::from)?;
    if let Some(receipt) = receipt {
        return replay(&auth, id, receipt).await;
    }
    if person.tenant_id != tenant.id {
        return Err(TenantError::NotFound.into());
    }
    let confirm_slug = &request.confirm_slug;
    if *confirm_slug != tenant.slug {
        return Err(invalid(SlugMismatch));
    }
    run_deletion(&auth, &caller.library_caller(), id, confirm_slug, &keyed).await
}

async fn run_deletion(
    auth: &AuthState,
    caller: &Caller,
    id: Uuid,
    confirm_slug: &str,
    keyed: &KeyedWrite,
) -> Result<(StatusCode, Json<DeletionResponse>), AuthProblem> {
    let tx = auth
        .database
        .begin_write()
        .await
        .map_err(TenantError::from)?;
    let run = match claim_write(&tx, keyed).await? {
        Claim::Fresh(run) => run,
        Claim::Recorded(receipt) => {
            tx.rollback().await.map_err(TenantError::from)?;
            return replay(auth, id, receipt).await;
        }
    };
    let tenant_id = id.to_string();
    let name = OnceLock::new();
    let outcome = auth
        .library
        .run_write_in_transaction(&tx, async |write| {
            delete_org_tenant_checked_in_write(
                auth,
                write,
                OrgDeletion {
                    caller: Some(caller),
                    tenant_id: &tenant_id,
                },
                async |tx| {
                    let current = confirmed_org(tx, &tenant_id, confirm_slug).await?;
                    name.get_or_init(|| current.name);
                    Ok(())
                },
                async |tx| confirm_deletion(auth, tx, caller, &name, keyed).await,
            )
            .await
        })
        .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            tx.rollback().await.map_err(TenantError::from)?;
            return Err(deletion_problem(error));
        }
    };
    let receipt = RecordedOutcome {
        status: 200,
        result_ids: vec![id],
        erasure_entry_id: Some(outcome.value.entry_id),
    };
    run.record(&tx, &receipt).await?;
    auth.library
        .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
        .await?;
    let limit = auth.settings.storage_timeout;
    journal_entry(&auth.database, auth.blobs.as_ref(), limit, &outcome.value)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(deletion_response(StatusCode::OK, id))
}

async fn confirm_deletion(
    auth: &AuthState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    name: &OnceLock<String>,
    keyed: &KeyedWrite,
) -> Result<(), TenantDeletionError> {
    let name = name
        .get()
        .ok_or_else(|| anyhow::anyhow!("Org slug was not checked"))?;
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "delete_org",
            step: "ref.step_delete_org",
            target: name,
        },
    };
    auth.library
        .require_fresh_sign_in(tx, caller, ask)
        .await
        .map_err(|error| match error.downcast::<CallerError>() {
            Ok(error) => TenantError::Caller(error).into(),
            Err(error) => TenantDeletionError::Unavailable(error),
        })
}

async fn replay(
    auth: &AuthState,
    id: Uuid,
    receipt: RecordedOutcome,
) -> Result<(StatusCode, Json<DeletionResponse>), AuthProblem> {
    let scopes = [Scope {
        kind: ScopeKind::Tenant,
        id,
    }];
    if covering_tombstones(auth.database.connection(), &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .is_empty()
    {
        return Err(TenantError::NotFound.into());
    }
    let entry_id = receipt.erasure_entry_id.ok_or_else(server_internal)?;
    if receipt.result_ids != [id] {
        return Err(server_internal().into());
    }
    journal_entry(
        &auth.database,
        auth.blobs.as_ref(),
        auth.settings.storage_timeout,
        &ErasureRecord {
            entry_id,
            tombstone_ids: vec![],
        },
    )
    .await
    .map_err(anyhow::Error::from)?;
    let status = StatusCode::from_u16(receipt.status).map_err(|_| server_internal())?;
    Ok(deletion_response(status, id))
}

fn deletion_response(status: StatusCode, id: Uuid) -> (StatusCode, Json<DeletionResponse>) {
    (
        status,
        Json(DeletionResponse {
            outcome: WriteOutcome::Done,
            id: id.to_string(),
        }),
    )
}

fn deletion_problem(error: TenantDeletionError) -> AuthProblem {
    match error {
        TenantDeletionError::Tenant(error @ TenantError::PersonalNamespaceDeletion { .. }) => {
            problem(409, error.code(), error.to_string())
        }
        TenantDeletionError::Tenant(error) => error.into(),
        TenantDeletionError::Unavailable(error) => match error.downcast::<SlugMismatch>() {
            Ok(error) => invalid(error),
            Err(error) => error.into(),
        },
    }
}
