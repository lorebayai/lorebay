use axum::Json;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use lorebay_http::{ApiTime, feature_unsupported};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, internal_problem};
use crate::{LinkedIdentity, WaysToSignIn};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkedIdentityResponse {
    id: String,
    provider: String,
    address: String,
    linked_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordWayResponse {
    #[schema(required = true)]
    set_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaysToSignInResponse {
    #[schema(required = true)]
    password: Option<PasswordWayResponse>,
    identities: Vec<LinkedIdentityResponse>,
}

#[utoipa::path(
    get, path = "/v1/me/identities", operation_id = "list_identities",
    responses(
        (status = 200, body = WaysToSignInResponse),
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: SignedInAccount,
) -> Result<Response, AuthProblem> {
    let account_id = caller.account_id.to_string();
    let ways = state
        .identity
        .account_store
        .ways_to_sign_in(&account_id)
        .await
        .map_err(|error| internal_problem(&error, "list identities"))?;
    Ok((no_store_headers(), Json(WaysToSignInResponse::from(ways))).into_response())
}

#[utoipa::path(
    post, path = "/v1/me/identities", operation_id = "add_identity",
    responses(
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
// TODO(#1212): link identities where the server runs social sign-in.
pub(crate) async fn add(_caller: SignedInAccount) -> AuthProblem {
    feature_unsupported("social_sign_in").into()
}

#[utoipa::path(
    delete, path = "/v1/me/identities/{identity}", operation_id = "remove_identity",
    params(("identity" = String, Path, description = "Linked identity ID")),
    responses(
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
// TODO(#1212): unlink identities where the server runs social sign-in.
pub(crate) async fn remove(_caller: SignedInAccount, Path(_identity): Path<String>) -> AuthProblem {
    feature_unsupported("social_sign_in").into()
}

impl From<WaysToSignIn> for WaysToSignInResponse {
    fn from(ways: WaysToSignIn) -> Self {
        Self::builder()
            .password(ways.password.map(|password| {
                PasswordWayResponse::builder()
                    .set_at(password.set_at.map(ApiTime))
                    .build()
            }))
            .identities(
                ways.identities
                    .into_iter()
                    .map(LinkedIdentityResponse::from)
                    .collect::<Vec<_>>(),
            )
            .build()
    }
}

impl From<LinkedIdentity> for LinkedIdentityResponse {
    fn from(identity: LinkedIdentity) -> Self {
        Self::builder()
            .id(identity.id)
            .provider(identity.provider)
            .address(identity.address)
            .linked_at(ApiTime(identity.linked_at))
            .build()
    }
}
