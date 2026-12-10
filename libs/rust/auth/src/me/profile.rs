use std::slice::from_ref;

use axum::Json;
use axum::extract::State;
use lorebay_core::tenants_by_id;
use lorebay_database::begin_read;
use lorebay_http::ApiTime;
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::domain::stored::stored_id;
use crate::problem::{AuthProblem, internal_problem};
use crate::repository::account::AccountRepository;
use crate::{AuthState, VerifiedCaller};

/// An account's profile, with its Personal namespace slug as the username.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRecord {
    id: String,
    name: String,
    username: String,
    username_confirmed: bool,
    #[schema(required = true)]
    email: Option<String>,
    /// Always null.
    #[schema(required = true)]
    email_change: Option<Value>,
    time_zone: String,
    #[schema(required = true)]
    photo: Option<String>,
    updated_at: ApiTime,
}

#[utoipa::path(
    get,
    path = "/v1/me/profile",
    operation_id = "get_profile",
    responses(
        (status = 200, body = AccountRecord),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
) -> Result<Json<AccountRecord>, AuthProblem> {
    caller.person()?;
    let id = stored_id(caller.account_id()).ok_or_else(AuthProblem::unauthorized)?;
    // One snapshot prevents a concurrent rename from pairing the new name with the old username.
    let transaction = begin_read(state.database.connection())
        .await
        .map_err(|error| internal_problem(&error, "profile read"))?;
    let account = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .by_id(id)
        .await
        .map_err(|error| internal_problem(&error, "profile read"))?
        .ok_or_else(AuthProblem::unauthorized)?;
    let personal_id = account.namespace_tenant_id.to_string();
    let personal = tenants_by_id(&transaction, from_ref(&personal_id))
        .await
        .map_err(AuthProblem::from)?
        .remove(&personal_id)
        .ok_or_else(|| {
            let error = anyhow::anyhow!("missing personal namespace for account {id}");
            internal_problem(error.as_ref(), "profile read")
        })?;
    transaction
        .commit()
        .await
        .map_err(|error| internal_problem(&error, "profile read"))?;
    Ok(Json(
        AccountRecord::builder()
            .id(account.id.to_string())
            .name(account.name)
            .username(personal.slug)
            .username_confirmed(account.username_confirmed_at.is_some())
            .email(account.email)
            // No store holds a pending email change.
            .email_change(None)
            .time_zone(account.time_zone)
            // Profile photos have no read route.
            .photo(None)
            .updated_at(ApiTime(account.updated_at.to_utc()))
            .build(),
    ))
}
