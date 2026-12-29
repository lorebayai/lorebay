use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use lorebay_auth::{
    AccountPerson, AccountPersonState, AddOrgPersonError, AuthProblem, AuthState, CreateOrgError,
    CreatedOrg, FreshCaller, FreshClaim, FreshWrite, InviteOrgPersonError, NewAccount, NewOrg,
    OrgPersonInvitation, OrgRole, VerifiedCaller, account_address_in, account_people_in,
    create_org_in_write, invite_org_person, person_identities_in, tenant_kind_in,
};
use lorebay_core::{
    ActorChannel, CallerError, FreshAction, PersonDetails, PersonError, TenantDetails, TenantError,
    TenantKind, TenantSlug, resolve_tenant,
};
use lorebay_database::begin_read;
use lorebay_http::{
    IdempotencyKey, NOT_FOUND_GENERIC, RecordedOutcome, RouteCall, VALIDATION_FAILED, WriteOutcome,
    idempotency_layer, server_internal, validation_failed,
};
use lorebay_messages::Message;
use lorebay_problem::{ErrorCode, InvalidField, Problem, ProblemDocument};
use lorebay_server::{Capability, HostRoute, Listener};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::openapi::OpenApi as Document;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::org_deletion;

pub use fixtures::FakeHostedStore;

pub fn openapi() -> Document {
    HostDocument::openapi()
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
                .route("/namespaces/{namespace}/facts", get(facts))
                .merge(org_deletion::routes())
                .route("/vendor-keys", post(vendor_key).layer(idempotency_layer()))
                .layer(Extension(store)),
        )
        .build()
}

mod fixtures {
    lorebay_testkit::hosted_account_store!();
    pub use hosted_account_store::FakeHostedStore;
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OrgBody {
    name: String,
    slug: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonBody {
    username: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CreatedOrgResponse {
    outcome: WriteOutcome,
    tenant: CreatedTenant,
    person: CreatedAdmin,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CreatedTenant {
    id: String,
    slug: String,
    name: String,
    created_at: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CreatedAdmin {
    id: String,
    username: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct InvitedPersonResponse {
    outcome: WriteOutcome,
    person: InvitedPerson,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct InvitedPerson {
    id: String,
    username: String,
    name: String,
    role: &'static str,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct NamespaceFacts {
    kind: &'static str,
    people: Vec<PersonFact>,
    member: bool,
    address_verified: Option<bool>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonFact {
    #[schema(value_type = String)]
    tenant_id: Uuid,
    #[schema(value_type = String)]
    person_id: Uuid,
    role: Option<&'static str>,
    state: &'static str,
}

impl From<AccountPerson> for PersonFact {
    fn from(link: AccountPerson) -> Self {
        Self {
            tenant_id: link.tenant_id,
            person_id: link.person_id,
            role: link.role.map(OrgRole::as_str),
            state: match link.state {
                AccountPersonState::Active => "active",
                AccountPersonState::Removed => "removed",
                AccountPersonState::TenantDeleting => "tenant_deleting",
            },
        }
    }
}

#[derive(OpenApi)]
#[openapi(paths(
    create,
    add,
    facts,
    org_deletion::delete_org,
    org_deletion::deletion_preview,
    vendor_key
))]
struct HostDocument;

#[utoipa::path(post, path = "/v1/ref/orgs", operation_id = "create_org", request_body = OrgBody, responses(
    (status = 201, description = "The outcome, created tenant and its admin person", body = CreatedOrgResponse),
    (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 402, description = "A caller policy limit refuses the write", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 403, description = "caller.person_only or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 409, description = "tenant.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
))]
async fn create(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Json(body): Json<OrgBody>,
) -> Result<(StatusCode, Json<CreatedOrgResponse>), AuthProblem> {
    caller.person().map_err(AuthProblem::from)?;
    let slug = TenantSlug::try_from(body.slug).map_err(invalid)?;
    let details = TenantDetails::new(body.name, slug).map_err(invalid)?;
    let creator = Uuid::parse_str(caller.account_id()).map_err(|_| server_internal())?;
    let created = create_in_host_write(
        &auth,
        NewOrg::builder()
            .details(details)
            .creator(creator)
            .channel(
                caller
                    .library_caller()
                    .channel
                    .unwrap_or(ActorChannel::WebApi),
            )
            .build(),
    )
    .await
    .map_err(create_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedOrgResponse {
            outcome: WriteOutcome::Done,
            tenant: CreatedTenant {
                id: created.tenant.id,
                slug: created.tenant.slug,
                name: created.tenant.name,
                created_at: created.tenant.created_at,
            },
            person: CreatedAdmin {
                id: created.person.id,
                username: created.person.username,
                name: created.person.name,
            },
        }),
    ))
}

async fn create_in_host_write(auth: &AuthState, org: NewOrg) -> Result<CreatedOrg, CreateOrgError> {
    let transaction = auth.database.begin_write().await?;
    let outcome = match auth
        .library
        .run_write_in_transaction(&transaction, async |write| {
            create_org_in_write(write, org).await
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            if let Err(cause) = transaction.rollback().await {
                tracing::warn!(%cause, "Could not roll back org creation");
            }
            return Err(error);
        }
    };
    auth.library
        .finish_write(
            transaction,
            &outcome.records,
            outcome.rate_limit_reservation,
        )
        .await?;
    Ok(outcome.value)
}

#[utoipa::path(post, path = "/v1/ref/orgs/{org}/people", operation_id = "add_org_person", request_body = PersonBody,
    params(("org" = String, Path, description = "The organization's slug or ID")), responses(
    (status = 201, description = "The outcome and invited person's id, username, name and role", body = InvitedPersonResponse),
    (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 402, description = "A caller policy limit refuses the write", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 403, description = "caller.person_only, sign_up.not_allowed or a role/caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 409, description = "ref.already_member, tenant.personal_namespace or a person identity conflict", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
))]
async fn add(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Extension(store): Extension<Arc<FakeHostedStore>>,
    Path(org): Path<String>,
    Json(body): Json<PersonBody>,
) -> Result<(StatusCode, Json<InvitedPersonResponse>), AuthProblem> {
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
        Json(InvitedPersonResponse {
            outcome: WriteOutcome::Done,
            person: InvitedPerson {
                id: joined.id,
                username: joined.username,
                name: joined.name,
                role: "member",
            },
        }),
    ))
}

#[utoipa::path(get, path = "/v1/ref/namespaces/{namespace}/facts", operation_id = "namespace_facts",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")), responses(
    (status = 200, description = "The tenant kind and the signed-in person's own account facts", body = NamespaceFacts),
    (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json")
))]
async fn facts(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
) -> Result<Json<NamespaceFacts>, AuthProblem> {
    let person = caller.person().map_err(AuthProblem::from)?;
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(TenantError::from)?;
    let tenant = resolve_tenant(&tx, &namespace).await?;
    if tenant.id != person.tenant_id {
        return Err(TenantError::NotFound.into());
    }
    let account_id = Uuid::parse_str(&person.account_id).map_err(|_| server_internal())?;
    let tenant_id = Uuid::parse_str(&tenant.id).map_err(|_| server_internal())?;
    let person_id = Uuid::parse_str(&person.person_id).map_err(|_| server_internal())?;
    let kind = match tenant_kind_in(&tx, &tenant.id).await? {
        TenantKind::Org => "org",
        TenantKind::Personal => "personal",
    };
    let people = account_people_in(&tx, account_id).await?;
    let member = !person_identities_in(&tx, tenant_id, &[person_id])
        .await
        .map_err(TenantError::from)?
        .is_empty();
    let address_verified = account_address_in(&tx, account_id)
        .await
        .map_err(TenantError::from)?
        .map(|address| address.verified);
    tx.commit().await.map_err(TenantError::from)?;
    Ok(Json(NamespaceFacts {
        kind,
        people: people.into_iter().map(PersonFact::from).collect(),
        member,
        address_verified,
    }))
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
struct VendorKeyBody {
    #[schema(min_length = 1, max_length = 100)]
    label: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct VendorKeyResponse {
    outcome: WriteOutcome,
    id: String,
}

const VENDOR_KEY_ACTION: FreshAction<'static> = FreshAction {
    operation: "create_vendor_key",
    step: "ref.step_add_vendor_key",
    target: "",
};

#[utoipa::path(post, path = "/v1/ref/vendor-keys", operation_id = "create_vendor_key",
    request_body = VendorKeyBody,
    params(("Idempotency-Key" = String, Header, description = "Required UUIDv7")),
    responses(
        (status = 200, description = "The outcome and recorded result ID", body = VendorKeyResponse),
        (status = 401, description = "auth.unauthorized or an ended caller", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only or session.fresh_sign_in_required", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed for the label or key; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
async fn vendor_key(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    key: Option<IdempotencyKey>,
    Json(body): Json<VendorKeyBody>,
) -> Result<Json<VendorKeyResponse>, AuthProblem> {
    let caller = FreshCaller::try_from(&caller)?;
    let key = require_idempotency_key(key)?;
    if !(1..=100).contains(&body.label.chars().count()) {
        return Err(validation_failed(vec![
            InvalidField::builder()
                .field("label")
                .code("length")
                .detail(verbatim("Enter a label of 1 to 100 characters."))
                .build(),
        ])
        .into());
    }
    let write = FreshWrite::builder()
        .key(key)
        .call(
            RouteCall::builder()
                .method("POST")
                .route("/v1/ref/vendor-keys")
                .build(),
        )
        .request(Some(
            serde_json::to_value(body).map_err(anyhow::Error::from)?,
        ))
        .action(VENDOR_KEY_ACTION)
        .build();
    let recorded = match auth.claim_fresh_write(&caller, &write).await? {
        FreshClaim::Recorded(outcome) => outcome,
        FreshClaim::Run(transaction, run) => {
            let outcome = RecordedOutcome::builder()
                .status(200_u16)
                .result_ids([Uuid::now_v7()])
                .build();
            run.record(&transaction, &outcome).await?;
            auth.database
                .commit_write(transaction)
                .await
                .map_err(anyhow::Error::from)?;
            outcome
        }
    };
    let [id] = recorded.result_ids.as_slice() else {
        return Err(server_internal().into());
    };
    Ok(Json(VendorKeyResponse {
        outcome: WriteOutcome::Done,
        id: id.to_string(),
    }))
}

pub(super) fn require_idempotency_key(
    key: Option<IdempotencyKey>,
) -> Result<IdempotencyKey, AuthProblem> {
    key.ok_or_else(|| {
        validation_failed(vec![
            InvalidField::builder()
                .field("Idempotency-Key")
                .code("required")
                .detail(verbatim("Send an Idempotency-Key to do this."))
                .build(),
        ])
        .into()
    })
}

/// Reference host fixture text that reads the same in every language.
pub(super) fn verbatim(text: impl Into<String>) -> Message {
    #[expect(clippy::disallowed_methods, reason = "reference host fixture text")]
    Message::verbatim(text.into())
}

pub(super) fn problem(status: u16, code: &'static str, detail: impl Into<String>) -> AuthProblem {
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
    Problem::builder()
        .code(code)
        .detail(verbatim(detail))
        .build()
        .into()
}

pub(super) fn invalid(error: impl ToString) -> AuthProblem {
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
        CreateOrgError::AccountDeleted => CallerError::AccountDeleted.into(),
        CreateOrgError::AccountStopped => CallerError::AccountStopped.into(),
        CreateOrgError::NotFound => with_code(NOT_FOUND_GENERIC, error.to_string()),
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
        AddOrgPersonError::AccountStopped => CallerError::AccountStopped.into(),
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
