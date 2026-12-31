use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use icu_casemap::CaseMapper;
use lorebay_database::begin_read;
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_storage::{ErasureRegistry, PurgeClass, Scope, ScopeKind};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::sea_query::SelectStatement;
use sea_orm::{
    ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DbErr, IntoActiveModel, Set, SqlErr,
};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::space_person;
use crate::members::{depart_memberships, may_add_people_to};
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, MemberRepository, PeopleAfter, PeopleQuery, PersonListRow,
    PersonRepository, SpaceRepository,
};
use crate::{
    AgentDeparture, CallTarget, Caller, CallerError, FactName, LibraryState,
    MEMBER_FORMER_OWNER_RETURNED, OperationHandle, OrgRole, PersonAddOffer, PersonAddVia,
    TenantKind, Write, WriteOperation, WriteSubject, fold_letters, messages,
};

use super::pagination::{PageOptions, PageSizeError, cursor_binding, decode_keyset, encode_keyset};
use super::personal_context_erasure::{
    PersonalContextScope, erase_personal_context, has_owner_private_rows,
    unjournaled_person_personal_context_erasures,
};
use super::space_role_cap::{SpaceRoleCap, record_space_role_cap};
use super::spaces::{SpaceError, read_directory_space};
use super::tenants::{TenantError, lock_tenant_for_person_change, require_live_tenant};
use super::time::now_millis;

/// Maps a person ID string to `(display_name, former)`.
pub(super) type PeopleFlags = HashMap<String, (String, bool)>;

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum PersonError {
    #[error(transparent)]
    Access(#[from] crate::SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    IdTaken,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    InvalidCursor,
    InvalidFilter {
        field: &'static str,
        detail: Message,
    },
    InvalidGrants,
    InvalidName,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    NameTooLong(crate::OverLimit),
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    UsernameTaken,
}

impl PersonError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::IdTaken => "person.id_taken",
            Self::InvalidName | Self::InvalidGrants | Self::NameTooLong(_) => {
                "request.invalid_body"
            }
            Self::InvalidFilter { .. } => "validation.failed",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::NotFound => "person.not_found",
            Self::Tenant(error) => error.code(),
            Self::UsernameTaken => "person.username_taken",
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::IdTaken => message!(messages, "person-id-taken"),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidFilter { detail, .. } => detail.clone(),
            Self::InvalidGrants => message!(messages, "request-invalid-body-person-grants"),
            Self::InvalidName => message!(messages, "request-invalid-body-person-name"),
            Self::InvalidPageSize(error) => error.message(),
            Self::NameTooLong(length) => message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = MessageValue::Count(i64::try_from(length.limit).unwrap_or(i64::MAX)),
                actual = MessageValue::Count(i64::try_from(length.actual).unwrap_or(i64::MAX))
            ),
            Self::NotFound => message!(messages, "person-not-found"),
            Self::Tenant(error) => error.message(),
            Self::UsernameTaken => message!(messages, "core-person-username-taken"),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Person {
    pub id: String,
    pub tenant_id: String,
    pub username: String,
    pub name: String,
    pub created_at: i64,
    pub removed_at: Option<i64>,
    pub left: bool,
    pub grants: super::PersonGrants,
    pub space_role_cap: Option<SpaceRoleCap>,
}

impl From<space_person::Model> for Person {
    fn from(model: space_person::Model) -> Self {
        let space_role_cap = SpaceRoleCap::of(&model);
        let grants = super::PersonGrants::from(&model);
        Self {
            id: model.id.to_string(),
            tenant_id: model.tenant_id.to_string(),
            username: model.username,
            name: model.name,
            created_at: wire_time(model.created_at),
            removed_at: model.removed_at.map(wire_time),
            left: model.left,
            grants,
            space_role_cap,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoleChange {
    Changed { before: OrgRole, after: OrgRole },
    Unchanged,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonChange {
    pub details: PersonDetails,
    pub role: RoleChange,
}

#[derive(Clone, Debug)]
pub struct PersonDetails {
    username: String,
    name: String,
}

impl PersonDetails {
    pub fn new(username: String, name: String) -> Result<Self, PersonError> {
        if [&username, &name]
            .into_iter()
            .any(|value| value.is_empty() || value.trim() != value || value.contains('\0'))
        {
            return Err(PersonError::InvalidName);
        }
        Ok(Self { username, name })
    }
}

/// Whether two display names name one person: only case is ignored, so accents still differ.
pub fn same_person_name(first: &str, second: &str) -> bool {
    let caseless = CaseMapper::new();
    caseless.fold_string(first) == caseless.fold_string(second)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PeopleSort {
    #[default]
    Name,
    Role,
}

impl PeopleSort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Role => "role",
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PeopleListOptions {
    #[builder(default = false)]
    pub former: bool,
    #[builder(default = None)]
    pub find: Option<String>,
    #[builder(default = None)]
    pub role: Option<OrgRole>,
    #[builder(default = None)]
    pub person_ids: Option<BTreeSet<Uuid>>,
    #[builder(default = PeopleSort::Name)]
    pub sort: PeopleSort,
    /// A space, by ID or slug: a caller who may add people to it gets the directory's caps.
    #[builder(default = None)]
    pub space: Option<String>,
    pub page: PageOptions,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListedPerson {
    pub person: Person,
    pub role: Option<String>,
}

impl From<PersonListRow> for ListedPerson {
    fn from(row: PersonListRow) -> Self {
        Self::builder()
            .person(Person {
                id: row.id.to_string(),
                tenant_id: row.tenant_id.to_string(),
                username: row.username,
                name: row.name,
                created_at: wire_time(row.created_at),
                removed_at: row.removed_at.map(wire_time),
                left: row.left,
                grants: super::PersonGrants {
                    takes_ownerless: row.takes_ownerless,
                    reach: row.reach,
                },
                space_role_cap: SpaceRoleCap::from_stored(
                    row.space_role_cap.as_deref(),
                    row.space_role_cap_set_by.as_deref(),
                ),
            })
            .role(row.role)
            .build()
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListedPeoplePage {
    pub items: Vec<ListedPerson>,
    pub total: u64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListedDirectoryPerson {
    pub person: Person,
    pub role: Option<String>,
    pub agents: u64,
    /// Present only for an org admin or their agent.
    #[builder(default = None)]
    pub grants: Option<super::PersonGrants>,
}

/// Whether a directory page carries people's Space-role caps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceRoleCaps {
    Hidden,
    Shown,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListedDirectoryPage {
    pub items: Vec<ListedDirectoryPerson>,
    pub total: u64,
    pub next_cursor: Option<String>,
    pub space_role_caps: SpaceRoleCaps,
}

impl SpaceRoleCaps {
    /// A cap as an answer carries it: `None` leaves the field out.
    pub fn field<T>(self, cap: Option<T>) -> Option<Option<T>> {
        (self == Self::Shown).then_some(cap)
    }
}

impl RoleChange {
    /// A missing or repeated role has no delta, including in an Entitlements preview.
    pub fn between(current: OrgRole, proposed: Option<OrgRole>) -> Self {
        match proposed {
            Some(after) if after != current => Self::Changed {
                before: current,
                after,
            },
            _ => Self::Unchanged,
        }
    }
}

/// The product supplies a stable person ID; re-adding a removed person restores only their record, resets `created_at` and clears `left`.
/// A returning person keeps their name and takes the given username; removal keeps historical names.
pub async fn add_person(
    write: &mut Write<'_>,
    tenant: &str,
    kind: TenantKind,
    id: &str,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    write.begin_server_operation()?;
    write.check_tenant(tenant)?;
    let target = PersonAddTarget::builder()
        .tenant(tenant)
        .kind(kind)
        .id(id)
        .build();
    add_person_in_tenant(write, target, input).await
}

/// Adds or restores a target person in the caller's tenant, authorizing and recording the acting person.
/// The Host checks the actor's permission to add the target before calling this entry.
pub async fn add_person_for(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    input: PersonDetails,
    offer: PersonAddOffer,
) -> Result<Person, PersonError> {
    if matches!(offer.via, PersonAddVia::SetupLink { .. }) {
        return Err(anyhow::anyhow!("Use add_person_from_setup_link for setup-link joins").into());
    }
    add_person_with_subject(
        write,
        caller,
        id,
        input,
        Some(WriteSubject::AddPerson(offer)),
    )
    .await
}

/// Adds or restores a person as an approved `add_person` ask's own change, in the approval's write.
pub async fn add_person_approved(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    if write.current_operation() != Some(WriteOperation::AddPerson) {
        return Err(anyhow::anyhow!("Only an approved add_person ask adds a person here").into());
    }
    write.check_tenant(&caller.tenant_id)?;
    let target = PersonAddTarget::builder()
        .tenant(caller.tenant_id.as_str())
        .kind(caller.tenant_kind)
        .id(id)
        .build();
    add_person_in_tenant(write, target, input).await
}

/// Adds the joiner under the verified setup-link offer supplied by the server layer.
pub async fn add_person_from_setup_link(
    write: &mut Write<'_>,
    caller: &Caller,
    input: PersonDetails,
    offer: PersonAddOffer,
) -> Result<Person, PersonError> {
    if !matches!(offer.via, PersonAddVia::SetupLink { .. }) {
        return Err(anyhow::anyhow!("A setup-link join requires its verified offer").into());
    }
    add_person_with_subject(
        write,
        caller,
        caller.person_id(),
        input,
        Some(WriteSubject::AddPerson(offer)),
    )
    .await
}

/// Products authorize this feed operation and commit their own effects in the handed transaction.
pub async fn change_person(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    change_person_with_role(
        write,
        tenant,
        id,
        PersonChange {
            details: input,
            role: RoleChange::Unchanged,
        },
    )
    .await
}

/// Changes the person and their org role as the server, with no caller; a role delta records `before.role`/`after.role`.
pub async fn change_person_with_role(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
    mut change: PersonChange,
) -> Result<Person, PersonError> {
    if let RoleChange::Changed { before, after } = change.role {
        change.role = RoleChange::between(before, Some(after));
    }
    write.begin_server_operation()?;
    change_person_in_tenant(write, tenant, id, change).await
}

/// Authorizes the caller and changes the person in the caller's tenant.
pub async fn change_person_as(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    mut change: PersonChange,
) -> Result<Person, PersonError> {
    if let RoleChange::Changed { before, after } = change.role {
        change.role = RoleChange::between(before, Some(after));
    }
    write
        .begin_operation_on(
            caller,
            WriteOperation::ChangePerson,
            CallTarget::None,
            Some(WriteSubject::PersonChange {
                person_id: id,
                role: change.role,
            }),
        )
        .await??;
    caller.person()?;
    change_person_approved(write, caller, id, change).await
}

/// Applies a person change after its control Approval has authorized the current operation.
pub async fn change_person_approved(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    change: PersonChange,
) -> Result<Person, PersonError> {
    if write.current_operation() != Some(WriteOperation::ChangePerson) {
        return Err(anyhow::anyhow!("person change was not authorized").into());
    }
    change_person_in_tenant(write, &caller.tenant_id, id, change).await
}

/// Locks the person before any removal effects; the product removes its rows before committing.
pub async fn remove_person(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
) -> Result<Person, PersonError> {
    write.begin_task_time(WriteOperation::RemovePerson)?;
    remove_person_in_tenant(write, tenant, id, Departure::Removed).await
}

/// Locks the person before any departure effects, marking the departure as `left`.
pub async fn leave_person(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
) -> Result<Person, PersonError> {
    write.begin_task_time(WriteOperation::RemovePerson)?;
    remove_person_in_tenant(write, tenant, id, Departure::Left).await
}

/// Authorizes the caller and removes the person in the caller's tenant, marking self-removal as `left`.
pub async fn remove_person_as(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
) -> Result<Person, PersonError> {
    write
        .begin_operation_on(
            caller,
            WriteOperation::RemovePerson,
            CallTarget::None,
            Some(WriteSubject::Person(id)),
        )
        .await??;
    caller.person()?;
    remove_person_approved(write, caller, id).await
}

/// Applies a person removal after its control Approval has authorized the current operation.
pub async fn remove_person_approved(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
) -> Result<Person, PersonError> {
    if write.current_operation() != Some(WriteOperation::RemovePerson) {
        return Err(anyhow::anyhow!("person removal was not authorized").into());
    }
    let departure = if caller.person_id == id {
        Departure::Left
    } else {
        Departure::Removed
    };
    remove_person_in_tenant(write, &caller.tenant_id, id, departure).await
}

/// Checks stored credential identity without granting tenant access or returning person data.
pub async fn person_matches_identity<C: ConnectionTrait>(
    connection: &C,
    id: &str,
    username: Option<&str>,
) -> Result<bool, DbErr> {
    PersonRepository::builder()
        .connection(connection)
        .build()
        .identity_matches(id, username)
        .await
}

/// Includes removed people so a product can synchronize its source without losing identity.
pub async fn people_in_tenant<'a>(
    connection: impl Into<DatabaseExecutor<'a>>,
    tenant: &str,
) -> Result<Vec<Person>, TenantError> {
    let connection = &person_read_connection(connection.into(), tenant).await?;
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .all(tenant)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Includes removed people for historical attribution and the product's active-person check.
pub async fn person_by_id<'a>(
    connection: impl Into<DatabaseExecutor<'a>>,
    tenant: &str,
    id: &str,
) -> Result<Option<Person>, TenantError> {
    let connection = &person_read_connection(connection.into(), tenant).await?;
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .by_id(tenant, id)
        .await?
        .map(Into::into))
}

/// Prefers the active holder, otherwise returns only an unambiguous historical identity.
pub async fn person_by_username<'a>(
    connection: impl Into<DatabaseExecutor<'a>>,
    tenant: &str,
    username: &str,
) -> Result<Option<Person>, TenantError> {
    let connection = &person_read_connection(connection.into(), tenant).await?;
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .by_username(tenant, username)
        .await?
        .map(Into::into))
}

/// Resolves only the active holder; removed people cannot sign in or join a space.
pub async fn active_person_by_username<'a>(
    connection: impl Into<DatabaseExecutor<'a>>,
    tenant: &str,
    username: &str,
) -> Result<Option<Person>, TenantError> {
    let connection = &person_read_connection(connection.into(), tenant).await?;
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .active_by_username(tenant, username)
        .await?
        .map(Into::into))
}

async fn person_read_connection<'a>(
    connection: DatabaseExecutor<'a>,
    tenant: &str,
) -> Result<DatabaseExecutor<'a>, TenantError> {
    let connection = match connection {
        DatabaseExecutor::Connection(pool) => {
            DatabaseExecutor::OwnedTransaction(begin_read(pool).await?)
        }
        transaction => transaction,
    };
    require_live_tenant(&connection, tenant).await?;
    Ok(connection)
}

fn person_update_error(error: DbErr) -> PersonError {
    match error.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(_)) => PersonError::UsernameTaken,
        _ => PersonError::Database(error),
    }
}

/// Lists people in the caller's tenant using `role_source` (projecting `person_id` and `role`, at most one row per person).
/// Returns each Space-role cap as stored and ignores `PeopleListOptions::space`.
pub async fn list_people(
    state: &LibraryState,
    caller: &Caller,
    options: PeopleListOptions,
    role_source: SelectStatement,
) -> Result<ListedPeoplePage, PersonError> {
    let largest = state.settings().core.pages.largest;
    let prepared = prepare_people_page(caller, options, largest, state.settings().core.filter_ids)?;
    state
        .run_read(caller, "list_people", CallTarget::None, async |handle| {
            run_people_page(handle.transaction(), caller, prepared, Some(role_source)).await
        })
        .await
}

/// Lists tenant people with Host-provided roles and live agent counts; hidden caps come back empty.
pub async fn list_directory_people(
    state: &LibraryState,
    caller: &Caller,
    options: PeopleListOptions,
) -> Result<ListedDirectoryPage, PersonError> {
    let largest = state.settings().core.pages.largest;
    let prepared = prepare_people_page(caller, options, largest, state.settings().core.filter_ids)?;
    state
        .run_read(caller, "list_people", CallTarget::None, async |handle| {
            let tenant_id = require_stored_id(&caller.tenant_id)?;
            let space = prepared.options.space.clone();
            if let Some(space) = space.as_deref() {
                require_visible_space(state, handle, caller, space).await?;
            }
            let space_role_caps =
                visible_space_role_caps(state, handle, caller, space.as_deref()).await?;
            let page = run_people_page(
                handle.transaction(),
                caller,
                prepared,
                state.tenant_roles_select(tenant_id),
            )
            .await?;
            let sponsor_ids = page
                .items
                .iter()
                .map(|item| require_stored_id(&item.person.id))
                .collect::<Result<Vec<_>, _>>()?;
            let counts = state
                .sponsored_agent_counts(handle.transaction(), tenant_id, &sponsor_ids)
                .await?;
            let items = page
                .items
                .into_iter()
                .zip(sponsor_ids)
                .map(|(mut item, id)| {
                    if space_role_caps == SpaceRoleCaps::Hidden {
                        item.person.space_role_cap = None;
                    }
                    ListedDirectoryPerson::builder()
                        .grants(visible_grants(caller, &item.person))
                        .person(item.person)
                        .role(item.role)
                        .agents(counts.get(&id).copied().unwrap_or(0))
                        .build()
                })
                .collect::<Vec<_>>();
            Ok(ListedDirectoryPage::builder()
                .items(items)
                .total(page.total)
                .next_cursor(page.next_cursor)
                .space_role_caps(space_role_caps)
                .build())
        })
        .await
}

async fn require_visible_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
) -> Result<(), PersonError> {
    match read_directory_space(state, handle, caller, space, false).await {
        Ok(_) => Ok(()),
        Err(SpaceError::Access(error)) => Err(error.into()),
        Err(error) => Err(anyhow::Error::from(error).into()),
    }
}

/// Org admins and their agents see every cap; anyone else only through a space they may add to.
async fn visible_space_role_caps(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: Option<&str>,
) -> Result<SpaceRoleCaps, PersonError> {
    if caller.tenant_kind == TenantKind::Personal {
        return Ok(SpaceRoleCaps::Hidden);
    }
    if caller.org_role == Some(OrgRole::Admin) {
        return Ok(SpaceRoleCaps::Shown);
    }
    let Some(space) = space else {
        return Ok(SpaceRoleCaps::Hidden);
    };
    let may_add = may_add_people_to(state, handle, caller, space)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(if may_add {
        SpaceRoleCaps::Shown
    } else {
        SpaceRoleCaps::Hidden
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PreparedPeoplePage {
    options: PeopleListOptions,
    find: Option<String>,
    binding: CursorBinding,
    after: Option<PeopleAfter>,
}

fn prepare_people_page(
    caller: &Caller,
    options: PeopleListOptions,
    largest: u16,
    filter_ids: usize,
) -> Result<PreparedPeoplePage, PersonError> {
    options.page.validate(largest)?;
    if options
        .person_ids
        .as_ref()
        .is_some_and(|ids| ids.len() > filter_ids)
    {
        return Err(PersonError::InvalidFilter {
            field: "person_id",
            detail: message!(
                messages,
                "core-validation-failed-people-filter-ids",
                max = MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
            ),
        });
    }
    let find = options
        .find
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let binding = people_cursor_binding(caller, &options, find.as_deref())?;
    let after = decode_people_after(&binding, options.page.cursor.as_deref(), options.sort)?;
    Ok(PreparedPeoplePage::builder()
        .options(options)
        .find(find)
        .binding(binding)
        .after(after)
        .build())
}

async fn run_people_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    prepared: PreparedPeoplePage,
    role_source: Option<SelectStatement>,
) -> Result<ListedPeoplePage, PersonError> {
    require_live_tenant(transaction, &caller.tenant_id).await?;
    let PreparedPeoplePage {
        options,
        find,
        binding,
        after,
    } = prepared;
    let page_size = options.page.page_size;
    let page = PersonRepository::builder()
        .connection(transaction)
        .build()
        .query_page(
            PeopleQuery::builder()
                .tenant(caller.tenant_id.as_str())
                .former(options.former)
                .find(find.as_deref())
                .role(options.role)
                .person_ids(options.person_ids.as_ref())
                .sort(options.sort)
                .after(after)
                .limit(page_size + 1)
                .role_source(role_source)
                .build(),
        )
        .await?;
    let mut rows = page.items;
    let more = rows.len() as u64 > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| encode_people_after(&binding, options.sort, row));
    Ok(ListedPeoplePage::builder()
        .items(rows.into_iter().map(Into::into).collect::<Vec<_>>())
        .total(page.total)
        .next_cursor(next_cursor)
        .build())
}

fn visible_grants(caller: &Caller, person: &Person) -> Option<super::PersonGrants> {
    let org_admin =
        caller.tenant_kind == TenantKind::Org && caller.org_role == Some(OrgRole::Admin);
    org_admin.then(|| person.grants.clone())
}

fn people_cursor_binding(
    caller: &Caller,
    options: &PeopleListOptions,
    find: Option<&str>,
) -> Result<CursorBinding, PersonError> {
    let scope_ids: Option<Vec<String>> = options
        .person_ids
        .as_ref()
        .map(|ids| ids.iter().map(Uuid::to_string).collect());
    let scope = serde_json::to_string(&(
        &caller.tenant_id,
        options.former,
        find,
        options.role.map(OrgRole::as_str),
        scope_ids,
        options.sort.as_str(),
    ))
    .map_err(anyhow::Error::from)?;
    Ok(cursor_binding(
        format!("people:{}", sha256_hex(&scope)),
        3,
        caller,
    ))
}

fn decode_people_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
    sort: PeopleSort,
) -> Result<Option<PeopleAfter>, PersonError> {
    let Some(position) = decode_keyset(binding, cursor, PersonError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(text) = position.sort_key else {
        return Err(PersonError::InvalidCursor);
    };
    match sort {
        PeopleSort::Name if !text.contains('\0') => Ok(Some(PeopleAfter::Name {
            name: text,
            id: position.id,
        })),
        PeopleSort::Role => {
            let Some((rank, name)) = text.split_once(':') else {
                return Err(PersonError::InvalidCursor);
            };
            let rank = match rank {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                _ => return Err(PersonError::InvalidCursor),
            };
            if name.contains('\0') {
                return Err(PersonError::InvalidCursor);
            }
            Ok(Some(PeopleAfter::Role {
                rank,
                name: name.to_owned(),
                id: position.id,
            }))
        }
        PeopleSort::Name => Err(PersonError::InvalidCursor),
    }
}

fn encode_people_after(binding: &CursorBinding, sort: PeopleSort, row: &PersonListRow) -> String {
    let key = match sort {
        PeopleSort::Name => row.name_folded.clone(),
        PeopleSort::Role => {
            let rank = match row.role.as_deref() {
                Some("admin") => 0,
                Some("member") => 1,
                _ => 2,
            };
            format!("{rank}:{}", row.name_folded)
        }
    };
    encode_keyset(binding, SortKey::Text(key), row.id)
}

/// Reads retained display names for IDs in one tenant, for a Host's event facts.
pub async fn people_names<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    ids: &[String],
) -> Result<HashMap<String, String>, DbErr> {
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .by_ids(tenant, ids)
        .await?
        .into_iter()
        .map(|person| (person.id.to_string(), person.name))
        .collect())
}

/// Reads retained display names and whether each person has left the tenant.
pub(crate) async fn people_with_former<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    ids: &[String],
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    Ok(PersonRepository::builder()
        .connection(connection)
        .build()
        .by_ids(tenant, ids)
        .await?
        .into_iter()
        .map(|person| {
            (
                person.id.to_string(),
                (person.name, person.removed_at.is_some()),
            )
        })
        .collect())
}

/// Each person's name, and the IDs of those who have left the tenant.
pub(crate) async fn names_and_former<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    ids: &[String],
) -> Result<(HashMap<String, String>, HashSet<String>), DbErr> {
    let people = people_with_former(connection, tenant, ids).await?;
    let former = people
        .iter()
        .filter(|(_, (_, former))| *former)
        .map(|(id, _)| id.clone())
        .collect();
    let names = people
        .into_iter()
        .map(|(id, (name, _))| (id, name))
        .collect();
    Ok((names, former))
}

/// The display name and username of each person in the tenant, without former members.
pub async fn active_person_names<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
) -> Result<Vec<(String, String)>, DbErr> {
    PersonRepository::builder()
        .connection(connection)
        .build()
        .active_names(tenant)
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonAddTarget<'a> {
    tenant: &'a str,
    kind: TenantKind,
    id: &'a str,
    #[builder(default = None)]
    setup_link: Option<Uuid>,
}

async fn add_person_with_subject(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    input: PersonDetails,
    subject: Option<WriteSubject<'_>>,
) -> Result<Person, PersonError> {
    write
        .begin_operation_on(caller, WriteOperation::AddPerson, CallTarget::None, subject)
        .await??;
    caller.person()?;
    write.check_tenant(&caller.tenant_id)?;
    let setup_link = match subject {
        Some(WriteSubject::AddPerson(offer)) => match offer.via {
            PersonAddVia::SetupLink { id, .. } => Some(id),
            PersonAddVia::Caller | PersonAddVia::Server => None,
        },
        Some(
            WriteSubject::Account(_)
            | WriteSubject::ControlOperation { .. }
            | WriteSubject::Person(_)
            | WriteSubject::PersonChange { .. }
            | WriteSubject::SpaceRoleCap { .. }
            | WriteSubject::SpaceVisibility(_)
            | WriteSubject::Tenant(_),
        )
        | None => None,
    };
    let target = PersonAddTarget::builder()
        .tenant(caller.tenant_id.as_str())
        .kind(caller.tenant_kind)
        .id(id)
        .setup_link(setup_link)
        .build();
    add_person_in_tenant(write, target, input).await
}

async fn add_person_in_tenant(
    write: &mut Write<'_>,
    PersonAddTarget {
        tenant,
        kind,
        id,
        setup_link,
    }: PersonAddTarget<'_>,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    let target = lock_tenant_for_person_change(write.transaction(), tenant).await?;
    let repository = PersonRepository::builder()
        .connection(write.transaction())
        .build();
    if kind == TenantKind::Personal
        && repository
            .all(tenant)
            .await?
            .iter()
            .any(|person| Some(person.id) != stored_id(id))
    {
        return Err(TenantError::PersonalNamespace { name: target.name }.into());
    }
    if let Some(existing) = repository.lock_by_id(tenant, id).await? {
        return add_existing_person(write, existing, input, setup_link).await;
    }
    if repository
        .active_by_username(tenant, &input.username)
        .await?
        .is_some()
    {
        return Err(PersonError::UsernameTaken);
    }
    let model = space_person::Model {
        id: require_stored_id(id)?,
        tenant_id: require_stored_id(tenant)?,
        username: input.username,
        name_folded: fold_letters(&input.name),
        name: input.name,
        created_at: stored_time(now_millis()?)?,
        removed_at: None,
        left: false,
        context_owner: Uuid::now_v7(),
        takes_ownerless: None,
        reach: false,
        space_role_cap: None,
        space_role_cap_set_by: None,
    };
    if repository.insert(model.clone().into_active_model()).await? == 0 {
        return Err(
            if repository
                .active_by_username(tenant, &model.username)
                .await?
                .is_some()
            {
                PersonError::UsernameTaken
            } else {
                PersonError::IdTaken
            },
        );
    }
    record_person_add(write, &model, setup_link, false);
    Ok(model.into())
}

async fn add_existing_person(
    write: &mut Write<'_>,
    existing: space_person::Model,
    input: PersonDetails,
    setup_link: Option<Uuid>,
) -> Result<Person, PersonError> {
    let active = existing.removed_at.is_none();
    // Renames skip removed people, so a returning person may come back under a newer username.
    if existing.name != input.name || (active && existing.username != input.username) {
        return Err(PersonError::IdTaken);
    }
    if active {
        write.finish_without_record();
        return Ok(existing.into());
    }
    let repository = PersonRepository::builder()
        .connection(write.transaction())
        .build();
    let model = restore_person(&repository, existing, input.username).await?;
    record_person_add(write, &model, setup_link, true);
    let tenant = model.tenant_id.to_string();
    let spaces = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .take_former_private_owner_spaces(model.tenant_id, model.id)
        .await?;
    if setup_link.is_some() {
        write.set_former_owner_returns(model.id, spaces);
    } else {
        emit_former_owner_returns(write, &tenant, model.id, &spaces).await?;
    }
    Ok(model.into())
}

pub(crate) async fn emit_former_owner_returns(
    write: &mut Write<'_>,
    tenant: &str,
    person_id: Uuid,
    spaces: &[Uuid],
) -> Result<bool, DbErr> {
    let Ok(tenant_id) = require_stored_id(tenant) else {
        return Ok(false);
    };
    let mut notices = Vec::new();
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    for &space_id in spaces {
        let owners = members
            .active_owner_ids(tenant_id, space_id, person_id)
            .await?;
        if !owners.is_empty() {
            notices.push((space_id, owners));
        }
    }
    let emitted = !notices.is_empty();
    for (space_id, owners) in notices {
        write
            .mark_space_open(space_id)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        write.record_kind_metadata(
            WriteOperation::AddMember,
            MEMBER_FORMER_OWNER_RETURNED,
            tenant,
            (
                vec![object_refs("person", person_id, Some(space_id))],
                [("recipients".to_owned(), serde_json::json!(owners))].into(),
            ),
        );
    }
    Ok(emitted)
}

async fn restore_person<C: ConnectionTrait>(
    repository: &PersonRepository<'_, C>,
    person: space_person::Model,
    username: String,
) -> Result<space_person::Model, PersonError> {
    let mut model = person.into_active_model();
    model.created_at = Set(stored_time(now_millis()?)?);
    model.removed_at = Set(None);
    model.left = Set(false);
    clear_person_access(&mut model);
    model.username = Set(username);
    model.context_owner = Set(Uuid::now_v7());
    repository.update(model).await.map_err(person_update_error)
}

#[derive(Clone, Copy)]
enum Departure {
    Left,
    Removed,
}

async fn change_person_in_tenant(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
    change: PersonChange,
) -> Result<Person, PersonError> {
    write.check_tenant(tenant)?;
    lock_tenant_for_person_change(write.transaction(), tenant).await?;
    let repository = PersonRepository::builder()
        .connection(write.transaction())
        .build();
    let person = repository
        .lock_by_id(tenant, id)
        .await?
        .ok_or(PersonError::NotFound)?;
    if person.removed_at.is_some() {
        write.finish_without_record();
        return Ok(person.into());
    }
    if let Some(other) = repository
        .active_by_username(tenant, &change.details.username)
        .await?
        && Some(other.id) != stored_id(id)
    {
        return Err(PersonError::UsernameTaken);
    }
    let details_unchanged =
        person.username == change.details.username && person.name == change.details.name;
    let model = if details_unchanged {
        if change.role == RoleChange::Unchanged {
            write.finish_person_unchanged(tenant, id);
            return Ok(person.into());
        }
        person
    } else {
        let mut model = person.into_active_model();
        model.username = Set(change.details.username);
        model.name_folded = Set(fold_letters(&change.details.name));
        model.name = Set(change.details.name);
        repository
            .update(model)
            .await
            .map_err(person_update_error)?
    };
    record_person_change(write, &model, change.role);
    Ok(model.into())
}

async fn remove_person_in_tenant(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
    departure: Departure,
) -> Result<Person, PersonError> {
    write.check_tenant(tenant)?;
    lock_tenant_for_person_change(write.transaction(), tenant).await?;
    let repository = PersonRepository::builder()
        .connection(write.transaction())
        .build();
    let person = repository
        .lock_by_id(tenant, id)
        .await?
        .ok_or(PersonError::NotFound)?;
    let tenant_id = require_stored_id(tenant)?;
    if person.removed_at.is_some() {
        KnowledgeProposalRepository::builder()
            .connection(write.transaction())
            .build()
            .clear_held_edits_in_tenant(tenant_id, person.id)
            .await?;
        let pending_erasures =
            unjournaled_person_personal_context_erasures(write.transaction(), tenant_id, person.id)
                .await
                .map_err(anyhow::Error::from)?;
        for record in pending_erasures {
            write.record_erasure(record);
        }
        write.finish_without_record();
        return Ok(person.into());
    }
    let retired_owner = person.context_owner;
    let registry = prepare_owner_erasure(write, tenant_id, retired_owner).await?;
    let model = mark_person_removed(write, person, departure).await?;
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_held_edits_in_tenant(tenant_id, model.id)
        .await?;
    if let Some(registry) = registry {
        record_owner_erasure(write, &registry, (tenant_id, model.id, retired_owner)).await?;
    }
    let effects = depart_memberships(
        write,
        tenant,
        id,
        if matches!(departure, Departure::Left) {
            "person_left"
        } else {
            "person_removed"
        },
    )
    .await?;
    record_person_removal(write, tenant, model.id, &effects).await?;
    Ok(model.into())
}

async fn record_person_removal(
    write: &mut Write<'_>,
    tenant: &str,
    person_id: Uuid,
    effects: &AgentDeparture,
) -> Result<(), PersonError> {
    let facts = removal_space_facts(
        write.transaction(),
        tenant,
        effects,
        &write.state().settings().catalogs,
    )
    .await?;
    write.record_metadata_with_names(
        WriteOperation::RemovePerson,
        tenant,
        (
            vec![object_refs("person", person_id, None)],
            effects.org_removal_metadata(),
        ),
        facts,
    );
    write.record_departure(effects)?;
    Ok(())
}

async fn removal_space_facts(
    transaction: &DatabaseTransaction,
    tenant: &str,
    effects: &AgentDeparture,
    catalogs: &Catalogs,
) -> Result<BTreeMap<Uuid, FactName>, PersonError> {
    let ids: Vec<Uuid> = effects
        .removal_task_keys
        .iter()
        .filter_map(|item| require_stored_id(&item.space_id).ok())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .identities(tenant, &ids, catalogs)
        .await?;
    Ok(spaces
        .into_iter()
        .map(|(id, space)| {
            (
                id,
                FactName {
                    name: space.name,
                    scopes: vec![Scope {
                        kind: ScopeKind::Space,
                        id,
                    }],
                },
            )
        })
        .collect())
}

async fn mark_person_removed(
    write: &mut Write<'_>,
    person: space_person::Model,
    departure: Departure,
) -> Result<space_person::Model, PersonError> {
    let before_grants = super::PersonGrants::from(&person);
    let before_cap = SpaceRoleCap::of(&person);
    let mut model = person.into_active_model();
    clear_person_access(&mut model);
    model.removed_at = Set(Some(stored_time(now_millis()?)?));
    model.left = Set(matches!(departure, Departure::Left));
    model.context_owner = Set(Uuid::now_v7());
    let model = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let cleared = super::PersonGrants::default();
    if before_grants != cleared {
        super::person_grants::record_grants(write, &model, before_grants, cleared);
    }
    if let Some(cap) = &before_cap {
        record_space_role_cap(write, &model, Some(cap), None);
    }
    Ok(model)
}

fn clear_person_access(model: &mut space_person::ActiveModel) {
    model.takes_ownerless = Set(None);
    model.reach = Set(false);
    model.space_role_cap = Set(None);
    model.space_role_cap_set_by = Set(None);
}

async fn prepare_owner_erasure(
    write: &Write<'_>,
    tenant_id: Uuid,
    retired_owner: Uuid,
) -> Result<Option<ErasureRegistry>, PersonError> {
    if !has_owner_private_rows(write.transaction(), tenant_id, retired_owner).await? {
        return Ok(None);
    }
    Ok(Some(write.personal_context_erasure()?.registry().clone()))
}

async fn record_owner_erasure(
    write: &mut Write<'_>,
    registry: &ErasureRegistry,
    (tenant_id, person_id, retired_owner): (Uuid, Uuid, Uuid),
) -> Result<(), PersonError> {
    let record = erase_personal_context(
        write.transaction(),
        registry,
        &[PersonalContextScope::Owner {
            id: retired_owner,
            tenant_id,
            person_id,
        }],
        PurgeClass::Hour,
    )
    .await
    .map_err(anyhow::Error::from)?;
    write.record_erasure(record);
    Ok(())
}

fn record_person_change(write: &mut Write<'_>, model: &space_person::Model, role: RoleChange) {
    let metadata = match role {
        RoleChange::Changed { before, after } => [
            (
                "before".to_owned(),
                serde_json::json!({"role": before.as_str()}),
            ),
            (
                "after".to_owned(),
                serde_json::json!({"role": after.as_str()}),
            ),
        ]
        .into(),
        RoleChange::Unchanged => Default::default(),
    };
    write.record_metadata(
        WriteOperation::ChangePerson,
        &model.tenant_id.to_string(),
        vec![object_refs("person", model.id, None)],
        metadata,
    );
}

fn record_person_add(
    write: &mut Write<'_>,
    model: &space_person::Model,
    setup_link: Option<Uuid>,
    returning: bool,
) {
    let mut metadata: BTreeMap<String, serde_json::Value> = setup_link
        .into_iter()
        .map(|id| ("setup_link".to_owned(), serde_json::json!(id)))
        .collect();
    if returning {
        metadata.insert("returning".to_owned(), serde_json::json!(true));
    }
    write.record_metadata(
        WriteOperation::AddPerson,
        &model.tenant_id.to_string(),
        vec![object_refs("person", model.id, None)],
        metadata,
    );
}
