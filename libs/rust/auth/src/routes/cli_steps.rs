use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::ClientIp;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::device_sign_in::device_problem;
use crate::AuthState;
use crate::caller::CliStepAccount;
use crate::domain::cli_step::{StepState, poll_step, start_step};
use crate::domain::device_sign_in::verification_uris;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, not_found_problem, read_json};

#[utoipa::path(
    post,
    path = "/v1/me/cli-steps",
    operation_id = "start_cli_step",
    description = "Start confirmation of a refused command under its own CLI bearer.",
    request_body = StepRequest,
    responses(
        (status = 200, description = "Browser confirmation code and polling interval", body = StepResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized or cli_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an unavailable challenge", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn start(
    State(state): State<AuthState>,
    CliStepAccount(caller): CliStepAccount,
    Extension(ClientIp(address)): Extension<ClientIp>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let input: StepRequest = read_json(request, &state).await?;
    let step = start_step(&state, &caller, address, input.challenge)
        .await
        .map_err(|error| device_problem(state.clock.as_ref(), error))?;
    let (verification_uri, verification_uri_complete) = verification_uris(&state, &step.user_code);
    let body = StepResponse::builder()
        .id(step.id.to_string())
        .user_code(step.user_code)
        .verification_uri(verification_uri)
        .verification_uri_complete(verification_uri_complete)
        .interval(step.interval)
        .expires_in(step.expires_in)
        .build();
    Ok((no_store_headers(), Json(body)).into_response())
}

/// Polls an expired step as `lapsed` until cleanup removes it, then returns 404.
#[utoipa::path(
    get,
    path = "/v1/me/cli-steps/{id}",
    operation_id = "poll_cli_step",
    description = "Read the decision under the originating CLI bearer. The first confirmed poll authorizes the command; subsequent polls answer the recorded state. An expired step answers lapsed until cleanup removes it, then answers 404.",
    params(("id" = String, Path, description = "The CLI step ID (UUID)")),
    responses(
        (status = 200, description = "CLI step state", body = PollResponse),
        (status = 401, description = "auth.unauthorized or cli_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an unavailable step", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn poll(
    State(state): State<AuthState>,
    CliStepAccount(caller): CliStepAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, AuthProblem> {
    let Path(id) = path.map_err(|_| not_found_problem())?;
    let step = poll_step(&state, &caller, id).await?;
    Ok((
        no_store_headers(),
        Json(PollResponse::builder().state(step).build()),
    )
        .into_response())
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StepRequest {
    #[schema(value_type = String)]
    challenge: Secret<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StepResponse {
    id: String,
    #[schema(value_type = String)]
    user_code: Secret<String>,
    verification_uri: String,
    #[schema(value_type = String)]
    verification_uri_complete: Secret<String>,
    interval: u64,
    expires_in: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PollResponse {
    state: StepState,
}
