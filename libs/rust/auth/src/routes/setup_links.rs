use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_http::{CALLER_ACCOUNT_DELETED, IdempotencyError, IdempotencyKey, ProblemResponse};
use lorebay_problem::Problem;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::people::{PersonResponse, TENANT_PERSONAL_NAMESPACE, person_response};
use crate::caller::SignedInAccount;
use crate::problem::{
    AuthProblem, PERSON_SETUP_LINK_CHANGED, SETUP_LINK_ENDED, field_problem, internal, not_found,
    person_problem, read_json,
};
use crate::setup_links::{Acceptance, Joined, SetupLinkError, accept_setup_link, read_by_code};
use crate::{AccountStoreError, AuthState, no_store_headers};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct CodeQuery {
    code: Option<String>,
}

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
        .outcome("done")
        .person(person_response(person, accepted.role).map_err(IntoResponse::into_response)?)
        .message(message)
        .build();
    Ok((status, no_store_headers(), Json(body)).into_response())
}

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
    Ok((no_store_headers(), Json(view)).into_response())
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AcceptRequest {
    setup_link: Option<Uuid>,
    code: Option<String>,
    revision: Option<i32>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AcceptResponse {
    outcome: &'static str,
    person: PersonResponse,
    message: String,
}

async fn read_acceptance(
    request: Request,
    state: &AuthState,
    key: Option<IdempotencyKey>,
) -> Result<Acceptance, ProblemResponse> {
    let request: AcceptRequest = read_json(request, state).await?;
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
