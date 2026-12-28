use std::collections::BTreeSet;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{
    DefaultBodyLimit, FromRequest, FromRequestParts, OriginalUri, Path, Query, Request, State,
};
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallerError, PersonError, SetupLinkSpace, SpaceRole, SpaceVisibility, Tenant, TenantSlug,
    tenants_by_id,
};
use lorebay_database::begin_read;
use lorebay_http::WriteOutcome;
use lorebay_http::{
    ApiTime, HttpLimits, IdempotencyError, IdempotencyKey, ProblemResponse, RouteLimits,
    feature_unsupported, malformed, method_not_allowed as method_problem, payload_too_large,
    validation_failed, with_request_limits,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::{
    PERSON_USERS_FILE, PersonResponse, TENANT_PERSONAL_NAMESPACE, invalid_field, person_response,
};
use crate::caller::{SignedInAccount, verified_account};
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_add::{
    AmbiguousPersonChoice, PersonAddError, PersonAddInput, PersonSetupLink, add_person_direct,
};
use crate::domain::profile::validate_name;
use crate::domain::session::retry_at;
use crate::me::profile::username_input_problem;
use crate::problem::{
    ACCESS_ROLE_NOT_ALLOWED, AuthProblem, PERSON_SETUP_LINK_CHANGED, PERSON_USERNAME_REQUIRED,
    SETUP_LINK_ENDED, TENANT_SLUG_TAKEN, account_deleted, account_stopped, ambiguous_name_message,
    field_problem, internal, name_too_long_message, not_found, person_name_message, person_only,
    person_problem, read_json, refused, setup_links_only_message,
};
use crate::rate_limit::RateLimitError;
use crate::setup_links::{
    Acceptance, ConfirmLinkError, Joined, SetupLinkAcceptanceMode, SetupLinkError, SetupLinkView,
    accept_setup_link, create_confirm_link as issue_confirm, read_by_code,
};
use crate::{
    AccountFeature, AccountStoreError, AuthState, OrgRole, SETUP_LINK_NOT_OFFERED, messages,
    no_store_headers,
};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct CodeQuery {
    code: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/people",
    operation_id = "add_person",
    description = "Add a person to an org directly as an org admin (with a browser session on the Internal listener or a CLI sign-in on either listener), or accept a setup link with a browser session bearer token on the Internal listener. A CLI sign-in's add that makes an account, or brings back a stopped former member whose account was never signed in to and has no password or linked sign-in, also answers a setup link, once. A matching idempotency key replays the recorded status after checking that the person is still active and the caller is still authorized.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same request in the same namespace as the same account"),
    ),
    request_body(
        content = AddPersonBody,
        description = "Send either a direct add (`name`, optionally `id` or `username`, without `setup_link`), or a setup link acceptance (`setup_link` and `revision`, with optional `code` and `spaces`). Additional fields are rejected.",
    ),
    responses(
        (status = 200, description = "The person was already an active member", body = AcceptResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 201, description = "The person joined or rejoined the namespace", body = AcceptResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, cli_sign_in.ended, or session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))
        ),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed, caller.browser_only, caller.person_only, or a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic, including an unknown namespace or person, a link outside the namespace, a revision ahead of the stored revision, a missing or mismatched code or verified address, or a chosen space that is not one of the org's Open spaces. An unknown, expired, used or unbound confirm code, or one for an ended setup link, also returns this answer.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "person.setup_link_changed, setup_link.ended, person.username_taken, person.users_file, setup_link.not_offered, tenant.personal_namespace, or tenant.slug_taken.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (including missing or invalid fields, ambiguous name choices, or malformed idempotency headers), person.username_required, idempotency.key_expired, or idempotency.key_reused.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(super) async fn accept(
    State(state): State<AuthState>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, Response> {
    let (mut parts, body) = request.into_parts();
    let (account_id, session_id, method, _) = verified_account(&state, &parts)
        .await
        .map_err(IntoResponse::into_response)?;
    let key = Option::<IdempotencyKey>::from_request_parts(&mut parts, &state)
        .await
        .map_err(IntoResponse::into_response)?;
    let Path(namespace) = path.map_err(|_| not_found().into_response())?;
    let mut limited = Request::new(body);
    let limit = HttpLimits::of(&parts.extensions).body_limit;
    DefaultBodyLimit::max(limit).apply(&mut limited);
    let body_bytes = Bytes::from_request(limited, &state).await;
    if let Ok(bytes) = &body_bytes
        && is_json_content_type(&parts.headers)
        && is_caller_add_body(bytes)
    {
        return handle_direct_add(&state, &mut parts, &namespace, bytes, key).await;
    }
    let caller = SignedInAccount::from_verified(&state, account_id, session_id, &method)
        .map_err(IntoResponse::into_response)?;
    let bytes = body_bytes.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            AuthProblem::from(payload_too_large(limit)).into_response()
        } else {
            AuthProblem::from(malformed()).into_response()
        }
    })?;
    let request = Request::from_parts(parts, Body::from(bytes));
    let acceptance = read_acceptance(request, &state, key)
        .await
        .map_err(IntoResponse::into_response)?;
    let accepted = accept_setup_link(&state, caller.account_id, &namespace, acceptance)
        .await
        .map_err(acceptance_problem)?;
    let spaces: Vec<_> = accepted
        .spaces
        .into_iter()
        .map(SetupLinkSpaceResponse::from)
        .collect();
    accept_response(accepted.joined, accepted.org, accepted.role, (spaces, None))
}

async fn handle_direct_add(
    state: &AuthState,
    parts: &mut Parts,
    namespace: &str,
    bytes: &[u8],
    key: Option<IdempotencyKey>,
) -> Result<Response, Response> {
    let caller = VerifiedCaller::from_request_parts(parts, state)
        .await
        .map_err(IntoResponse::into_response)?;
    let caller = caller.person().map_err(|_| person_only().into_response())?;
    let input = parse_direct_add(
        namespace,
        bytes,
        key,
        state.library.settings().core.texts.name,
    )
    .map_err(IntoResponse::into_response)?;
    let added = add_person_direct(state, caller, input)
        .await
        .map_err(direct_add_problem)?;
    let extras = (Vec::new(), added.setup_link);
    accept_response(added.joined, added.org, added.role, extras)
}

fn accept_response(
    joined: Joined,
    org: String,
    role: Option<String>,
    (spaces, setup_link): (Vec<SetupLinkSpaceResponse>, Option<PersonSetupLink>),
) -> Result<Response, Response> {
    let status = joined.status();
    let (person, description, message_code) = match joined {
        Joined::Added(person) => (person, "is in", "person.joined"),
        Joined::AlreadyIn(person) => (person, "is already in", "person.already_in"),
    };
    let message = format!("{} {description} {org}.", person.name);
    let message_values = AcceptMessageValues {
        name: person.name.clone(),
        org,
    };
    let (setup_link, notice) = setup_link_members(setup_link);
    let body = AcceptResponse::builder()
        .outcome(WriteOutcome::Done)
        .person(person_response(person, role).map_err(IntoResponse::into_response)?)
        .message(message)
        .message_code(message_code)
        .message_values(message_values)
        .spaces(spaces)
        .setup_link(setup_link)
        .notice(notice)
        .build();
    Ok((status, no_store_headers(), Json(body)).into_response())
}

/// The answer's link, or the words said in its place on a repeat.
fn setup_link_members(
    link: Option<PersonSetupLink>,
) -> (Option<PersonSetupLinkResponse>, Option<String>) {
    match link {
        Some(PersonSetupLink::Given {
            username,
            address,
            expires_at,
            ..
        }) => {
            let response = PersonSetupLinkResponse::builder()
                .username(username)
                .url(address.expose().clone())
                .expires_at(ApiTime(expires_at))
                .build();
            (Some(response), None)
        }
        Some(PersonSetupLink::GivenBefore { username }) => {
            let notice = message!(
                messages,
                "setup-link-not-shown-again",
                username = MessageValue::Text(username)
            );
            (None, Some(notice.english()))
        }
        None => (None, None),
    }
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
                message!(messages, "auth-validation-failed-setup-link-code"),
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
    description = "Request a link by email that the signed-in account can use once, within 24 hours unless the server sets another time and while the addressed setup link lives. The answer is the same when no email is due.",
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
        let problem = match setup_link_org(&state).await.map_err(acceptance_problem)? {
            Some(org) => setup_link_problem(SetupLinkError::NotOffered { org }),
            None => Problem::builder()
                .code(SETUP_LINK_NOT_OFFERED)
                .detail(message!(messages, "setup-link-not-offered-server"))
                .build()
                .into(),
        };
        return Err(problem.into_response());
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

async fn setup_link_org(state: &AuthState) -> Result<Option<String>, SetupLinkError> {
    let Some(org) = state.org_tenant.get() else {
        return Ok(None);
    };
    let tx = begin_read(state.database.connection()).await?;
    let tenants = tenants_by_id(&tx, &[org.to_owned()])
        .await
        .map_err(anyhow::Error::from)?;
    tx.commit().await?;
    Ok(tenants.get(org).map(|tenant| tenant.name.clone()))
}

async fn read_confirm_request(request: Request, state: &AuthState) -> Result<(), AuthProblem> {
    let (parts, body) = request.into_parts();
    let mut unread = Request::new(body);
    // `with_request_limits` already holds the body to `body.limit`.
    DefaultBodyLimit::disable().apply(&mut unread);
    let bytes = Bytes::from_request(unread, state)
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

#[derive(Deserialize, ToSchema)]
#[serde(untagged)]
#[expect(
    dead_code,
    reason = "OpenAPI describes both bodies while the route selects the parser."
)]
enum AddPersonBody {
    Accept(AcceptRequest),
    Direct(AddPersonRequest),
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct AddPersonRequest {
    name: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    username: Option<String>,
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
    /// The Open spaces the person chose.
    #[serde(default)]
    #[schema(value_type = Vec<String>)]
    spaces: BTreeSet<Uuid>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptMessageValues {
    name: String,
    org: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptResponse {
    /// Always `done`.
    outcome: WriteOutcome,
    person: PersonResponse,
    message: String,
    /// `person.joined` or `person.already_in`.
    #[schema(value_type = String)]
    message_code: &'static str,
    message_values: AcceptMessageValues,
    /// The link's spaces the person is now in, then the other chosen ones; omitted when there are none.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spaces: Vec<SetupLinkSpaceResponse>,
    /// The link that sets this person's password, shown once to a CLI sign-in.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<PersonSetupLinkResponse>, nullable = false)]
    setup_link: Option<PersonSetupLinkResponse>,
    /// Said on a repeat whose first answer gave a setup link.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    notice: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = PersonSetupLink)]
struct PersonSetupLinkResponse {
    username: String,
    url: String,
    expires_at: ApiTime,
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
    /// The name of the account whose password the link sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    name: Option<String>,
    /// That account's username.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    username: Option<String>,
    tenant: SetupLinkTenantResponse,
    role: SetupLinkRole,
    /// The spaces accepting would add, on a confirm link's code only, leaving out default Open
    /// spaces the host keeps from the reader (which accepting may still add).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spaces: Vec<SetupLinkSpaceResponse>,
    /// Open spaces the caller may choose, omitted when none are available. Signed-out callers see
    /// each space's joining role. For signed-in callers it includes any default-offer ceiling and
    /// the person's role cap.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    open_spaces: Vec<SetupLinkSpaceResponse>,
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
        let (name, username) = view
            .account
            .map(|account| (account.name, account.username))
            .unzip();
        Self::builder()
            .id(view.id)
            .revision(view.revision)
            .expires_at(ApiTime(view.expires_at))
            .names_address(view.names_address)
            .name(name)
            .username(username)
            .tenant(SetupLinkTenantResponse::from(view.tenant))
            .role(SetupLinkRole::from(view.role))
            .spaces(
                view.spaces
                    .into_iter()
                    .map(SetupLinkSpaceResponse::from)
                    .collect::<Vec<_>>(),
            )
            .open_spaces(
                view.open_spaces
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

fn is_json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .is_some_and(|mime| {
            mime == "application/json"
                || (mime.starts_with("application/") && mime.ends_with("+json"))
        })
}

fn is_caller_add_body(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value
            .as_object()
            .is_some_and(|map| map.contains_key("name") && !map.contains_key("setup_link"))
    })
}

fn parse_direct_add(
    namespace: &str,
    bytes: &[u8],
    key: Option<IdempotencyKey>,
    name_limit: usize,
) -> Result<PersonAddInput, ProblemResponse> {
    let request: AddPersonRequest =
        serde_json::from_slice(bytes).map_err(|_| ProblemResponse::from(malformed()))?;
    let mut errors = Vec::new();
    let name = request.name.trim();
    match validate_name(name, name_limit) {
        Ok(()) => {}
        Err(PersonError::NameTooLong(over)) => {
            errors.push(invalid_field(
                "name",
                "too_long",
                name_too_long_message(over),
            ));
        }
        Err(_) => errors.push(invalid_field("name", "invalid", person_name_message())),
    }
    if request.id.is_some() && request.username.is_some() {
        errors.push(invalid_field(
            "id",
            "invalid",
            message!(messages, "auth-validation-failed-id-or-username"),
        ));
    }
    let username = request
        .username
        .map(|raw| {
            TenantSlug::try_from(raw)
                .map_err(|error| errors.extend(username_input_problem(error).into_problem().errors))
        })
        .transpose()
        .ok()
        .flatten();
    if !errors.is_empty() {
        return Err(validation_failed(errors).into());
    }
    Ok(PersonAddInput::builder()
        .namespace(namespace.to_owned())
        .name(name.to_owned())
        .id(request.id)
        .username(username)
        .key(key)
        .build())
}

fn with_bearer_challenge(problem: ProblemResponse) -> Response {
    let mut response = problem.into_response();
    if response.status() == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

fn direct_add_problem(error: PersonAddError) -> Response {
    with_bearer_challenge(direct_add_problem_response(error))
}

fn direct_add_problem_response(error: PersonAddError) -> ProblemResponse {
    match error {
        PersonAddError::AccountDeleted => account_deleted().into(),
        PersonAddError::AccountStopped => account_stopped().into(),
        PersonAddError::AmbiguousName { name, choices } => ambiguous_name_problem(&name, choices),
        PersonAddError::Caller(CallerError::PersonRequired) => person_only(),
        PersonAddError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        PersonAddError::Caller(other) => AuthProblem::from(other).into_problem().into(),
        PersonAddError::Database(error) => internal(&error, "person add"),
        PersonAddError::Idempotency(IdempotencyError::Database(error)) => {
            internal(&error, "person add idempotency")
        }
        PersonAddError::Idempotency(error) => error.into(),
        PersonAddError::Internal(error) => internal(error.as_ref(), "person add"),
        PersonAddError::NotFound => not_found(),
        PersonAddError::Person(error) => person_problem(error),
        PersonAddError::PersonalNamespace { .. } => {
            code_problem(TENANT_PERSONAL_NAMESPACE, error.message())
        }
        PersonAddError::RoleNotAllowed { .. } => {
            code_problem(ACCESS_ROLE_NOT_ALLOWED, error.message())
        }
        PersonAddError::SetupLinksOnly => {
            field_problem("setup_link", "required", error.message()).into()
        }
        PersonAddError::SlugTaken { ref suggestion, .. } => match suggestion {
            Some(suggestion) => AuthProblem::slug_taken(error.message(), suggestion.clone())
                .into_problem()
                .into(),
            None => code_problem(TENANT_SLUG_TAKEN, error.message()),
        },
        PersonAddError::UsernameRequired { .. } => {
            code_problem(PERSON_USERNAME_REQUIRED, error.message())
        }
        PersonAddError::UsersFile { .. } => code_problem(PERSON_USERS_FILE, error.message()),
    }
}

fn code_problem(code: ErrorCode, detail: Message) -> ProblemResponse {
    Problem::builder().code(code).detail(detail).build().into()
}

fn ambiguous_name_problem(name: &str, choices: Vec<AmbiguousPersonChoice>) -> ProblemResponse {
    let errors = choices
        .into_iter()
        .map(|choice| {
            #[expect(
                clippy::disallowed_methods,
                reason = "each choice is a name and identifier, not a sentence"
            )]
            let detail = Message::verbatim(format!(
                "{} · {} · @{}",
                choice.name, choice.id, choice.username
            ));
            invalid_field("id", "ambiguous", detail)
        })
        .collect();
    let mut problem = validation_failed(errors);
    problem.detail = ambiguous_name_message(name);
    problem.into()
}

async fn read_acceptance(
    request: Request,
    state: &AuthState,
    key: Option<IdempotencyKey>,
) -> Result<Acceptance, ProblemResponse> {
    let request: AcceptRequest = read_json(request, state)
        .await
        .map_err(AuthProblem::into_problem)?;
    let link = request
        .setup_link
        .ok_or_else(|| field_problem("setup_link", "required", setup_links_only_message()))?;
    let revision = request.revision.ok_or_else(|| {
        field_problem(
            "revision",
            "required",
            message!(messages, "auth-validation-failed-setup-link-revision"),
        )
    })?;
    Ok(Acceptance::builder()
        .link(link)
        .code(request.code.map(Secret::from))
        .revision(revision)
        .key(key)
        .spaces(request.spaces)
        .build())
}

fn acceptance_problem(error: SetupLinkError) -> Response {
    with_bearer_challenge(setup_link_problem(error))
}

pub(super) fn setup_link_problem(error: SetupLinkError) -> ProblemResponse {
    let code = match error {
        SetupLinkError::AccountDeleted => return account_deleted().into(),
        SetupLinkError::AccountStopped => return account_stopped().into(),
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
            return field_problem("email", "invalid", error.message()).into();
        }
        SetupLinkError::InvalidLifetime { .. } => {
            return field_problem("lifetime", "out_of_range", error.message()).into();
        }
        SetupLinkError::InvalidSpaces => {
            return field_problem("spaces", "invalid", error.message()).into();
        }
        SetupLinkError::NotFound => return not_found(),
        SetupLinkError::NotOffered { org } => {
            return Problem::from(AccountStoreError::SetupLinksNotOffered { org }).into();
        }
        SetupLinkError::Person(error) => return person_problem(error),
        SetupLinkError::PersonalNamespace { .. } => TENANT_PERSONAL_NAMESPACE,
        SetupLinkError::TooManySpaces { .. } => {
            return field_problem("spaces", "out_of_range", error.message()).into();
        }
    };
    code_problem(code, error.message())
}
