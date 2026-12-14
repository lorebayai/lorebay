use std::collections::{BTreeMap, HashMap, HashSet};

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::SelectStatement;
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
use crate::events::{FactsReader, moment_facts};
use crate::{
    CallContext, CallTarget, Caller, CallerError, LibraryState, Tenant, TenantError, TenantKind,
    person_by_id, person_by_username, resolve_tenant_slug,
};

/// Caller authorization and tenant identity for reading or exporting the audit log.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditContext {
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub caller_person_id: Uuid,
    pub caller_name: String,
    pub web_base: String,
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
}

/// Live key, public identifier, and display name resolved for an audit entry target.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditTargetName {
    #[builder(default = None)]
    pub public_id: Option<String>,
    pub key: Option<String>,
    pub name: Option<String>,
}

/// Live object identities and retained moment facts for one page or chunk of audit entries.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditNames {
    pub people: HashMap<Uuid, String>,
    pub spaces: HashMap<Uuid, (String, String)>,
    pub targets: HashMap<Uuid, AuditTargetName>,
    pub tenants: HashMap<Uuid, String>,
    pub facts: HashMap<Uuid, BTreeMap<Uuid, String>>,
}

/// Resolves tenant and active link, then checks Host policy, `"read_audit_log"`, and filters inside `transaction`.
pub async fn check_audit_read(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    caller.person()?;
    let tenant = resolve_tenant_slug(transaction, slug).await?;
    if tenant.id != caller.tenant_id {
        return Err(TenantError::NotFound.into());
    }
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

/// Revalidates and locks caller/tenant in `(account, tenant, account_person)` order for CSV export writes.
pub async fn check_audit_export_write(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
    person_filter: Option<&str>,
) -> Result<(Caller, AuditContext), SpaceAccessError> {
    caller.person()?;
    let initial = resolve_tenant_slug(transaction, slug).await?;
    if initial.id != caller.tenant_id {
        return Err(TenantError::NotFound.into());
    }
    let refreshed = state
        .refresh_caller(transaction, caller)
        .await
        .map_err(refresh_error)?
        .ok_or(TenantError::NotFound)?;
    let context = check_audit_read(state, transaction, &refreshed, slug, person_filter).await?;
    Ok((refreshed, context))
}

/// Tenant-scoped active space membership subquery for `audit_event` visibility and hidden counts.
#[must_use]
pub fn active_member_space_subquery(tenant_id: Uuid, person_id: Uuid) -> SelectStatement {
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
        .into_query()
}

/// Batch-reads live people, space, target, tenant, and moment-fact names inside one read transaction.
pub async fn read_audit_names(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
) -> Result<AuditNames, DbErr> {
    let erased = read_erased_ids(connection, request).await?;
    if erased.contains(&request.tenant_id) {
        return Ok(AuditNames::default());
    }
    let people = read_people_names(connection, request.tenant_id, request.person_ids).await?;
    let mut spaces = read_space_names(connection, request.tenant_id, request.space_ids).await?;
    let mut targets = HashMap::new();
    read_task_names(
        connection,
        request.tenant_id,
        request.task_ids,
        &mut targets,
    )
    .await?;
    read_knowledge_names(
        connection,
        request.tenant_id,
        request.knowledge_ids,
        &mut targets,
    )
    .await?;
    read_file_names(
        connection,
        request.tenant_id,
        request.file_ids,
        &mut targets,
    )
    .await?;
    read_request_names(
        connection,
        request.tenant_id,
        request.request_ids,
        &mut targets,
    )
    .await?;
    let mut tenants = read_tenant_names(connection, request.tenant_id, request.tenant_ids).await?;
    let mut facts = read_facts(connection, request.tenant_id, request.event_ids).await?;

    spaces.retain(|id, _| !erased.contains(id));
    tenants.retain(|id, _| !erased.contains(id));
    for (id, target) in &mut targets {
        if erased.contains(id) {
            target.name = None;
        }
    }
    for names in facts.values_mut() {
        names.retain(|id, _| !erased.contains(id));
    }
    Ok(AuditNames {
        people,
        spaces,
        targets,
        tenants,
        facts,
    })
}

async fn build_audit_context(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    tenant: Tenant,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    let tenant_id = require_stored_id(&tenant.id)?;
    let tenant_name = tenant.name;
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
        Some(username) if !is_possible_username(username) => Some(None),
        Some(username) => Some(
            person_by_username(transaction, &caller.tenant_id, username)
                .await?
                .map(|person| require_stored_id(&person.id))
                .transpose()?,
        ),
        None => None,
    };
    Ok(AuditContext {
        tenant_id,
        tenant_name,
        caller_person_id,
        caller_name,
        web_base: state.settings().web_base.clone(),
        filter_person_id,
    })
}

fn is_possible_username(username: &str) -> bool {
    !username.is_empty() && username.trim() == username && !username.contains('\0')
}

fn refresh_error(error: anyhow::Error) -> SpaceAccessError {
    match error.downcast::<CallerError>() {
        Ok(caller_error) => SpaceAccessError::Caller(caller_error),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(tenant_error) => SpaceAccessError::Tenant(tenant_error),
            Err(error) => SpaceAccessError::Internal(error),
        },
    }
}

async fn read_erased_ids(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
) -> Result<HashSet<Uuid>, DbErr> {
    let mut scopes = vec![Scope {
        kind: ScopeKind::Tenant,
        id: request.tenant_id,
    }];
    scopes.extend(request.space_ids.iter().copied().map(|id| Scope {
        kind: ScopeKind::Space,
        id,
    }));
    for ids in [
        request.person_ids,
        request.task_ids,
        request.knowledge_ids,
        request.file_ids,
        request.request_ids,
        request.tenant_ids,
    ] {
        scopes.extend(ids.iter().copied().map(|id| Scope {
            kind: ScopeKind::Record,
            id,
        }));
    }
    let tombstones = covering_tombstones(connection, &scopes)
        .await
        .map_err(|error| DbErr::Custom(format!("{error:#}")))?;
    Ok(tombstones
        .into_iter()
        .filter(|tombstone| tombstone.cause == ErasureCause::Erasure)
        .map(|tombstone| tombstone.scope.id)
        .collect())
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

async fn read_people_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let string_ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let names = people_names(connection, &tenant_id.to_string(), &string_ids).await?;
    names
        .into_iter()
        .map(|(id, name)| Ok((require_stored_id(&id)?, name)))
        .collect()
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
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, Uuid, String, i64)> = space_task::Entity::find()
        .select_only()
        .columns([
            space_task::Column::Id,
            space_task::Column::RandomId,
            space_task::Column::Title,
            space_task::Column::Number,
        ])
        .join(JoinType::InnerJoin, space_task::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_task::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, random_id, title, number) in rows {
        targets.insert(
            id,
            AuditTargetName {
                public_id: Some(encode_task_id(random_id)),
                key: Some(format_key(KeyKind::Task, number)),
                name: Some(title),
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
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, String, Option<String>, i64)> = space_knowledge::Entity::find()
        .select_only()
        .columns([
            space_knowledge::Column::Id,
            space_knowledge::Column::Path,
            space_knowledge::Column::DisplayName,
            space_knowledge::Column::Number,
        ])
        .join(JoinType::InnerJoin, space_knowledge::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_knowledge::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, path, display_name, number) in rows {
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: Some(format_key(KeyKind::Knowledge, number)),
                name: Some(display_name_or_derived(&path, display_name.as_deref())),
            },
        );
    }
    Ok(())
}

async fn read_file_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    ids: &[Uuid],
    targets: &mut HashMap<Uuid, AuditTargetName>,
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, String, i64)> = space_agent_file::Entity::find()
        .select_only()
        .columns([
            space_agent_file::Column::Id,
            space_agent_file::Column::FileName,
            space_agent_file::Column::Number,
        ])
        .join(JoinType::InnerJoin, space_agent_file::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_agent_file::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, file_name, number) in rows {
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: Some(format_key(KeyKind::File, number)),
                name: Some(file_name),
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
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, i64)> = space_person_request::Entity::find()
        .select_only()
        .columns([
            space_person_request::Column::Id,
            space_person_request::Column::Number,
        ])
        .join(
            JoinType::InnerJoin,
            space_person_request::Relation::Space.def(),
        )
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_person_request::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, number) in rows {
        targets.insert(
            id,
            AuditTargetName {
                public_id: None,
                key: Some(format_key(KeyKind::Request, number)),
                name: None,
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
