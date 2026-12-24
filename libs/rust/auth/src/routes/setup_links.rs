use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, OriginalUri, Path, Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use lorebay_core::{SetupLinkSpace, SpaceRole, SpaceVisibility, Tenant, tenants_by_id};
use lorebay_database::begin_read;
use lorebay_http::WriteOutcome;
use lorebay_http::{
    ApiTime, CALLER_ACCOUNT_DELETED, IdempotencyError, IdempotencyKey, ProblemResponse,
    RouteLimits, feature_unsupported, malformed, method_not_allowed as method_problem,
    with_request_limits,
};
use lorebay_problem::{Problem, ProblemDocument};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{PersonResponse, TENANT_PERSONAL_NAMESPACE, person_response};
use crate::caller::SignedInAccount;
use crate::domain::session::retry_at;
use crate::problem::{
    AuthProblem, PERSON_SETUP_LINK_CHANGED, SETUP_LINK_ENDED, field_problem, internal, not_found,
    person_problem, read_json,
};
use crate::rate_limit::RateLimitError;
use crate::setup_links::{
    Acceptance, ConfirmLinkError, Joined, SetupLinkAcceptanceMode, SetupLinkError, SetupLinkView,
    accept_setup_link, create_confirm_link as issue_confirm, read_by_code,
};
use crate::{AccountFeature, AccountStoreError, AuthState, OrgRole, no_store_headers};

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
        description = "Send the setup link ID and the revision returned by the by-code read. An addressed link accepts a matching verified address without a code, or a confirm code issued to this account. For an addressless link, send its code. If sign-up used the link, only the account it created may accept. Additional fields are rejected.",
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
        (status = 404, description = "not_found.generic, including a link outside the namespace, a revision ahead of the stored revision, or a missing or mismatched code or verified address. An unknown, expired, used or unbound confirm code, or one for an ended setup link, also returns this answer.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "person.setup_link_changed for a stale revision or a concurrent membership change. setup_link.ended for a used or expired link accepted by its own code or by ID. Also returns person.username_taken, setup_link.not_offered, or tenant.personal_namespace.", body = ProblemDocument, content_type = "application/problem+json"),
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
    let spaces: Vec<_> = accepted
        .spaces
        .into_iter()
        .map(SetupLinkSpaceResponse::from)
        .collect();
    let (person, description) = match accepted.joined {
        Joined::Added(person) => (person, "is in"),
        Joined::AlreadyIn(person) => (person, "is already in"),
    };
    let message = format!("{} {description} {}.", person.name, accepted.org);
    let body = AcceptResponse::builder()
        .outcome(WriteOutcome::Done)
        .person(person_response(person, accepted.role).map_err(IntoResponse::into_response)?)
        .message(message)
        .spaces(spaces)
        .build();
    Ok((status, no_store_headers(), Json(body)).into_response())
}

#[utoipa::path(
    get,
    path = "/v1/me/setup-links/by-code",
    operation_id = "get_setup_link_by_code",
    description = "Read a setup link by its original code or by a confirm code issued to the signed-in account. The response indicates whether the link names an address without revealing that address.",
    security((), ("bearer" = [])),
    params(("code" = String, Query, min_length = 1, description = "The setup link's own code or an emailed confirm code")),
    responses(
        (status = 200, body = SetupLinkResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 401, description = "A supplied browser credential could not be verified.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A Host refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, a refusal of the supplied browser credential, or a Host refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic, including any confirm code unavailable to the signed-in account", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.ended for a used or expired link, setup_link.not_offered, or a Host refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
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
    request: Request,
) -> Result<Response, Response> {
    let (mut parts, _) = request.into_parts();
    let account = if parts.headers.contains_key(header::AUTHORIZATION) {
        Some(
            SignedInAccount::from_request_parts(&mut parts, &state)
                .await
                .map_err(IntoResponse::into_response)?
                .account_id,
        )
    } else {
        None
    };
    let code = query
        .ok()
        .and_then(|Query(query)| query.code)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| {
            ProblemResponse::from(field_problem(
                "code",
                "required",
                "Give the setup link's code.",
            ))
            .into_response()
        })?;
    let (view, acceptance) = read_by_code(&state, &Secret::from(code), account)
        .await
        .map_err(acceptance_problem)?;
    Ok((
        no_store_headers(),
        Json(SetupLinkResponse::new(view, acceptance)),
    )
        .into_response())
}

pub(super) async fn confirm_link_gate(
    State(state): State<AuthState>,
    request: Request,
    next: Next,
) -> Response {
    if state.confirm_link_email.0 {
        return next.run(request).await;
    }
    let (mut parts, _) = request.into_parts();
    if parts.headers.contains_key(header::AUTHORIZATION)
        && let Err(error) = SignedInAccount::from_request_parts(&mut parts, &state).await
    {
        return error.into_response();
    }
    ProblemResponse::from(feature_unsupported("email")).into_response()
}

pub(super) async fn method_not_allowed(
    method: Method,
    OriginalUri(uri): OriginalUri,
) -> ProblemResponse {
    method_problem(uri.path(), &method).into()
}

#[utoipa::path(
    post,
    path = "/v1/me/setup-links/{link}/confirm-links",
    operation_id = "create_confirm_link",
    description = "Request a link by email that the signed-in account can use once, within 24 hours and while the addressed setup link lives. The answer is the same when no email is due.",
    params(
        ("link" = String, Path, description = "The setup link's ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same request"),
    ),
    request_body(content = Option<ConfirmLinkRequest>, description = "Omit the body or send an empty JSON object."),
    responses(
        (status = 200, body = ConfirmLinkResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "The browser credential is missing or could not be verified.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A Host refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, or a refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an invalid link ID", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout when the body stalls or takes too long to arrive", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.not_offered or a Host refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed for malformed idempotency headers, or idempotency.key_expired or idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = String, description = "Seconds to wait"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported when sign-in or activity email is unavailable", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(super) async fn create_confirm_link(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    key: Option<IdempotencyKey>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, Response> {
    let link = path
        .ok()
        .and_then(|Path(id)| Uuid::parse_str(&id).ok())
        .ok_or_else(|| not_found().into_response())?;
    if !state
        .account_store()
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(setup_link_problem(SetupLinkError::NotOffered {
            org: setup_link_org(&state).await.map_err(acceptance_problem)?,
        })
        .into_response());
    }
    let response = with_request_limits(&RouteLimits::builder().build(), request, async |request| {
        if let Err(error) = read_confirm_request(request, &state).await {
            return error.into_response();
        }
        if let Err(error) = issue_confirm(&state, caller.account_id, link, key).await {
            return confirm_problem(&state, error);
        }
        let body = ConfirmLinkResponse::builder()
            .outcome(WriteOutcome::Done)
            .build();
        (no_store_headers(), Json(body)).into_response()
    })
    .await;
    Ok(response)
}

async fn setup_link_org(state: &AuthState) -> Result<String, SetupLinkError> {
    let Some(org) = state.org_tenant.get() else {
        return Ok("This server".into());
    };
    let tx = begin_read(state.database.connection()).await?;
    let tenants = tenants_by_id(&tx, &[org.to_owned()])
        .await
        .map_err(anyhow::Error::from)?;
    tx.commit().await?;
    Ok(tenants
        .get(org)
        .map_or_else(|| "This server".into(), |tenant| tenant.name.clone()))
}

async fn read_confirm_request(request: Request, state: &AuthState) -> Result<(), AuthProblem> {
    let (parts, body) = request.into_parts();
    let bytes = Bytes::from_request(Request::new(body), state)
        .await
        .map_err(|_| AuthProblem::from(malformed()))?;
    if !bytes.is_empty() {
        let body: Map<String, Value> =
            read_json(Request::from_parts(parts, Body::from(bytes)), state).await?;
        if !body.is_empty() {
            return Err(malformed().into());
        }
    }
    Ok(())
}

fn confirm_problem(state: &AuthState, error: ConfirmLinkError) -> Response {
    match error {
        ConfirmLinkError::Setup(error) => acceptance_problem(error),
        ConfirmLinkError::RateLimit(RateLimitError::Exceeded { retry_after }) => {
            match retry_at(state.clock.as_ref(), retry_after) {
                Ok(at) => AuthProblem::locked(retry_after, at).into_response(),
                Err(error) => internal(error.as_ref(), "confirm link retry").into_response(),
            }
        }
        ConfirmLinkError::RateLimit(RateLimitError::Unavailable(error)) => {
            internal(error.as_ref(), "confirm link rate limit").into_response()
        }
    }
}

#[derive(Clone, Debug, ToSchema)]
struct ConfirmLinkRequest {}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ConfirmLinkResponse {
    /// Always `done`.
    outcome: WriteOutcome,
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
    /// The link's spaces the person is now in; omitted when there are none.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spaces: Vec<SetupLinkSpaceResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SetupLinkSpace)]
struct SetupLinkSpaceResponse {
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    slug: String,
    name: String,
    visibility: Option<SpaceVisibility>,
    #[schema(value_type = String)]
    role: SpaceRole,
    /// Who offered it, while they are in the organization.
    #[serde(skip_serializing_if = "Option::is_none")]
    given_by: Option<SetupLinkGiverResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SetupLinkGiver)]
struct SetupLinkGiverResponse {
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    name: String,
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
    /// The spaces accepting would add, on a confirm link's code only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spaces: Vec<SetupLinkSpaceResponse>,
    /// Omitted for signed-out callers.
    #[serde(skip_serializing_if = "Option::is_none")]
    acceptance: Option<SetupLinkAcceptanceMode>,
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

impl SetupLinkResponse {
    fn new(view: SetupLinkView, acceptance: Option<SetupLinkAcceptanceMode>) -> Self {
        Self::builder()
            .id(view.id)
            .revision(view.revision)
            .expires_at(ApiTime(view.expires_at))
            .names_address(view.names_address)
            .tenant(SetupLinkTenantResponse::from(view.tenant))
            .role(SetupLinkRole::from(view.role))
            .spaces(
                view.spaces
                    .into_iter()
                    .map(SetupLinkSpaceResponse::from)
                    .collect::<Vec<_>>(),
            )
            .acceptance(acceptance)
            .build()
    }
}

impl From<SetupLinkSpace> for SetupLinkSpaceResponse {
    fn from(space: SetupLinkSpace) -> Self {
        Self::builder()
            .id(space.id)
            .slug(space.slug)
            .name(space.name)
            .visibility(space.visibility)
            .role(space.role)
            .given_by(space.given_by.map(|giver| {
                SetupLinkGiverResponse::builder()
                    .id(giver.id)
                    .name(giver.name)
                    .build()
            }))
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
        SetupLinkError::InvalidSpaces => {
            return field_problem("spaces", "invalid", error.to_string()).into();
        }
        SetupLinkError::NotFound => return not_found(),
        SetupLinkError::NotOffered { org } => {
            return Problem::from(AccountStoreError::SetupLinksNotOffered { org }).into();
        }
        SetupLinkError::Person(error) => return person_problem(error),
        SetupLinkError::PersonalNamespace { .. } => TENANT_PERSONAL_NAMESPACE,
        SetupLinkError::TooManySpaces { .. } => {
            return field_problem("spaces", "out_of_range", error.to_string()).into();
        }
    };
    Problem::builder()
        .code(code)
        .detail(error.to_string())
        .build()
        .into()
}
