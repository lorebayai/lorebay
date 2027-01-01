use axum::Json;
use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use lorebay_core::{AccountCall, ActorChannel, TenantSlug, WriteOperation};
use lorebay_http::WriteOutcome;
use lorebay_http::{IdempotencyCaller, IdempotencyKey, RouteCall};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::{SignedInAccount, bearer};
use crate::domain::named_agents::build_keyed_write;
use crate::domain::profile::{ProfileChange, change_profile_keyed, read_profile};
use crate::me::AccountRecord;
use crate::me::profile::{profile_problem, username_input_problem, with_username_suggestion};
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, internal_problem, read_json};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptUsernameRequest {
    /// Nonempty username to confirm as the slug of the person's own org.
    #[schema(required = true, nullable = false, min_length = 1)]
    username: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/me/username/accept",
    operation_id = "accept_username",
    request_body = AcceptUsernameRequest,
    responses(
        (status = 200, body = AcceptUsernameResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "profile.username_fixed; tenant.slug_limit; tenant.slug_taken. tenant.slug_taken includes a suggestion.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn accept(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    key: Option<IdempotencyKey>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: AcceptUsernameRequest = read_json(request, &state).await?;
    let username = request
        .username
        .filter(|username| !username.is_empty())
        .ok_or_else(|| {
            field_problem(
                "username",
                "required",
                message!(messages, "auth-validation-failed-username-required"),
            )
        })?;
    let slug = parse_username(&state, username).await?;
    let problem = |error| profile_problem(error, &state, slug.as_str());
    let keyed = key
        .map(|key| {
            build_keyed_write(
                IdempotencyCaller::Account(caller.account_id),
                &serde_json::json!({"username": slug.as_str()}),
                key,
                RouteCall::builder()
                    .method("POST")
                    .route("/v1/me/username/accept")
                    .object_ids([caller.account_id])
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "username claim"))?;
    change_profile_keyed(
        &state,
        caller.account_id,
        ProfileChange::builder()
            .username(Some(slug.clone()))
            .confirm_username(true)
            .build(),
        keyed.as_ref(),
        Some(AccountCall {
            account_id: caller.account_id,
            operation: WriteOperation::ChangeProfile.into(),
            channel: ActorChannel::Web,
        }),
    )
    .await
    .map_err(problem)?;

    let profile = read_profile(&state, caller.account_id)
        .await
        .map_err(problem)?;
    let account = AccountRecord::read(&state, bearer(&headers), profile).await;
    let body = AcceptUsernameResponse::builder()
        .outcome(WriteOutcome::Done)
        .account(account)
        .build();
    Ok((no_store_headers(), Json(body)).into_response())
}

async fn parse_username(state: &AuthState, username: String) -> Result<TenantSlug, AuthProblem> {
    match TenantSlug::try_from(username.clone()) {
        Ok(slug) => Ok(slug),
        Err(error) => {
            let problem = username_input_problem(error);
            Err(with_username_suggestion(state, &username, None, problem).await)
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptUsernameResponse {
    outcome: WriteOutcome,
    account: AccountRecord,
}
