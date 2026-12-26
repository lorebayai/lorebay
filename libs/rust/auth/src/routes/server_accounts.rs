use axum::{
    Json,
    extract::{Path, State, rejection::PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use lorebay_http::{ApiTime, IdempotencyKey, WriteOutcome};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{Problem, ProblemDocument};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::setup_links::setup_link_problem;
use crate::account_store::SETUP_LINK_NOT_OFFERED;
use crate::domain::caller::VerifiedCaller;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, SETUP_LINK_ADMIN_ONLY, SETUP_LINK_PERSON_ONLY, field_problem, idempotency_problem,
    internal, not_found_problem, tenant_problem,
};
use crate::setup_links::{AccountLinkError, ResetAccount, reset_account_by_link};
use crate::{AuthState, messages};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkedAccount {
    #[schema(value_type = String)]
    id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    person_id: Option<Uuid>,
    username: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountSetupLink {
    username: String,
    /// The address that sets the new password, shown only in this answer.
    url: String,
    #[schema(value_type = String)]
    expires_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountSetupLinkResponse {
    outcome: WriteOutcome,
    /// What the reset ended.
    message: String,
    account: LinkedAccount,
    #[serde(skip_serializing_if = "Option::is_none")]
    setup_link: Option<AccountSetupLink>,
    /// What to do with the link.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
    /// Why a repeated request has no link.
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/server/accounts/{account}/setup-links",
    operation_id = "create_setup_link",
    params(
        ("account" = String, Path, description = "The account's username or ID, or a person ID of the server's org"),
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7. Required when the fresh-sign-in window is zero. Supply the key on the first CLI request and reuse it after confirming in the browser."),
    ),
    responses(
        (status = 201, body = AccountSetupLinkResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "setup_link.admin_only; setup_link.person_only; session.fresh_sign_in_required; session.provider_sign_in_required; session.second_step_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn create_setup_link(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    key: Option<IdempotencyKey>,
) -> Result<Response, AuthProblem> {
    let Path(named) = path.map_err(|_| not_found_problem())?;
    let reset = reset_account_by_link(&state, &caller, &named, key)
        .await
        .map_err(problem)?;
    let response = response(reset);
    Ok((StatusCode::CREATED, no_store_headers(), Json(response)).into_response())
}

fn response(reset: ResetAccount) -> AccountSetupLinkResponse {
    let name = || MessageValue::Text(reset.name.clone());
    let next = if reset.own {
        message!(messages, "setup-link-own-next-cli")
    } else {
        message!(messages, "setup-link-pass-on", name = name())
    };
    let username = MessageValue::Text(reset.username.clone());
    let notice = message!(messages, "setup-link-not-shown-again", username = username);
    let link = reset.link.map(|link| {
        AccountSetupLink::builder()
            .username(reset.username.clone())
            .url(link.url.expose().clone())
            .expires_at(ApiTime(link.expires_at))
            .build()
    });
    AccountSetupLinkResponse::builder()
        .outcome(WriteOutcome::Done)
        .message(message!(messages, "setup-link-account-reset", name = name()).english())
        .next(link.is_some().then(|| next.english()))
        .notice(link.is_none().then(|| notice.english()))
        .setup_link(link)
        .account(
            LinkedAccount::builder()
                .id(reset.id)
                .person_id(reset.person_id)
                .username(reset.username.clone())
                .name(reset.name.clone())
                .build(),
        )
        .build()
}

fn problem(error: AccountLinkError) -> AuthProblem {
    match error {
        AccountLinkError::Access(error) => error.into(),
        AccountLinkError::AdminOnly { name } => Problem::builder()
            .code(SETUP_LINK_ADMIN_ONLY)
            .detail(message!(
                messages,
                "setup-link-admin-only",
                name = MessageValue::Text(name)
            ))
            .build()
            .into(),
        AccountLinkError::CliOnly => Problem::builder()
            .code(SETUP_LINK_PERSON_ONLY)
            .detail(message!(messages, "setup-link-cli-only"))
            .build()
            .into(),
        AccountLinkError::Caller(error) => error.into(),
        AccountLinkError::Database(error) => internal(&error, "account setup link").into(),
        AccountLinkError::Idempotency(error) => idempotency_problem(error),
        AccountLinkError::Internal(error) => internal(error.as_ref(), "account setup link").into(),
        AccountLinkError::Link(error) => setup_link_problem(error).into(),
        AccountLinkError::MissingKey => field_problem(
            "Idempotency-Key",
            "required",
            message!(messages, "auth-validation-failed-idempotency-key"),
        )
        .into(),
        AccountLinkError::NoServerOrg => Problem::builder()
            .code(SETUP_LINK_NOT_OFFERED)
            .detail(message!(messages, "setup-link-not-offered-server"))
            .build()
            .into(),
        AccountLinkError::NotOffered { org, provider } => Problem::builder()
            .code(SETUP_LINK_NOT_OFFERED)
            .detail(match provider {
                Some(provider) => message!(
                    messages,
                    "setup-link-not-offered-provider",
                    org = MessageValue::Text(org),
                    provider = MessageValue::Text(provider)
                ),
                None => message!(
                    messages,
                    "setup-link-not-offered-store",
                    org = MessageValue::Text(org)
                ),
            })
            .build()
            .into(),
        AccountLinkError::NotFound => not_found_problem().into(),
        AccountLinkError::PersonOnly { sponsor } => Problem::builder()
            .code(SETUP_LINK_PERSON_ONLY)
            .detail(message!(
                messages,
                "setup-link-person-only",
                sponsor = MessageValue::Text(sponsor)
            ))
            .build()
            .into(),
        AccountLinkError::Tenant(error) => tenant_problem(error).into(),
    }
}
