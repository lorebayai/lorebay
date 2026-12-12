use std::time::SystemTime;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    Caller, CallerError, OrgRole, PersonRequestError, SpaceAccessError, Tenant, TenantError,
    TenantKind, count_waiting_requests, person_by_id, tenants_by_id,
};
use lorebay_database::begin_read;
use lorebay_http::{ApiTime, Page, PageQuery, ProblemResponse, invalid_cursor};
use lorebay_problem::ProblemDocument;
use lorebay_types::{CursorBinding, KeysetPosition, SortKey};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AuthState;
use crate::caller::PersonAccount;
use crate::domain::stored::stored_time;
use crate::entity::{account, account_person};
use crate::problem::{AuthProblem, internal, person_only, refused, tenant_problem};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;

/// One active namespace membership returned by `GET /v1/namespaces`.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceItem {
    id: String,
    slug: String,
    name: String,
    #[schema(inline)]
    kind: NamespaceListKind,
    #[schema(required = true)]
    role: Option<NamespaceListRole>,
    joined_at: ApiTime,
    waiting: u64,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NamespaceListKind {
    Org,
    Personal,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NamespaceListRole {
    Admin,
    Member,
}

impl From<OrgRole> for NamespaceListRole {
    fn from(role: OrgRole) -> Self {
        match role {
            OrgRole::Admin => Self::Admin,
            OrgRole::Member => Self::Member,
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces",
    operation_id = "list_namespaces",
    params(PageQuery),
    responses(
        (status = 200, body = Page<NamespaceItem>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: PersonAccount,
    page: Result<PageQuery, ProblemResponse>,
) -> Result<Json<Page<NamespaceItem>>, Response> {
    let account_id = caller.account_id;
    let page = page.map_err(IntoResponse::into_response)?;
    let binding = CursorBinding::builder()
        .list(LIST_NAME)
        .caller(account_id.to_string())
        .version(CURSOR_VERSION)
        .build();
    let after = decode_cursor_key(&page, &binding)?;
    let candidates = load_candidates(&state, account_id).await?;
    let (items, next) = collect_page(&state, candidates, after, usize::from(page.limit())).await?;
    Ok(Json(Page::new(items, next.as_ref(), &binding)))
}

const CURSOR_VERSION: u16 = 1;
const LIST_NAME: &str = "namespaces";

#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "Personal namespaces sort before orgs"
)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum NamespaceSortKey {
    Personal(Uuid),
    Org(SystemTime, Uuid),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct NamespaceCandidate {
    id: String,
    slug: String,
    name: String,
    kind: NamespaceListKind,
    core_kind: TenantKind,
    role: Option<NamespaceListRole>,
    core_role: Option<OrgRole>,
    joined_at: ApiTime,
    person_id: String,
    sort_key: NamespaceSortKey,
}

fn decode_cursor_key(
    page: &PageQuery,
    binding: &CursorBinding,
) -> Result<Option<NamespaceSortKey>, Response> {
    let Some(position) = page
        .position(binding)
        .map_err(IntoResponse::into_response)?
    else {
        return Ok(None);
    };
    let key = match position.sort_key {
        SortKey::Integer(0) => NamespaceSortKey::Personal(position.id),
        SortKey::Time(joined_at) => NamespaceSortKey::Org(joined_at, position.id),
        _ => return Err(invalid_cursor().into_response()),
    };
    Ok(Some(key))
}

fn encode_cursor_key(candidate: &NamespaceCandidate) -> KeysetPosition {
    match candidate.sort_key {
        NamespaceSortKey::Personal(id) => KeysetPosition::builder()
            .sort_key(SortKey::Integer(0))
            .id(id)
            .build(),
        NamespaceSortKey::Org(joined_at, id) => KeysetPosition::builder()
            .sort_key(SortKey::Time(joined_at))
            .id(id)
            .build(),
    }
}

async fn load_candidates(
    state: &AuthState,
    account_id: Uuid,
) -> Result<Vec<NamespaceCandidate>, Response> {
    let transaction = begin_read(state.database.connection())
        .await
        .map_err(|error| internal(&error, "namespaces list").into_response())?;
    let account = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .by_id(account_id)
        .await
        .map_err(|error| internal(&error, "namespaces list").into_response())?
        .ok_or_else(|| AuthProblem::unauthorized().into_response())?;
    let links = AccountPersonRepository::builder()
        .connection(&transaction)
        .build()
        .by_account(account_id)
        .await
        .map_err(|error| internal(&error, "namespaces list").into_response())?;
    let mut candidates = Vec::with_capacity(links.len());
    if !links.is_empty() {
        let tenant_ids: Vec<_> = links
            .iter()
            .map(|link| link.tenant_id.to_string())
            .collect();
        let tenants = tenants_by_id(&transaction, &tenant_ids)
            .await
            .map_err(|error| tenant_problem(error).into_response())?;
        // Core's public API has no cross-tenant batch person read; read each linked person by tenant.
        for link in &links {
            let Some(tenant) = tenants.get(&link.tenant_id.to_string()) else {
                continue;
            };
            if let Some(candidate) = build_candidate(&transaction, &account, link, tenant).await? {
                candidates.push(candidate);
            }
        }
    }
    transaction
        .commit()
        .await
        .map_err(|error| internal(&error, "namespaces list").into_response())?;
    candidates.sort_by_key(|candidate| candidate.sort_key);
    Ok(candidates)
}

async fn build_candidate(
    transaction: &DatabaseTransaction,
    account: &account::Model,
    link: &account_person::Model,
    tenant: &Tenant,
) -> Result<Option<NamespaceCandidate>, Response> {
    let Some(person) = person_by_id(transaction, &tenant.id, &link.person_id.to_string())
        .await
        .map_err(|error| tenant_problem(error).into_response())?
        .filter(|person| person.removed_at.is_none())
    else {
        return Ok(None);
    };
    let joined_at = stored_time(person.created_at)
        .map_err(|error| internal(&error, "namespaces list").into_response())?;
    let joined_at_utc = joined_at.to_utc();
    let is_personal = link.tenant_id == account.namespace_tenant_id;
    let (kind, core_kind, role, core_role, sort_key) = if is_personal {
        (
            NamespaceListKind::Personal,
            TenantKind::Personal,
            None,
            None,
            NamespaceSortKey::Personal(link.tenant_id),
        )
    } else {
        let parsed = link
            .role
            .as_deref()
            .and_then(OrgRole::parse)
            .ok_or_else(|| {
                let error = anyhow::anyhow!(
                    "missing or invalid org role for account {} in tenant {}",
                    account.id,
                    link.tenant_id
                );
                internal(error.as_ref(), "namespaces list").into_response()
            })?;
        (
            NamespaceListKind::Org,
            TenantKind::Org,
            Some(NamespaceListRole::from(parsed)),
            Some(parsed),
            NamespaceSortKey::Org(joined_at.into(), link.tenant_id),
        )
    };
    Ok(Some(NamespaceCandidate {
        id: tenant.id.clone(),
        slug: tenant.slug.clone(),
        name: tenant.name.clone(),
        kind,
        core_kind,
        role,
        core_role,
        joined_at: ApiTime(joined_at_utc),
        person_id: person.id,
        sort_key,
    }))
}

async fn collect_page(
    state: &AuthState,
    candidates: Vec<NamespaceCandidate>,
    after: Option<NamespaceSortKey>,
    limit: usize,
) -> Result<(Vec<NamespaceItem>, Option<KeysetPosition>), Response> {
    let mut items = Vec::with_capacity(limit.min(candidates.len()));
    let mut last_position = None;
    let mut has_more = false;
    // Each namespace count runs Core's caller-authorized read in its own tenant.
    for candidate in candidates {
        if !after.is_none_or(|cursor_key| candidate.sort_key > cursor_key) {
            continue;
        }
        let Some(waiting) = count_candidate_waiting(state, &candidate).await? else {
            continue;
        };
        if items.len() == limit {
            has_more = true;
            break;
        }
        last_position = Some(encode_cursor_key(&candidate));
        items.push(
            NamespaceItem::builder()
                .id(candidate.id)
                .slug(candidate.slug)
                .name(candidate.name)
                .kind(candidate.kind)
                .role(candidate.role)
                .joined_at(candidate.joined_at)
                .waiting(waiting)
                .build(),
        );
    }
    Ok((items, has_more.then_some(last_position).flatten()))
}

async fn count_candidate_waiting(
    state: &AuthState,
    candidate: &NamespaceCandidate,
) -> Result<Option<u64>, Response> {
    let caller = Caller::builder()
        .person_id(candidate.person_id.clone())
        .agent_name(None)
        .tenant_id(candidate.id.clone())
        .tenant_kind(candidate.core_kind)
        .org_role(candidate.core_role)
        .build();
    match count_waiting_requests(&state.library, &caller).await {
        Ok(counts) => Ok(Some(counts.values().copied().sum())),
        Err(
            PersonRequestError::NotFound
            | PersonRequestError::Access(SpaceAccessError::Tenant(TenantError::NotFound)),
        ) => Ok(None),
        Err(PersonRequestError::Caller(CallerError::PersonRequired)) => {
            Err(person_only().into_response())
        }
        Err(
            PersonRequestError::Caller(CallerError::Refused(refusal))
            | PersonRequestError::Access(SpaceAccessError::Tenant(TenantError::Caller(
                CallerError::Refused(refusal),
            ))),
        ) => Err(refused(refusal).into_response()),
        Err(error) => Err(internal(&error, "namespace waiting count").into_response()),
    }
}
