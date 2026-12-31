use std::collections::{BTreeMap, HashMap, HashSet};

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::sea_query::{ExprTrait, SelectStatement, SimpleExpr};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, JoinType, QueryFilter,
    QuerySelect, QueryTrait, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::space_access::SpaceAccessError;
use super::stored::require_stored_id;
use crate::domain::knowledge::display_name_or_derived;
use crate::entity::{
    member, space, space_agent_file, space_knowledge, space_person_request, space_slug, space_task,
    space_tenant,
};
use crate::events::{FactsReader, moment_facts, target_scope_kind, tombstone_read_error};
use crate::repository::{PersonRepository, published_attachment_condition};
use crate::{
    CallContext, CallTarget, Caller, CallerError, LibraryState, SHORT_LINKS_SURFACE, Tenant,
    TenantError, TenantKind, namespace_name, person_by_id, person_by_username, resolve_tenant,
};

/// Caller authorization and tenant identity for reading or exporting the audit log.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditContext {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub caller_person_id: Uuid,
    pub caller_name: String,
    pub web_base: String,
    pub short_links_released: bool,
    pub filter_person_id: Option<Option<Uuid>>,
}

/// Batch lookup inputs for resolving names and keys of visible audit entries.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditNamesRequest<'a> {
    pub tenant_id: Uuid,
    #[builder(default = &[])]
    pub event_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub person_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub space_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub task_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub knowledge_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub file_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub request_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub tenant_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub agent_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub token_ids: &'a [Uuid],
    #[builder(default = &[])]
    pub extra_targets: &'a [(&'a str, Uuid)],
}

/// Live key, public identifier, and display name resolved for an audit entry target.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditTargetName {
    #[builder(default = None)]
    pub public_id: Option<String>,
    pub key: Option<String>,
    pub name: Option<String>,
    /// A request, task, entry, or file's short-link token; `None` for other targets.
    #[builder(default = None)]
    pub token: Option<String>,
}

/// Live object identities and retained moment facts for one page or chunk of audit entries.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditNames {
    pub people: HashMap<Uuid, String>,
    /// People who have left or been removed, named or not.
    #[builder(default = HashSet::new())]
    pub former: HashSet<Uuid>,
    pub spaces: HashMap<Uuid, (String, String)>,
    pub targets: HashMap<Uuid, AuditTargetName>,
    pub tenants: HashMap<Uuid, String>,
    pub facts: HashMap<Uuid, BTreeMap<Uuid, String>>,
    #[builder(default = HashSet::new())]
    pub erased: HashSet<Uuid>,
}

/// Resolves tenant and active link, then checks Host policy, `"read_audit_log"`, and filters inside `transaction`.
pub async fn check_audit_read(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    namespace: &str,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    caller.person()?;
    let tenant = resolve_tenant(transaction, namespace).await?;
    if tenant.id != caller.tenant_id {
        return Err(TenantError::NotFound.into());
    }
    let current = state
        .read_caller(transaction, caller)
        .await
        .map_err(caller_lookup_error)?
        .ok_or(TenantError::NotFound)?;
    authorize_audit_caller(state, transaction, &current, tenant, person_filter).await
}

/// Revalidates and locks caller/tenant in `(account, tenant, account_person)` order for CSV export writes.
pub async fn check_audit_export_write(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    namespace: &str,
    person_filter: Option<&str>,
) -> Result<(Caller, AuditContext), SpaceAccessError> {
    if let Some(token) = &caller.token {
        return Err(CallerError::Refused(token.control()).into());
    }
    check_audit_read(state, transaction, caller, namespace, person_filter).await?;
    let refreshed = state
        .refresh_caller(transaction, caller)
        .await
        .map_err(caller_lookup_error)?
        .ok_or(TenantError::NotFound)?;
    let tenant = resolve_tenant(transaction, namespace).await?;
    if tenant.id != refreshed.tenant_id {
        return Err(TenantError::NotFound.into());
    }
    let context =
        authorize_audit_caller(state, transaction, &refreshed, tenant, person_filter).await?;
    Ok((refreshed, context))
}

async fn authorize_audit_caller(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    tenant: Tenant,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    person_by_id(transaction, &tenant.id, caller.person_id())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(TenantError::NotFound)?;
    if caller.tenant_kind == TenantKind::Org && caller.org_role.is_none() {
        return Err(anyhow::anyhow!("missing org role").into());
    }
    state
        .allow_call(
            transaction,
            &CallContext {
                caller,
                operation: "list_audit_events".into(),
                target: CallTarget::None,
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .map_err(SpaceAccessError::from)?;
    let permissions = state.permissions(transaction, caller).await?;
    if !permissions
        .iter()
        .any(|permission| permission == "read_audit_log")
    {
        return Err(SpaceAccessError::PermissionRequired);
    }
    build_audit_context(state, transaction, caller, tenant, person_filter).await
}

/// Tenant-scoped active space membership subquery for `audit_event` visibility and hidden counts.
#[must_use]
pub fn active_member_space_subquery(
    tenant_id: Uuid,
    person_id: Uuid,
    token_space: Option<Uuid>,
) -> SelectStatement {
    let tenant_spaces = space::Entity::find()
        .select_only()
        .column(space::Column::Id)
        .filter(space::Column::TenantId.eq(tenant_id))
        .into_query();
    member::Entity::find()
        .select_only()
        .column(member::Column::SpaceId)
        .filter(member::Column::AccountId.eq(person_id))
        .filter(member::Column::AgentId.is_null())
        .filter(member::Column::State.eq("active"))
        .filter(member::Column::SpaceId.in_subquery(tenant_spaces))
        .filter(token_space.map_or_else(sea_orm::Condition::all, |id| {
            sea_orm::Condition::all().add(member::Column::SpaceId.eq(id))
        }))
        .into_query()
}

/// Selects file targets whose proposal currently keeps them out of the shared audit log.
pub fn private_audit_file_target(tenant_id: Uuid, target_id: SimpleExpr) -> SelectStatement {
    use space_agent_file::Column as File;
    space_agent_file::Entity::find()
        .select_only()
        .column(File::Id)
        .filter(File::TenantId.eq(tenant_id))
        .filter(File::Id.into_expr().eq(target_id))
        .filter(File::ProposalId.is_not_null())
        .filter(File::KnowledgeName.is_null())
        .into_query()
}

/// Batch-reads live people, space, target, tenant, and moment-fact names inside one read transaction.
pub async fn read_audit_names(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
) -> Result<AuditNames, DbErr> {
    let (mut people, former) =
        read_people(connection, request.tenant_id, request.person_ids).await?;
    let mut spaces = read_space_names(connection, request.tenant_id, request.space_ids).await?;
    let (mut targets, parents) = read_target_names(connection, request).await?;
    let mut tenants = read_tenant_names(connection, request.tenant_id, request.tenant_ids).await?;
    let facts = read_facts(connection, request.tenant_id, request.event_ids).await?;
    let erased = read_erased_ids(connection, request, &parents).await?;
    if erased.contains(&request.tenant_id) {
        return Ok(AuditNames {
            erased: HashSet::from([request.tenant_id]),
            ..AuditNames::default()
        });
    }

    people.retain(|id, _| !erased.contains(id));
    spaces.retain(|id, _| !erased.contains(id));
    tenants.retain(|id, _| !erased.contains(id));
    for (id, target) in &mut targets {
        if erased.contains(id) {
            target.name = None;
        }
    }
    Ok(AuditNames {
        people,
        former,
        spaces,
        targets,
        tenants,
        facts,
        erased,
    })
}

async fn read_target_names(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
) -> Result<(HashMap<Uuid, AuditTargetName>, TargetParents), DbErr> {
    let mut targets = HashMap::new();
    let mut parents = HashMap::new();
    let tenant_id = request.tenant_id;
    read_task_names(
        connection,
        tenant_id,
        request.task_ids,
        &mut targets,
        &mut parents,
    )
    .await?;
    read_knowledge_names(
        connection,
        tenant_id,
        request.knowledge_ids,
        &mut targets,
        &mut parents,
    )
    .await?;
    read_file_names(
        connection,
        tenant_id,
        request.file_ids,
        &mut targets,
        &mut parents,
    )
    .await?;
    read_request_names(
        connection,
        tenant_id,
        request.request_ids,
        &mut targets,
        &mut parents,
    )
    .await?;
    Ok((targets, parents))
}

async fn build_audit_context(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    tenant: Tenant,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    let tenant_id = require_stored_id(&tenant.id)?;
    let tenant_name = namespace_name(caller.tenant_kind, tenant.name).name;
    let caller_person_id = require_stored_id(caller.person_id())?;
    let caller_name = people_names(
        transaction,
        &caller.tenant_id,
        &[caller.person_id().to_owned()],
    )
    .await?
    .remove(caller.person_id())
    .unwrap_or_default();
    let filter_person_id = match person_filter {
        Some(named) if !is_possible_username(named) => Some(None),
        Some(named) => {
            let found = match Reference::parse(named) {
                Reference::Id(id) => {
                    person_by_id(transaction, &caller.tenant_id, &id.to_string()).await?
                }
                Reference::Name(name) if is_id_shaped(name) => None,
                Reference::Name(name) => {
                    person_by_username(transaction, &caller.tenant_id, name).await?
                }
            };
            Some(
                found
                    .map(|person| require_stored_id(&person.id))
                    .transpose()?,
            )
        }
        None => None,
    };
    Ok(AuditContext {
        token_space: caller.token_space(),
        tenant_id,
        tenant_name,
        caller_person_id,
        caller_name,
        web_base: state.settings().web_base.clone(),
        short_links_released: state.settings().released.contains(SHORT_LINKS_SURFACE),
        filter_person_id,
    })
}

fn is_possible_username(username: &str) -> bool {
    !username.is_empty() && username.trim() == username && !username.contains('\0')
}

fn caller_lookup_error(error: anyhow::Error) -> SpaceAccessError {
    match error.downcast::<CallerError>() {
        Ok(caller_error) => SpaceAccessError::Caller(caller_error),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(tenant_error) => SpaceAccessError::Tenant(tenant_error),
            Err(error) => SpaceAccessError::Internal(error),
        },
    }
}

type TargetParents = HashMap<Uuid, (Uuid, Option<Uuid>)>;

async fn read_erased_ids(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
    parents: &TargetParents,
) -> Result<HashSet<Uuid>, DbErr> {
    let mut scopes = request_scopes(request);
    for &(space_id, task_id) in parents.values() {
        scopes.push(Scope {
            kind: ScopeKind::Space,
            id: space_id,
        });
        if let Some(task_id) = task_id {
            scopes.push(Scope {
                kind: ScopeKind::Record,
                id: task_id,
            });
        }
    }
    let tombstones = covering_tombstones(connection, &scopes)
        .await
        .map_err(tombstone_read_error)?;
    let mut erased: HashSet<Uuid> = tombstones
        .into_iter()
        .filter(|tombstone| {
            matches!(
                tombstone.cause,
                ErasureCause::Erasure | ErasureCause::Removal
            )
        })
        .map(|tombstone| tombstone.scope.id)
        .collect();
    for (&target_id, &(space_id, task_id)) in parents {
        if erased.contains(&space_id) || task_id.is_some_and(|id| erased.contains(&id)) {
            erased.insert(target_id);
        }
    }
    Ok(erased)
}

fn request_scopes(request: &AuditNamesRequest<'_>) -> Vec<Scope> {
    let mut scopes = vec![Scope {
        kind: ScopeKind::Tenant,
        id: request.tenant_id,
    }];
    scopes.extend(request.space_ids.iter().copied().map(|id| Scope {
        kind: ScopeKind::Space,
        id,
    }));
    scopes.extend(request.tenant_ids.iter().copied().map(|id| Scope {
        kind: ScopeKind::Tenant,
        id,
    }));
    scopes.extend(request.file_ids.iter().copied().map(|id| Scope {
        kind: ScopeKind::File,
        id,
    }));
    for ids in [
        request.person_ids,
        request.agent_ids,
        request.token_ids,
        request.task_ids,
        request.knowledge_ids,
        request.request_ids,
    ] {
        scopes.extend(ids.iter().copied().map(|id| Scope {
            kind: ScopeKind::Record,
            id,
        }));
    }
    scopes.extend(request.extra_targets.iter().map(|&(kind, id)| Scope {
        kind: target_scope_kind(kind),
        id,
    }));
    scopes
}

async fn read_facts(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>, DbErr> {
    if event_ids.is_empty() {
        return Ok(HashMap::new());
    }
    moment_facts(connection, &FactsReader::Audit { tenant_id }, event_ids).await
}

async fn read_people(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<(HashMap<Uuid, String>, HashSet<Uuid>), DbErr> {
    if ids.is_empty() {
        return Ok((HashMap::new(), HashSet::new()));
    }
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let people = PersonRepository::builder()
        .connection(connection)
        .build()
        .by_ids(&tenant_id.to_string(), &ids)
        .await?;
    let former = people
        .iter()
        .filter(|person| person.removed_at.is_some())
        .map(|person| person.id)
        .collect();
    let names = people
        .into_iter()
        .map(|person| (person.id, person.name))
        .collect();
    Ok((names, former))
}

async fn read_space_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (String, String)>, DbErr> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, String, String)> = space::Entity::find()
        .select_only()
        .columns([space::Column::Id, space::Column::Name])
        .column(space_slug::Column::Slug)
        .join(JoinType::InnerJoin, space::Relation::SpaceSlug.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space::Column::Id.is_in(ids.iter().copied()))
        .filter(space_slug::Column::RetainedAt.is_null())
        .into_tuple()
        .all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, slug)| (id, (slug, name)))
        .collect())
}

async fn read_task_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
    targets: &mut HashMap<Uuid, AuditTargetName>,
    parents: &mut TargetParents,
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, Uuid, Uuid, String, i64, String)> = space_task::Entity::find()
        .select_only()
        .columns([
            space_task::Column::Id,
            space_task::Column::SpaceId,
            space_task::Column::RandomId,
            space_task::Column::Title,
            space_task::Column::Number,
            space_task::Column::LinkToken,
        ])
        .join(JoinType::InnerJoin, space_task::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_task::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, space_id, random_id, title, number, link_token) in rows {
        parents.insert(id, (space_id, None));
        targets.insert(
            id,
            AuditTargetName {
                public_id: Some(encode_task_id(random_id)),
                key: Some(format_key(KeyKind::Task, number)),
                name: Some(title),
                token: Some(link_token),
            },
        );
    }
    Ok(())
}

async fn read_knowledge_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
    targets: &mut HashMap<Uuid, AuditTargetName>,
    parents: &mut TargetParents,
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    type KnowledgeParentRow = (
        Uuid,
        Uuid,
        String,
        Option<String>,
        Option<String>,
        i64,
        Option<chrono::DateTime<chrono::FixedOffset>>,
        String,
    );
    let rows: Vec<KnowledgeParentRow> = space_knowledge::Entity::find()
        .select_only()
        .columns([
            space_knowledge::Column::Id,
            space_knowledge::Column::SpaceId,
            space_knowledge::Column::Path,
            space_knowledge::Column::DisplayName,
            space_knowledge::Column::DerivedDisplayName,
            space_knowledge::Column::Number,
            space_knowledge::Column::DeletedAt,
            space_knowledge::Column::LinkToken,
        ])
        .join(JoinType::InnerJoin, space_knowledge::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_knowledge::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, space_id, path, display_name, derived_display_name, number, deleted_at, link_token) in
        rows
    {
        parents.insert(id, (space_id, None));
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: Some(format_key(KeyKind::Knowledge, number)),
                name: Some(display_name_or_derived(
                    &path,
                    display_name.as_deref(),
                    derived_display_name.as_deref(),
                )),
                token: deleted_at.is_none().then_some(link_token),
            },
        );
    }
    Ok(())
}

type AuditFileRow = (
    Uuid,
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    Option<chrono::DateTime<chrono::FixedOffset>>,
    String,
);

async fn read_file_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
    targets: &mut HashMap<Uuid, AuditTargetName>,
    parents: &mut TargetParents,
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<AuditFileRow> = space_agent_file::Entity::find()
        .select_only()
        .columns([
            space_agent_file::Column::Id,
            space_agent_file::Column::SpaceId,
            space_agent_file::Column::TaskId,
            space_agent_file::Column::GoalId,
            space_agent_file::Column::KnowledgeId,
            space_agent_file::Column::FileName,
            space_agent_file::Column::LinkTitle,
            space_agent_file::Column::LinkAddress,
            space_agent_file::Column::Number,
            space_agent_file::Column::CompletedAt,
            space_agent_file::Column::LinkToken,
        ])
        .join(JoinType::InnerJoin, space_agent_file::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(published_attachment_condition())
        .filter(space_agent_file::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (
        id,
        space_id,
        task_id,
        goal_id,
        knowledge_id,
        file_name,
        link_title,
        link_address,
        number,
        completed_at,
        link_token,
    ) in rows
    {
        parents.insert(id, (space_id, task_id.or(goal_id).or(knowledge_id)));
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: Some(format_key(KeyKind::File, number)),
                name: file_name.or(link_title).or(link_address),
                token: completed_at.is_some().then_some(link_token),
            },
        );
    }
    Ok(())
}

async fn read_request_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
    targets: &mut HashMap<Uuid, AuditTargetName>,
    parents: &mut TargetParents,
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, Option<Uuid>, Option<i64>, String)> = space_person_request::Entity::find()
        .select_only()
        .columns([
            space_person_request::Column::Id,
            space_person_request::Column::SpaceId,
            space_person_request::Column::Number,
            space_person_request::Column::LinkToken,
        ])
        .filter(space_person_request::Column::TenantId.eq(tenant_id))
        .filter(space_person_request::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, space_id, number, token) in rows {
        if let Some(space_id) = space_id {
            parents.insert(id, (space_id, None));
        }
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: number.map(|number| format_key(KeyKind::Request, number)),
                name: None,
                token: Some(token),
            },
        );
    }
    Ok(())
}

async fn read_tenant_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    if !ids.contains(&tenant_id) {
        return Ok(HashMap::new());
    }
    let row: Option<(Uuid, String)> = space_tenant::Entity::find_by_id(tenant_id)
        .select_only()
        .columns([space_tenant::Column::Id, space_tenant::Column::Name])
        .into_tuple()
        .one(connection)
        .await?;
    Ok(row.into_iter().collect())
}
