use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Extension, Json, Router};
use lorebay_auth::{
    AddOrgPersonError, AuthProblem, AuthState, CreateOrgError, InviteOrgPersonError, NewAccount,
    NewOrg, OrgPersonInvitation, OrgRole, VerifiedCaller, create_org, invite_org_person,
};
use lorebay_core::{PersonDetails, PersonError, TenantDetails, TenantError, TenantSlug};
use lorebay_http::{NOT_FOUND_GENERIC, VALIDATION_FAILED, server_internal};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{Capability, HostRoute, Listener};
use serde::Deserialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub use fixtures::FakeHostedStore;

mod fixtures {
    lorebay_testkit::hosted_account_store!();
    pub use hosted_account_store::FakeHostedStore;
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OrgBody {
    name: String,
    slug: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonBody {
    username: String,
    name: String,
}

pub fn ref_routes(store: Arc<FakeHostedStore>) -> HostRoute {
    HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref")
        .provides(vec![Capability::ManyOrgs, Capability::CreateOrg])
        .router(
            Router::new()
                .route("/orgs", post(create))
                .route("/orgs/{org}/people", post(add))
                .layer(Extension(store)),
        )
        .build()
}

async fn create(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Json(body): Json<OrgBody>,
) -> Result<(StatusCode, Json<Value>), AuthProblem> {
    caller.person().map_err(AuthProblem::from)?;
    let slug = TenantSlug::try_from(body.slug).map_err(invalid)?;
    let details = TenantDetails::new(body.name, slug).map_err(invalid)?;
    let creator = Uuid::parse_str(caller.account_id()).map_err(|_| server_internal())?;
    let created = create_org(
        &auth,
        NewOrg::builder().details(details).creator(creator).build(),
    )
    .await
    .map_err(create_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"outcome":"done", "tenant":{
        "id":created.tenant.id, "slug":created.tenant.slug, "name":created.tenant.name,
        "created_at":created.tenant.created_at}, "person":{"id":created.person.id,
        "username":created.person.username, "name":created.person.name}})),
    ))
}

async fn add(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Extension(store): Extension<Arc<FakeHostedStore>>,
    Path(org): Path<String>,
    Json(body): Json<PersonBody>,
) -> Result<(StatusCode, Json<Value>), AuthProblem> {
    TenantSlug::try_from(body.username.clone()).map_err(invalid)?;
    PersonDetails::new(body.username.clone(), body.name.clone()).map_err(invalid)?;
    let email = format!("{}@lorebay.example.com", body.username);
    let cleanup_store = store.clone();
    let joined = invite_org_person(
        &auth,
        OrgPersonInvitation::builder()
            .namespace(org)
            .actor_account_id(Uuid::parse_str(caller.account_id()).map_err(|_| server_internal())?)
            .email(email.clone())
            .username(body.username.clone())
            .name(body.name)
            .role(OrgRole::Member)
            .caller(caller.library_caller())
            .build(),
        || {
            store.provision_invitation(
                NewAccount::builder()
                    .username(body.username)
                    .email(Some(email))
                    .password(None)
                    .build(),
            )
        },
        |outside| async move {
            cleanup_store
                .request("delete", json!({"subject":outside.subject}))
                .await?;
            Ok(())
        },
    )
    .await
    .map_err(|error| match error {
        InviteOrgPersonError::AddPerson(error) => add_problem(error),
        InviteOrgPersonError::Inbound(error) => error.into(),
        InviteOrgPersonError::Internal(_) => server_internal().into(),
    })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"outcome":"done", "person":{"id":joined.id,
        "username":joined.username, "name":joined.name, "role":"member"}})),
    ))
}

fn problem(status: u16, code: &'static str, detail: impl Into<String>) -> AuthProblem {
    with_code(
        ErrorCode {
            code,
            status,
            title: "Request refused",
            exit_code: 1,
        },
        detail,
    )
}

fn with_code(code: ErrorCode, detail: impl Into<String>) -> AuthProblem {
    Problem::builder().code(code).detail(detail).build().into()
}

fn invalid(error: impl ToString) -> AuthProblem {
    with_code(VALIDATION_FAILED, error.to_string())
}

fn create_problem(error: CreateOrgError) -> AuthProblem {
    match error {
        CreateOrgError::Caller(error) | CreateOrgError::Person(PersonError::Caller(error)) => {
            error.into()
        }
        CreateOrgError::Tenant(error @ TenantError::SlugTaken { .. }) => {
            problem(409, error.code(), error.to_string())
        }
        CreateOrgError::Tenant(error) => error.into(),
        CreateOrgError::Person(error) => person_problem(error),
        CreateOrgError::AccountDeleted | CreateOrgError::NotFound => {
            with_code(NOT_FOUND_GENERIC, error.to_string())
        }
        _ => server_internal().into(),
    }
}

fn add_problem(error: AddOrgPersonError) -> AuthProblem {
    match error {
        AddOrgPersonError::AlreadyMember => problem(409, "ref.already_member", error.to_string()),
        AddOrgPersonError::Caller(error)
        | AddOrgPersonError::Person(PersonError::Caller(error)) => error.into(),
        AddOrgPersonError::Tenant(error) => error.into(),
        AddOrgPersonError::PersonalNamespace { .. } => {
            problem(409, error.code(), error.to_string())
        }
        AddOrgPersonError::RoleNotAllowed { .. } => problem(403, error.code(), error.to_string()),
        AddOrgPersonError::NotFound | AddOrgPersonError::AccountDeleted => {
            with_code(NOT_FOUND_GENERIC, error.to_string())
        }
        AddOrgPersonError::Person(error) => person_problem(error),
        AddOrgPersonError::Internal(_) => server_internal().into(),
    }
}

fn person_problem(error: PersonError) -> AuthProblem {
    match error {
        PersonError::Caller(error) => error.into(),
        PersonError::InvalidName => invalid(error),
        PersonError::IdTaken | PersonError::UsernameTaken => {
            problem(409, error.code(), error.to_string())
        }
        _ => server_internal().into(),
    }
}
