use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, FromRequest, Path, Request, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use chrono::{DateTime, Datelike};
use lorebay_core::{CallerError, Person, TenantKind, read_namespace};
use lorebay_http::{
    ApiTime, DEFAULT_BODY_LIMIT, IdempotencyError, IdempotencyKey, ProblemResponse, malformed,
    payload_too_large, server_internal, unsupported_media_type, validation_failed,
};
use lorebay_problem::{ErrorCode, InvalidField, Problem};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

use super::users::{internal, not_found, person_only, person_problem, refused, tenant_problem};
use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::people_admin::{self, ChangePersonBody, OrgRole, PeopleError, PeopleTarget};
use crate::domain::stored::stored_id;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonPath {
    namespace: String,
    person: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutcomeResponse {
    outcome: &'static str,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangePersonResponse {
    outcome: &'static str,
    person: PersonResponse,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonResponse {
    id: String,
    username: String,
    name: String,
    role: Option<String>,
    removed_at: Option<ApiTime>,
    left: Option<bool>,
}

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
    let object = read_patch_object(request, &state).await?;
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
const TENANT_PERSONAL_NAMESPACE: ErrorCode = ErrorCode {
    code: "tenant.personal_namespace",
    status: 409,
    title: "Personal namespace",
    exit_code: 1,
};

async fn read_patch_object(
    mut request: Request,
    state: &AuthState,
) -> Result<Map<String, Value>, ProblemResponse> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .map(|value| {
            String::from_utf8_lossy(value.as_bytes())
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|value| !value.is_empty());
    DefaultBodyLimit::max(DEFAULT_BODY_LIMIT).apply(&mut request);
    match Json::<Map<String, Value>>::from_request(request, state).await {
        Ok(Json(object)) => Ok(object),
        Err(JsonRejection::MissingJsonContentType(_)) => Err(unsupported_media_type(
            content_type
                .as_deref()
                .unwrap_or("a body without a Content-Type"),
        )
        .into()),
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            Err(payload_too_large(DEFAULT_BODY_LIMIT).into())
        }
        Err(_) => Err(malformed().into()),
    }
}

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
    if name.is_empty() || name.trim() != name {
        return Err(invalid_field(
            "name",
            "invalid",
            "Name must be nonempty without leading or trailing whitespace.",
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

fn invalid_field(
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

fn person_response(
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

fn optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, ProblemResponse> {
    millis
        .map(|millis| {
            DateTime::from_timestamp_millis(millis)
                .filter(|time| (0..=9999).contains(&time.year()))
                .map(ApiTime)
                .ok_or_else(|| {
                    tracing::error!(millis, "stored time is out of range");
                    ProblemResponse::from(server_internal())
                })
        })
        .transpose()
}

fn people_problem(error: PeopleError) -> ProblemResponse {
    match error {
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
        PeopleError::RoleNotAllowed { .. } => Problem::builder()
            .code(ACCESS_ROLE_NOT_ALLOWED)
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
