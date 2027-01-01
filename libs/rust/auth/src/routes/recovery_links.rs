use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use lorebay_database::{DatabaseTimeout, begin_read};
use lorebay_http::{ClientIp, OutcomeResponse, check_idempotency_headers, feature_unsupported};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::{Secret, Surface};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep_until, timeout_at};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::bot_check::verify_bot_check;
use crate::database_accounts::recovery_window;
use crate::domain::account_link::read_recovery_in;
use crate::domain::recovery_proof::recovery_flow;
use crate::domain::session::retry_at;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, empty_field_message, field_problem, read_json};
use crate::rate_limit::{RECOVERY_PREFIX, RateLimitError, check_rate_limit};
use crate::{AuthState, FlowMode, messages, normalized_address};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryLinkRequest {
    email: String,
    #[builder(default = None)]
    #[schema(value_type = Option<String>)]
    bot_check: Option<Secret<String>>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryLinkStateRequest {
    #[schema(value_type = String)]
    code: Secret<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum RecoveryLinkStateResponse {
    Ended,
    Live { email: String, account_id: String },
}

#[utoipa::path(
    post, path = "/v1/me/recovery-links/state", operation_id = "read_recovery_link_state", security(()),
    request_body = RecoveryLinkStateRequest,
    responses(
        (status = 200, description = "Whether the recovery link can still be used, without consuming it.", body = RecoveryLinkStateResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ), extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn state(
    State(state): State<AuthState>,
    request: Request,
) -> Result<Response, AuthProblem> {
    if !state
        .library
        .settings()
        .released
        .contains(Surface("recovery"))
        || recovery_flow(&state) != Some(FlowMode::Run)
    {
        return Err(feature_unsupported("recovery").into());
    }
    let request: RecoveryLinkStateRequest = read_json(request, &state).await?;
    if request.code.expose().trim().is_empty() {
        return Err(field_problem("code", "required", empty_field_message()).into());
    }
    let now = DateTime::<Utc>::from(state.clock.now());
    let tx = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let link = read_recovery_in(&tx, &state.identity.hash_key, &request.code, now).await;
    if link.is_err() {
        let _ = tx.rollback().await;
    } else {
        tx.rollback().await.map_err(anyhow::Error::from)?;
    }
    let response = match link? {
        Some(live) => RecoveryLinkStateResponse::Live {
            email: live.email,
            account_id: live.account_id.to_string(),
        },
        None => RecoveryLinkStateResponse::Ended,
    };
    Ok((no_store_headers(), Json(response)).into_response())
}

#[utoipa::path(
    post, path = "/v1/me/recovery-links", operation_id = "create_recovery_link", security(()),
    params(
        ("Lorebay-Client-Address" = Option<String>, Header, description = "Client IP address forwarded by the web process"),
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7 checked for format without recording an outcome"),
    ),
    request_body = RecoveryLinkRequest,
    responses(
        (status = 200, description = "The request is done, whether or not a confirmed account uses the address.", body = OutcomeResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; bot_check.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ), extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    request: Request,
) -> Result<Response, AuthProblem> {
    if !state
        .library
        .settings()
        .released
        .contains(Surface("recovery"))
        || recovery_flow(&state) != Some(FlowMode::Run)
    {
        return Err(feature_unsupported("recovery").into());
    }
    let headers = request.headers().clone();
    let request: RecoveryLinkRequest = read_json(request, &state).await?;
    verify_bot_check(&state, request.bot_check.as_ref(), Some(address)).await?;
    check_idempotency_headers(&headers, state.library.settings().core.write_replay)?;
    match check_rate_limit(
        state.identity.rate_limits.as_ref(),
        &state.identity.address_limit_key(RECOVERY_PREFIX, address),
        &state.identity.settings.sign_up_window,
    )
    .await
    {
        Ok(()) => {}
        Err(RateLimitError::Exceeded { retry_after }) => {
            return Err(AuthProblem::locked(
                retry_after,
                retry_at(state.clock.as_ref(), retry_after)?,
            ));
        }
        Err(RateLimitError::Unavailable(error)) => return Err(error.into()),
    }
    let email = normalized_address(&request.email).ok_or_else(|| {
        field_problem(
            "email",
            "invalid",
            message!(messages, "auth-validation-failed-email-required"),
        )
    })?;
    let response_window = recovery_window(
        state.database.write_time(),
        state.settings.quick_request_timeout,
    );
    let deadline = Instant::now() + response_window;
    // The write finishes rollback and releases reservations even if the caller disconnects.
    let task = tokio::spawn(async move {
        match state.identity.account_store.clone().database_accounts() {
            Some(database) => database.recover_until(&email, deadline).await,
            None => state.account_store().start_recovery(None, &email).await,
        }
    });
    let outcome = timeout_at(deadline, task).await;
    sleep_until(deadline).await;
    outcome
        .map_err(|_| anyhow::Error::from(DatabaseTimeout))?
        .map_err(anyhow::Error::from)??;
    Ok((no_store_headers(), Json(OutcomeResponse::done())).into_response())
}
