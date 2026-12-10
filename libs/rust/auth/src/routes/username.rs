use axum::Json;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError, TenantError, TenantInputError, TenantSlug};
use lorebay_http::ApiTime;
use lorebay_problem::Problem;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Position;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::profile::{ProfileChange, ProfileError, change_profile, read_profile};
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, PROFILE_USERNAME_FIXED, field_problem, internal_problem, not_found_problem,
    read_json,
};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptUsernameRequest {
    username: Option<String>,
}

/// An account's profile, with its Personal namespace slug as the username.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRecord {
    id: String,
    name: String,
    username: String,
    username_confirmed: bool,
    email: Option<String>,
    email_change: Option<Value>,
    time_zone: String,
    photo: Option<String>,
    updated_at: ApiTime,
}

pub(crate) async fn accept(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: AcceptUsernameRequest = read_json(request, &state).await?;
    let username = request
        .username
        .filter(|username| !username.is_empty())
        .ok_or_else(|| field_problem("username", "required", "Give a username."))?;
    let slug = TenantSlug::try_from(username).map_err(username_input_problem)?;
    let problem = |error| username_problem(error, &state, slug.as_str());
    change_profile(
        &state,
        caller.account_id,
        ProfileChange::builder()
            .username(Some(slug.clone()))
            .confirm_username(true)
            .build(),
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
        .outcome("done")
        .account(account)
        .build();
    Ok((no_store_headers(), Json(body)).into_response())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptUsernameResponse {
    outcome: &'static str,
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
