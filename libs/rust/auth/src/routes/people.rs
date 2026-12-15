use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use chrono::{DateTime, Datelike};
use lorebay_core::{CallerError, Person, TenantKind, read_namespace};
use lorebay_http::{
    ApiTime, IdempotencyError, IdempotencyKey, ProblemResponse, server_internal, validation_failed,
};
use lorebay_problem::{ErrorCode, InvalidField, Problem, ProblemDocument};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::domain::caller::VerifiedCaller;
use crate::domain::people_admin::{
    self, OrgPersonChange as ChangePersonBody, PeopleError, PeopleTarget,
};
use crate::domain::stored::stored_id;
use crate::problem::{
    AuthProblem, internal, not_found, person_only, person_problem, read_json, refused,
    tenant_problem,
};
use crate::{AuthState, OrgPersonError, OrgRole};

pub(crate) const TENANT_PERSONAL_NAMESPACE: ErrorCode = ErrorCode {
    code: "tenant.personal_namespace",
    status: 409,
    title: "Personal namespace",
    exit_code: 1,
};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonPath {
    namespace: String,
    person: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutcomeResponse {
    outcome: &'static str,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangePersonResponse {
    outcome: &'static str,
    person: PersonResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonResponse {
    id: String,
    username: String,
    name: String,
    #[schema(required = true)]
    role: Option<String>,
    #[schema(required = true)]
    removed_at: Option<ApiTime>,
    #[schema(required = true)]
    left: Option<bool>,
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/people/{person}",
    operation_id = "change_person",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("person" = String, Path, description = "The person's ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same change"),
    ),
    request_body(
        content = Object,
        description = "Send at least one of name and role. Name is a nonempty string without leading or trailing whitespace. Role is admin or member in an org. Personal namespaces have no roles.",
    ),
    responses(
        (status = 200, body = ChangePersonResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_expired; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    key: Option<IdempotencyKey>,
    path: Result<Path<PersonPath>, PathRejection>,
    request: Request,
) -> Result<(StatusCode, Json<ChangePersonResponse>), ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let caller = caller.person().map_err(|_| person_only())?;
    let person_id = stored_id(&path.person).ok_or_else(not_found)?;
    let object: Map<String, Value> = read_json(request, &state)
        .await
        .map_err(AuthProblem::into_problem)?;
    let body = validate_patch_body(object, namespace.kind)?;
    let target = PeopleTarget::builder()
        .namespace(namespace)
        .person_id(person_id)
        .key(key)
        .build();
    let changed = people_admin::change_person(&state, caller, target, body)
        .await
        .map_err(people_problem)?;
    let person = person_response(changed.person, changed.role)?;
    Ok((
        changed.status,
        Json(
            ChangePersonResponse::builder()
                .outcome("done")
                .person(person)
                .build(),
        ),
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/people/{person}",
    operation_id = "remove_person",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("person" = String, Path, description = "The person's ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same removal"),
    ),
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "person.users_file; tenant.personal_namespace; a refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_expired; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn remove(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    key: Option<IdempotencyKey>,
    path: Result<Path<PersonPath>, PathRejection>,
) -> Result<(StatusCode, Json<OutcomeResponse>), ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let caller = caller.person().map_err(|_| person_only())?;
    let person_id = stored_id(&path.person).ok_or_else(not_found)?;
    let target = PeopleTarget::builder()
        .namespace(namespace)
        .person_id(person_id)
        .key(key)
        .build();
    let status = people_admin::remove_person(&state, caller, target)
        .await
        .map_err(people_problem)?;
    Ok((
        status,
        Json(OutcomeResponse::builder().outcome("done").build()),
    ))
}

const ACCESS_ROLE_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "access.role_not_allowed",
    status: 403,
    title: "Role not allowed",
    exit_code: 1,
};
const PERSON_USERS_FILE: ErrorCode = ErrorCode {
    code: "person.users_file",
    status: 409,
    title: "Users file",
    exit_code: 1,
};

fn validate_patch_body(
    object: Map<String, Value>,
    kind: TenantKind,
) -> Result<ChangePersonBody, ProblemResponse> {
    if object.is_empty() {
        return Err(validation_failed(vec![invalid_field(
            "body",
            "invalid",
            "Send `name` or `role`.",
        )])
        .into());
    }
    let mut name = None;
    let mut role = None;
    let mut errors = Vec::new();
    for (field, value) in object {
        match field.as_str() {
            "name" => match parse_name(&value) {
                Ok(parsed) => name = Some(parsed),
                Err(error) => errors.push(error),
            },
            "role" => match parse_role(&value, kind) {
                Ok(parsed) => role = Some(parsed),
                Err(error) => errors.push(error),
            },
            _ => errors.push(invalid_field(
                field.clone(),
                "unknown",
                format!("`{field}` is not a recognized field."),
            )),
        }
    }
    if errors.is_empty() {
        Ok(ChangePersonBody::builder().name(name).role(role).build())
    } else {
        Err(validation_failed(errors).into())
    }
}

fn parse_name(value: &Value) -> Result<String, InvalidField> {
    let Some(name) = value.as_str() else {
        return Err(invalid_field("name", "invalid", "Send `name` as a string."));
    };
    if name.is_empty() || name.trim() != name || name.contains('\0') {
        return Err(invalid_field(
            "name",
            "invalid",
            "Name must be nonempty without NUL bytes or leading or trailing whitespace.",
        ));
    }
    Ok(name.to_owned())
}

fn parse_role(value: &Value, kind: TenantKind) -> Result<OrgRole, InvalidField> {
    if kind == TenantKind::Personal {
        return Err(invalid_field(
            "role",
            "invalid",
            "Personal namespaces have no roles.",
        ));
    }
    match value.as_str() {
        Some("admin") => Ok(OrgRole::Admin),
        Some("member") => Ok(OrgRole::Member),
        _ => Err(invalid_field(
            "role",
            "invalid",
            "Send `admin` or `member`.",
        )),
    }
}

pub(super) fn invalid_field(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<String>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

pub(super) fn person_response(
    person: Person,
    role: Option<String>,
) -> Result<PersonResponse, ProblemResponse> {
    Ok(PersonResponse::builder()
        .id(person.id)
        .username(person.username)
        .name(person.name)
        .role(role)
        .removed_at(optional_time(person.removed_at)?)
        .left(person.removed_at.map(|_| person.left))
        .build())
}

pub(super) fn required_time(millis: i64) -> Result<ApiTime, ProblemResponse> {
    DateTime::from_timestamp_millis(millis)
        .filter(|time| (0..=9999).contains(&time.year()))
        .map(ApiTime)
        .ok_or_else(|| {
            tracing::error!(millis, "stored time is out of range");
            ProblemResponse::from(server_internal())
        })
}

pub(super) fn optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, ProblemResponse> {
    millis.map(required_time).transpose()
}

fn people_problem(error: PeopleError) -> ProblemResponse {
    match error {
        PeopleError::Change(error) => org_person_problem(error),
        PeopleError::Caller(CallerError::PersonRequired) => person_only(),
        PeopleError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        PeopleError::Caller(other) => internal(&other, "people write"),
        PeopleError::Database(error) => internal(&error, "people write"),
        PeopleError::Idempotency(IdempotencyError::Database(error)) => {
            internal(&error, "people idempotency")
        }
        PeopleError::Idempotency(error) => error.into(),
        PeopleError::Internal(error) => internal(error.as_ref(), "people write"),
        PeopleError::NotFound => not_found(),
        PeopleError::Person(error) => person_problem(error),
        PeopleError::PersonalNamespace { .. } => Problem::builder()
            .code(TENANT_PERSONAL_NAMESPACE)
            .detail(error.to_string())
            .build()
            .into(),
        PeopleError::UsersFile { .. } => Problem::builder()
            .code(PERSON_USERS_FILE)
            .detail(error.to_string())
            .build()
            .into(),
    }
}

fn org_person_problem(error: OrgPersonError) -> ProblemResponse {
    match error {
        OrgPersonError::AccountDeleted => CallerError::AccountDeleted.problem().into(),
        OrgPersonError::Caller(error) => people_problem(PeopleError::Caller(error)),
        OrgPersonError::Database(error) => internal(&error, "people write"),
        OrgPersonError::Internal(error) => internal(error.as_ref(), "people write"),
        OrgPersonError::InvalidChange { field, detail } => {
            validation_failed(vec![invalid_field(field, "invalid", detail)]).into()
        }
        OrgPersonError::NotFound => not_found(),
        OrgPersonError::Person(error) => person_problem(error),
        OrgPersonError::PersonalNamespaceRole => {
            validation_failed(vec![invalid_field("role", "invalid", error.to_string())]).into()
        }
        OrgPersonError::RoleNotAllowed { .. } => Problem::builder()
            .code(ACCESS_ROLE_NOT_ALLOWED)
            .detail(error.to_string())
            .build()
            .into(),
    }
}
