use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Extension, Json, Router};
use lorebay_auth::{
    AccountInbound, AccountStore, AddOrgPersonError, AuthProblem, AuthState, CreateOrgError,
    NewAccount, NewOrg, OrgPersonJoin, OrgRole, VerifiedCaller, add_org_person, create_org,
};
use lorebay_core::{
    PersonDetails, PersonError, TenantDetails, TenantError, TenantKind, TenantSlug, read_namespace,
};
use lorebay_http::server_internal;
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{Capability, HostRoute, Listener};
use serde::Deserialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub use fixtures::FakeHostedStore;

// The reusable fixture includes an issuer as well as the adapter; this host only runs the adapter.
#[expect(
    dead_code,
    reason = "the identity fixture also exports an independently runnable issuer"
)]
mod fixtures {
    lorebay_testkit::identity_fixture!();
    pub use identity_fixture::FakeHostedStore;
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
    let library_caller = caller.library_caller();
    let namespace = read_namespace(&auth.library, &library_caller, &org)
        .await
        .map_err(AuthProblem::from)?;
    let person = caller.person().map_err(AuthProblem::from)?;
    if namespace.kind == TenantKind::Personal {
        return Err(problem(
            409,
            "tenant.personal_namespace",
            "People cannot join a Personal namespace.",
        ));
    }
    if person.org_role != Some(OrgRole::Admin) {
        return Err(problem(
            403,
            "access.role_not_allowed",
            "Only org admins can add people.",
        ));
    }
    TenantSlug::try_from(body.username.clone()).map_err(invalid)?;
    PersonDetails::new(body.username.clone(), body.name.clone()).map_err(invalid)?;
    // The builder opens AuthState before the adapter's first account operation.
    let _ = store.bind(AccountInbound::new(auth.clone()));
    let account = store
        .create(
            None,
            NewAccount::builder()
                .username(body.username.clone())
                .email(Some(format!("{}@lorebay.example.com", body.username)))
                .password(None)
                .build(),
        )
        .await
        .map_err(|_| server_internal())?;
    let joined = add_org_person(
        &auth,
        OrgPersonJoin::builder()
            .tenant_id(Uuid::parse_str(&namespace.id).map_err(|_| server_internal())?)
            .actor_account_id(Uuid::parse_str(caller.account_id()).map_err(|_| server_internal())?)
            .target_account_id(Uuid::parse_str(&account).map_err(|_| server_internal())?)
            .username(body.username)
            .name(body.name)
            .role(OrgRole::Member)
            .caller(library_caller)
            .build(),
    )
    .await
    .map_err(add_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"outcome":"done", "person":{"id":joined.id,
        "username":joined.username, "name":joined.name, "role":"member"}})),
    ))
}

fn problem(status: u16, code: &'static str, detail: impl Into<String>) -> AuthProblem {
    Problem::builder()
        .code(ErrorCode {
            code,
            status,
            title: "Request refused",
            exit_code: match status {
                404 => 4,
                422 => 2,
                _ => 1,
            },
        })
        .detail(detail)
        .build()
        .into()
}

fn invalid(error: impl ToString) -> AuthProblem {
    problem(422, "validation.failed", error.to_string())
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
            problem(404, "not_found.generic", error.to_string())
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
            problem(404, "not_found.generic", error.to_string())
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
