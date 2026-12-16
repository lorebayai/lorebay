use axum::Json;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError, TenantError, TenantInputError, TenantSlug};
use lorebay_http::WriteOutcome;
use lorebay_http::{ApiTime, IdempotencyCaller, IdempotencyKey, RouteCall};
use lorebay_problem::{Problem, ProblemDocument};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Position;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::named_agents::build_keyed_write;
use crate::domain::profile::{ProfileChange, ProfileError, change_profile_keyed, read_profile};
use crate::me::AccountRecord;
use crate::oauth::no_store_headers;
use crate::problem::idempotency_problem;
use crate::problem::{
    AuthProblem, PROFILE_USERNAME_FIXED, field_problem, internal_problem, not_found_problem,
    read_json,
};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptUsernameRequest {
    /// Nonempty username to confirm as the slug of the Personal namespace.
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
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "profile.username_fixed; tenant.slug_taken. tenant.slug_taken includes a suggestion.", body = ProblemDocument, content_type = "application/problem+json"),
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
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: AcceptUsernameRequest = read_json(request, &state).await?;
    let username = request
        .username
        .filter(|username| !username.is_empty())
        .ok_or_else(|| field_problem("username", "required", "Give a username."))?;
    let slug = TenantSlug::try_from(username).map_err(username_input_problem)?;
    let problem = |error| username_problem(error, &state, slug.as_str());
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
    )
    .await
    .map_err(problem)?;

    let (account, username) = read_profile(&state, caller.account_id)
        .await
        .map_err(problem)?;
    let account = AccountRecord::builder()
        .id(account.id.to_string())
        .name(account.name)
        .username(username)
        .username_confirmed(account.username_confirmed_at.is_some())
        .email(account.email)
        .email_change(None)
        .time_zone(account.time_zone)
        .photo(
            account
                .photo_object_id
                .map(|_| "/v1/me/profile/photo".to_owned()),
        )
        .updated_at(ApiTime(account.updated_at.to_utc()))
        .build();
    let body = AcceptUsernameResponse::builder()
        .outcome(WriteOutcome::Done)
        .account(account)
        .build();
    Ok((no_store_headers(), Json(body)).into_response())
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptUsernameResponse {
    outcome: WriteOutcome,
    account: AccountRecord,
}

fn username_input_problem(error: TenantInputError) -> AuthProblem {
    let detail = match error {
        TenantInputError::ReservedSlug => "That username is reserved.".to_owned(),
        error => error.to_string(),
    };
    field_problem("username", "invalid", detail).into()
}

fn username_problem(error: ProfileError, state: &AuthState, username: &str) -> AuthProblem {
    match error {
        ProfileError::Idempotency(error) => idempotency_problem(error),
        ProfileError::AccountDeleted => CallerError::AccountDeleted.into(),
        ProfileError::NotFound => not_found_problem().into(),
        ProfileError::Tenant(TenantError::SlugTaken { suggestion }) => {
            let host = &state.bases.web[Position::BeforeHost..Position::AfterPort];
            AuthProblem::slug_taken(
                format!("{host}/{username} is taken. Try {host}/{suggestion}."),
                suggestion,
            )
        }
        ProfileError::Tenant(TenantError::Input(error)) => username_input_problem(error),
        ProfileError::UsernameFixed => Problem::builder()
            .code(PROFILE_USERNAME_FIXED)
            .detail(error.to_string())
            .build()
            .into(),
        error => internal_problem(&error, "username acceptance").into(),
    }
}
