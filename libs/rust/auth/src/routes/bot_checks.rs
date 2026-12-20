use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::{ClientIp, OutcomeResponse};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::Deserialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::bot_check::verify_bot_check;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, read_json};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifyBotCheckRequest {
    #[builder(default = None)]
    #[schema(value_type = Option<String>)]
    bot_check: Option<Secret<String>>,
}

#[utoipa::path(
    post,
    path = "/v1/me/bot-checks",
    operation_id = "verify_bot_check",
    security(()),
    params(
        ("Lorebay-Client-Address" = Option<String>, Header, description = "Client IP address forwarded by the web process"),
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7 checked for format without recording an outcome"),
    ),
    request_body = VerifyBotCheckRequest,
    responses(
        (status = 200, body = OutcomeResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "bot_check.failed; validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn verify(
    State(state): State<AuthState>,
    client_ip: Option<Extension<ClientIp>>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: VerifyBotCheckRequest = read_json(request, &state).await?;
    verify_bot_check(
        &state,
        request.bot_check.as_ref(),
        client_ip.map(|Extension(ClientIp(ip))| ip),
    )
    .await?;
    Ok((no_store_headers(), Json(OutcomeResponse::done())).into_response())
}
