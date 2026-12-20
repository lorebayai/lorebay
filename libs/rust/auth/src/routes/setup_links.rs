use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::Tenant;
use lorebay_http::WriteOutcome;
use lorebay_http::{
    ApiTime, CALLER_ACCOUNT_DELETED, IdempotencyError, IdempotencyKey, ProblemResponse,
};
use lorebay_problem::{Problem, ProblemDocument};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{PersonResponse, TENANT_PERSONAL_NAMESPACE, person_response};
use crate::caller::SignedInAccount;
use crate::problem::{
    AuthProblem, PERSON_SETUP_LINK_CHANGED, SETUP_LINK_ENDED, field_problem, internal, not_found,
    person_problem, read_json,
};
use crate::setup_links::{
    Acceptance, Joined, SetupLinkError, SetupLinkView, accept_setup_link, read_by_code,
};
use crate::{AccountStoreError, AuthState, OrgRole, no_store_headers};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct CodeQuery {
    code: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/people",
    operation_id = "add_person",
    description = "Accept a setup link with a browser session bearer token whose audience includes the API base. The route is mounted on both listeners, and browser session tokens are accepted only on the Internal listener. A matching idempotency key replays the recorded status after checking that the person is still active and the caller is still authorized.",
    params(
        ("namespace" = String, Path, description = "The namespace's current slug"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying acceptance of the same setup link in the same namespace as the same account"),
    ),
    request_body(
        content = AcceptRequest,
        description = "Send the setup link ID and the revision returned by the by-code read. An addressed link requires the account's verified address to match. For an addressless link, send its code. If sign-up used the link, only the account it created may accept. Additional fields are rejected.",
    ),
    responses(
        (status = 200, description = "The account was already an active member", body = AcceptResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 201, description = "The person joined or rejoined the namespace", body = AcceptResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, cli_sign_in.ended, or session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))
        ),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, or a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic, including a link outside the namespace, a revision ahead of the stored revision, or a missing or mismatched code or verified address", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "person.setup_link_changed for a stale revision or a concurrent membership change. setup_link.ended for a used or expired link. Also returns person.username_taken, setup_link.not_offered, or tenant.personal_namespace.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed for missing or null setup_link or revision, or malformed idempotency headers. Also returns idempotency.key_expired or idempotency.key_reused.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(super) async fn accept(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    key: Option<IdempotencyKey>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, Response> {
    let Path(namespace) = path.map_err(|_| not_found().into_response())?;
    let acceptance = read_acceptance(request, &state, key)
        .await
        .map_err(IntoResponse::into_response)?;
    let accepted = accept_setup_link(&state, caller.account_id, &namespace, acceptance)
        .await
        .map_err(acceptance_problem)?;
    let status = accepted.joined.status();
    let (person, description) = match accepted.joined {
        Joined::Added(person) => (person, "is in"),
        Joined::AlreadyIn(person) => (person, "is already in"),
    };
    let message = format!("{} {description} {}.", person.name, accepted.org);
    let body = AcceptResponse::builder()
        .outcome(WriteOutcome::Done)
        .person(person_response(person, accepted.role).map_err(IntoResponse::into_response)?)
        .message(message)
        .build();
    Ok((status, no_store_headers(), Json(body)).into_response())
}

#[utoipa::path(
    get,
    path = "/v1/me/setup-links/by-code",
    operation_id = "get_setup_link_by_code",
    description = "Read a setup link before signing in. The response indicates whether the link names an address without revealing that address.",
    security(()),
    params(("code" = String, Query, min_length = 1, description = "The setup link's code")),
    responses(
        (status = 200, body = SetupLinkResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.ended for a used or expired link, or setup_link.not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed on field code when the query cannot be decoded or code is missing or empty", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(super) async fn read(
    State(state): State<AuthState>,
    query: Result<Query<CodeQuery>, QueryRejection>,
) -> Result<Response, ProblemResponse> {
    let code = query
        .ok()
        .and_then(|Query(query)| query.code)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| field_problem("code", "required", "Give the setup link's code."))?;
    let view = read_by_code(&state, &Secret::from(code))
        .await
        .map_err(setup_link_problem)?;
    Ok((no_store_headers(), Json(SetupLinkResponse::from(view))).into_response())
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AcceptRequest {
    #[schema(value_type = Option<String>, format = "uuid", required = true, nullable = false)]
    setup_link: Option<Uuid>,
    code: Option<String>,
    #[schema(required = true, nullable = false)]
    revision: Option<i32>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptResponse {
    /// Always `done`.
    outcome: WriteOutcome,
    person: PersonResponse,
    message: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SetupLinkView)]
struct SetupLinkResponse {
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    revision: i32,
    expires_at: ApiTime,
    names_address: bool,
    tenant: SetupLinkTenantResponse,
    role: SetupLinkRole,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SetupLinkTenant)]
struct SetupLinkTenantResponse {
    id: String,
    name: String,
    slug: String,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[schema(as = OrgRole)]
#[serde(rename_all = "lowercase")]
enum SetupLinkRole {
    Admin,
    Member,
}

impl From<SetupLinkView> for SetupLinkResponse {
    fn from(view: SetupLinkView) -> Self {
        Self::builder()
            .id(view.id)
            .revision(view.revision)
            .expires_at(ApiTime(view.expires_at))
            .names_address(view.names_address)
            .tenant(SetupLinkTenantResponse::from(view.tenant))
            .role(SetupLinkRole::from(view.role))
            .build()
    }
}

impl From<Tenant> for SetupLinkTenantResponse {
    fn from(tenant: Tenant) -> Self {
        Self::builder()
            .id(tenant.id)
            .name(tenant.name)
            .slug(tenant.slug)
            .build()
    }
}

impl From<OrgRole> for SetupLinkRole {
    fn from(role: OrgRole) -> Self {
        match role {
            OrgRole::Admin => Self::Admin,
            OrgRole::Member => Self::Member,
        }
    }
}

async fn read_acceptance(
    request: Request,
    state: &AuthState,
    key: Option<IdempotencyKey>,
) -> Result<Acceptance, ProblemResponse> {
    let request: AcceptRequest = read_json(request, state)
        .await
        .map_err(AuthProblem::into_problem)?;
    let link = request.setup_link.ok_or_else(|| {
        field_problem(
            "setup_link",
            "required",
            "Only a setup link adds a person here.",
        )
    })?;
    let revision = request.revision.ok_or_else(|| {
        field_problem("revision", "required", "Give the revision the page showed.")
    })?;
    Ok(Acceptance::builder()
        .link(link)
        .code(request.code.map(Secret::from))
        .revision(revision)
        .key(key)
        .build())
}

fn acceptance_problem(error: SetupLinkError) -> Response {
    let mut response = setup_link_problem(error).into_response();
    if response.status() == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

fn setup_link_problem(error: SetupLinkError) -> ProblemResponse {
    let code = match error {
        SetupLinkError::AccountDeleted => CALLER_ACCOUNT_DELETED,
        SetupLinkError::Caller(error) => return AuthProblem::from(error).into_problem().into(),
        SetupLinkError::Changed => PERSON_SETUP_LINK_CHANGED,
        SetupLinkError::Ended => SETUP_LINK_ENDED,
        SetupLinkError::Idempotency(IdempotencyError::Database(error)) => {
            return internal(&error, "setup link idempotency");
        }
        SetupLinkError::Idempotency(error) => return error.into(),
        SetupLinkError::Internal(error) => {
            return internal(error.as_ref(), "setup link operation");
        }
        SetupLinkError::InvalidEmail => {
            return field_problem("email", "invalid", error.to_string()).into();
        }
        SetupLinkError::InvalidLifetime => {
            return field_problem("lifetime", "out_of_range", error.to_string()).into();
        }
        SetupLinkError::NotFound => return not_found(),
        SetupLinkError::NotOffered { org } => {
            return Problem::from(AccountStoreError::SetupLinksNotOffered { org }).into();
        }
        SetupLinkError::Person(error) => return person_problem(error),
        SetupLinkError::PersonalNamespace { .. } => TENANT_PERSONAL_NAMESPACE,
    };
    Problem::builder()
        .code(code)
        .detail(error.to_string())
        .build()
        .into()
}
