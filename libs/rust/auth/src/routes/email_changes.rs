use axum::Json;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use lorebay_http::{OutcomeResponse, check_idempotency_headers, feature_unsupported};
use lorebay_problem::ProblemDocument;
use lorebay_types::{Secret, Surface};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::domain::email_change_confirm;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, read_json};
use crate::{AccountFlow, AuthState, FlowMode};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfirmEmailChangeRequest {
    #[schema(value_type = String)]
    code: Secret<String>,
}

#[utoipa::path(
    post, path = "/v1/me/email-changes/confirm", operation_id = "confirm_email_change", security(()),
    params(
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7 checked for format without recording an outcome"),
    ),
    request_body = ConfirmEmailChangeRequest,
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ), extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn confirm(
    State(state): State<AuthState>,
    request: Request,
) -> Result<Response, AuthProblem> {
    if !state
        .library
        .settings()
        .released
        .contains(Surface("profile"))
        || state.identity.database_accounts.is_none()
        || state.account_store().flow_mode(AccountFlow::EmailChange) != Some(FlowMode::Run)
    {
        return Err(feature_unsupported("email_change").into());
    }
    check_idempotency_headers(
        request.headers(),
        state.library.settings().core.write_replay,
    )?;
    let input: ConfirmEmailChangeRequest = read_json(request, &state).await?;
    email_change_confirm::confirm(&state, &input.code).await?;
    Ok((no_store_headers(), Json(OutcomeResponse::done())).into_response())
}
