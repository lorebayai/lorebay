use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, FixedOffset, Utc};
use lorebay_database::begin_read;
use lorebay_http::{
    ApiTime, IdempotencyCaller, IdempotencyKey, Page, PageQuery, ProblemResponse, RouteCall,
    WriteResult, invalid_cursor,
};
use lorebay_problem::ProblemDocument;
use lorebay_types::{CursorBinding, KeysetPosition, Secret, SortKey};
use serde::Serialize;
use serde_json::json;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AuthState;
use crate::caller::{SignedInAccount, bearer};
use crate::domain::named_agents::build_keyed_write;
use crate::domain::session::{SessionError, session_idle_cutoff};
use crate::domain::session_end::{EndSessionInput, end_sessions_keyed, wait_for_next_second};
use crate::entity::{device, session};
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, internal_problem, not_found_problem};
use crate::repository::device::{DevicePage, DeviceRepository};
use crate::repository::session::SessionRepository;
use crate::telemetry::{AuthFlow, record_problem_result};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionDeviceRecord {
    #[schema(required = true)]
    browser: Option<String>,
    #[schema(required = true)]
    system: Option<String>,
    last_signed_in_at: ApiTime,
    #[schema(required = true)]
    last_used_at: Option<ApiTime>,
    current: bool,
    #[schema(required = true)]
    #[schema(value_type = Option<String>)]
    session: Option<Uuid>,
    #[schema(required = true)]
    method: Option<String>,
    #[schema(required = true)]
    second_step_passed_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EndedCounts {
    browsers: u64,
    cli_sign_ins: u64,
    tokens: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionsEnded {
    ended: EndedCounts,
}

#[utoipa::path(
    get, path = "/v1/me/sessions", operation_id = "list_sessions", params(PageQuery),
    responses(
        (status = 200, body = Page<SessionDeviceRecord>),
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    query: PageQuery,
) -> Result<Response, Response> {
    let binding = CursorBinding {
        list: "sessions".to_owned(),
        caller: caller.account_id.to_string(),
        version: 1,
    };
    let after = session_position(&query, &binding).map_err(IntoResponse::into_response)?;
    let transaction = begin_read(state.database.connection())
        .await
        .map_err(|error| {
            AuthProblem::from(internal_problem(&error, "list sessions")).into_response()
        })?;
    let result = async {
        let repository = SessionRepository::builder()
            .connection(&transaction)
            .build();
        let current = repository
            .by_id(caller.session_id)
            .await?
            .ok_or(SessionError::NotFound)?;
        let cutoff = session_idle_cutoff(
            DateTime::<Utc>::from(state.clock.now()).timestamp_millis(),
            state.settings.browser_idle,
        )?;
        let mut rows = DeviceRepository::builder()
            .connection(&transaction)
            .build()
            .list_recent_page(DevicePage {
                account_id: caller.account_id,
                current: &current.device_hash,
                cutoff,
                after: after.as_ref(),
                limit: u64::from(query.limit()) + 1,
            })
            .await?;
        let more = rows.len() > usize::from(query.limit());
        rows.truncate(usize::from(query.limit()));
        let next = session_next(&rows, &current.device_hash, more).map_err(anyhow::Error::from)?;
        let hashes = rows
            .iter()
            .map(|row| row.device_hash.clone())
            .collect::<Vec<_>>();
        let live = repository
            .live_by_devices(caller.account_id, &hashes, cutoff)
            .await?;
        let items = rows
            .into_iter()
            .map(|row| SessionDeviceRecord::from_device(row, &current, &live))
            .collect();
        Ok::<_, SessionError>(Page::new(items, next.as_ref(), &binding))
    }
    .await
    .map_err(|error| AuthProblem::from(error).into_response())?;
    transaction.commit().await.map_err(|error| {
        AuthProblem::from(internal_problem(&error, "list sessions")).into_response()
    })?;
    Ok((no_store_headers(), Json(result)).into_response())
}

fn session_position(
    query: &PageQuery,
    binding: &CursorBinding,
) -> Result<Option<(bool, DateTime<FixedOffset>, String)>, ProblemResponse> {
    query
        .position(binding)
        .map_err(|_| invalid_cursor())?
        .map(|position| {
            let SortKey::Text(value) = position.sort_key else {
                return Err(invalid_cursor());
            };
            serde_json::from_str(&value).map_err(|_| invalid_cursor())
        })
        .transpose()
}

#[utoipa::path(
    delete, path = "/v1/me/sessions/{session}", operation_id = "delete_session",
    params(("session" = String, Path, description = "Browser session ID, current, or others")),
    responses(
        (status = 200, body = WriteResult<SessionsEnded>),
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "sign_out.only_browser", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn delete(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    Path(session): Path<String>,
    key: Option<IdempotencyKey>,
    headers: HeaderMap,
) -> Result<Response, AuthProblem> {
    delete_named(&state, caller, &session, key, bearer(&headers)).await
}

pub(crate) async fn delete_current(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    key: Option<IdempotencyKey>,
) -> Result<Response, AuthProblem> {
    delete_named(&state, caller, "current", key, None).await
}

async fn delete_named(
    state: &AuthState,
    caller: SignedInAccount,
    session: &str,
    key: Option<IdempotencyKey>,
    credential: Option<Secret<String>>,
) -> Result<Response, AuthProblem> {
    let result = end_named_session(state, caller, session, key, credential).await;
    record_problem_result(AuthFlow::SessionEnd, &result, None);
    result
}

async fn end_named_session(
    state: &AuthState,
    caller: SignedInAccount,
    session: &str,
    key: Option<IdempotencyKey>,
    credential: Option<Secret<String>>,
) -> Result<Response, AuthProblem> {
    let target = match session {
        "others" => None,
        "current" => Some(caller.session_id),
        value => Some(Uuid::parse_str(value).map_err(|_| not_found_problem())?),
    };
    let keyed = key
        .map(|key| {
            build_keyed_write(
                IdempotencyCaller::Account(caller.account_id),
                &json!({"session": session}),
                key,
                RouteCall::builder()
                    .method("DELETE")
                    .route("/v1/me/sessions/{session}")
                    .object_ids(
                        target
                            .into_iter()
                            .chain([caller.account_id])
                            .collect::<Vec<_>>(),
                    )
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "session claim"))?;
    let (browsers, cli_sign_ins, tokens, committed) = end_sessions_keyed(
        state,
        EndSessionInput {
            account_id: caller.account_id,
            current: caller.session_id,
            target,
        },
        keyed.as_ref(),
    )
    .await
    .map_err(AuthProblem::from)?;
    if target.is_none() {
        let ended_at = state.clock.now();
        if committed {
            let kept = state.library.settings().core.write_replay;
            let key = key.unwrap_or_else(|| IdempotencyKey::mint(kept));
            end_platform_sessions(state, credential, caller, key).await;
        }
        wait_for_next_second(state, ended_at).await;
    }
    let body = SessionsEnded {
        ended: EndedCounts {
            browsers,
            cli_sign_ins,
            tokens,
        },
    };
    Ok((no_store_headers(), Json(WriteResult::done(body))).into_response())
}

async fn end_platform_sessions(
    state: &AuthState,
    credential: Option<Secret<String>>,
    caller: SignedInAccount,
    key: IdempotencyKey,
) {
    let account_id = caller.account_id;
    let session = caller.session_id.to_string();
    let store = state.identity.account_store.clone();
    let store_timeout = state.settings.quick_request_timeout;
    // The sessions are already ended, so a dropped request must not cancel the platform call.
    let call = tokio::spawn(async move {
        let call = store.end_other_sessions(credential.as_ref(), &session, key);
        match timeout(store_timeout, call).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => tracing::warn!(%account_id, "account store failed to end other sessions"),
            Err(_) => tracing::warn!(%account_id, "account store timed out ending other sessions"),
        }
    });
    if call.await.is_err() {
        tracing::warn!(%account_id, "ending other sessions at the account store stopped");
    }
}

fn session_next(
    rows: &[device::Model],
    current: &str,
    more: bool,
) -> Result<Option<KeysetPosition>, serde_json::Error> {
    Ok(if more {
        rows.last()
            .map(|row| {
                let key = (
                    row.device_hash == current,
                    row.last_signed_in_at,
                    &row.device_hash,
                );
                serde_json::to_string(&key).map(|key| KeysetPosition {
                    sort_key: SortKey::Text(key),
                    id: Uuid::nil(),
                })
            })
            .transpose()?
    } else {
        None
    })
}

impl SessionDeviceRecord {
    fn from_device(
        row: device::Model,
        current: &session::Model,
        live: &HashMap<String, session::Model>,
    ) -> Self {
        let is_current = row.device_hash == current.device_hash;
        let session = if is_current {
            Some(current)
        } else {
            live.get(&row.device_hash)
        };
        Self {
            browser: row.browser,
            system: row.system,
            last_signed_in_at: ApiTime(row.last_signed_in_at.to_utc()),
            last_used_at: session.map(|session| ApiTime(session.last_used_at.to_utc())),
            current: is_current,
            session: session.map(|session| session.id),
            method: session.map(|session| session.method.clone()),
            second_step_passed_at: session
                .and_then(|session| session.second_step_passed_at)
                .map(|at| ApiTime(at.to_utc())),
        }
    }
}
