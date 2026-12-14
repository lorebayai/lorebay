use std::collections::{BTreeMap, HashMap};

use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter, QuerySelect,
    RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::knowledge::display_name_or_derived;
use super::people::people_names;
use super::space_access::{SpaceAccessError, namespace_at};
use super::stored::require_stored_id;
use crate::entity::{
    space, space_agent_file, space_knowledge, space_person_request, space_slug, space_task,
    space_tenant,
};
use crate::events::{FactsReader, moment_facts};
use crate::repository::MemberRepository;
use crate::{CallTarget, Caller, LibraryState, person_by_username};

/// Caller authorization, tenant identity, and active space memberships for reading the audit log.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditContext {
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub caller_person_id: Uuid,
    pub caller_name: String,
    pub web_base: String,
    pub filter_person_id: Option<Option<Uuid>>,
    pub member_space_ids: Vec<Uuid>,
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

/// Live key and display name resolved for an audit entry target.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditTargetName {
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

/// Authorizes an audit log read through Core's caller policy and returns tenant context and member spaces.
pub async fn read_audit_context(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    person_filter: Option<&str>,
) -> Result<AuditContext, SpaceAccessError> {
    caller.person()?;
    state
        .run_read(
            caller,
            "list_audit_events",
            CallTarget::None,
            async |handle| {
                let namespace = namespace_at(state, caller, slug, handle).await?;
                if !namespace
                    .permissions
                    .iter()
                    .any(|permission| permission == "read_audit_log")
                {
                    return Err(SpaceAccessError::PermissionRequired);
                }
                let tenant_id = require_stored_id(&namespace.id)?;
                let caller_person_id = require_stored_id(caller.person_id())?;
                let caller_name = people_names(
                    handle.transaction(),
                    &caller.tenant_id,
                    &[caller.person_id().to_owned()],
                )
                .await?
                .remove(caller.person_id())
                .unwrap_or_default();
                let filter_person_id = match person_filter {
                    Some(username) => Some(
                        person_by_username(handle.transaction(), &caller.tenant_id, username)
                            .await?
                            .map(|person| require_stored_id(&person.id))
                            .transpose()?,
                    ),
                    None => None,
                };
                let memberships = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .memberships(caller.person_id(), None, None)
                    .await?;
                Ok(AuditContext {
                    tenant_id,
                    tenant_name: namespace.name,
                    caller_person_id,
                    caller_name,
                    web_base: state.settings().web_base.clone(),
                    filter_person_id,
                    member_space_ids: memberships.into_iter().map(|row| row.space_id).collect(),
                })
            },
        )
        .await
}

/// Batch-reads live people, space, target, tenant, and moment-fact names inside one read transaction.
pub async fn read_audit_names(
    connection: &impl ConnectionTrait,
    request: &AuditNamesRequest<'_>,
) -> Result<AuditNames, DbErr> {
    let people = read_people_names(connection, request.tenant_id, request.person_ids).await?;
    let spaces = read_space_names(connection, request.tenant_id, request.space_ids).await?;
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
    let tenants = read_tenant_names(connection, request.tenant_id, request.tenant_ids).await?;
    let facts = if request.event_ids.is_empty() {
        HashMap::new()
    } else {
        moment_facts(
            connection,
            &FactsReader::Audit {
                tenant_id: request.tenant_id,
            },
            request.event_ids,
        )
        .await?
    };
    Ok(AuditNames {
        people,
        spaces,
        targets,
        tenants,
        facts,
    })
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
    let rows: Vec<(Uuid, String, i64)> = space_task::Entity::find()
        .select_only()
        .columns([
            space_task::Column::Id,
            space_task::Column::Title,
            space_task::Column::Number,
        ])
        .join(JoinType::InnerJoin, space_task::Relation::Space.def())
        .filter(space::Column::TenantId.eq(tenant_id))
        .filter(space_task::Column::Id.is_in(ids.iter().copied()))
        .into_tuple()
        .all(connection)
        .await?;
    for (id, title, number) in rows {
        targets.insert(
            id,
            AuditTargetName {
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
