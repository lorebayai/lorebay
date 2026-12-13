use std::collections::HashMap;

use lorebay_database::begin_read;
use lorebay_types::SortKey;
use sea_orm::{ConnectionTrait, DatabaseExecutor, DbErr, IntoActiveModel, Set, SqlErr};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::space_person;
use crate::members::depart_memberships;
use crate::operation::object_refs;
use crate::repository::PersonRepository;
use crate::{
    CallTarget, Caller, CallerError, LibraryState, TenantKind, Write, WriteOperation, WriteSubject,
};

use super::pagination::{
    Page, PageOptions, PageSizeError, cursor_binding, decode_keyset, encode_keyset,
};
use super::tenants::{TenantError, lock_tenant_for_person_change, require_live_tenant};
use super::time::now_millis;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PersonError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Person ID is already in use")]
    IdTaken,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Grants require an org person and takes_ownerless first, fallback or none.")]
    InvalidGrants,
    #[error(
        "Username and name must be nonempty without NUL bytes or leading or trailing whitespace"
    )]
    InvalidName,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("Person not found")]
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Username is already in use")]
    UsernameTaken,
}

impl PersonError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::IdTaken => "person.id_taken",
            Self::InvalidName | Self::InvalidGrants => "request.invalid_body",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::NotFound => "person.not_found",
            Self::Tenant(error) => error.code(),
            Self::UsernameTaken => "person.username_taken",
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
}

impl From<space_person::Model> for Person {
    fn from(model: space_person::Model) -> Self {
        Self {
            id: model.id.to_string(),
            tenant_id: model.tenant_id.to_string(),
            username: model.username,
            name: model.name,
            created_at: wire_time(model.created_at),
            removed_at: model.removed_at.map(wire_time),
            left: model.left,
            grants: super::PersonGrants {
                takes_ownerless: model.takes_ownerless,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoleChange {
    Changed,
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

/// The product supplies a stable person ID; re-adding a removed person restores only their record.
/// A returning person keeps their name and takes the given username.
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

/// Adds the caller as a person in their tenant, asking the caller policy and Entitlements.
pub async fn add_person_as(
    write: &mut Write<'_>,
    caller: &Caller,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    add_person_for(write, caller, caller.person_id(), input).await
}

/// Adds or restores a target person in the caller's tenant, authorizing and recording the acting person.
/// The Host checks the actor's permission to add the target before calling this entry.
pub async fn add_person_for(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    write
        .begin_operation(caller, WriteOperation::AddPerson, CallTarget::None)
        .await??;
    caller.person()?;
    write.check_tenant(&caller.tenant_id)?;
    let target = PersonAddTarget::builder()
        .tenant(caller.tenant_id.as_str())
        .kind(caller.tenant_kind)
        .id(id)
        .build();
    add_person_in_tenant(write, target, input).await
}

/// Products authorize this feed operation and commit their own effects in the handed transaction.
pub async fn change_person(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
    input: PersonDetails,
) -> Result<Person, PersonError> {
    write.begin_server_operation()?;
    change_person_in_tenant(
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

/// Authorizes the caller and changes the person in the caller's tenant.
pub async fn change_person_as(
    write: &mut Write<'_>,
    caller: &Caller,
    id: &str,
    change: PersonChange,
) -> Result<Person, PersonError> {
    write
        .begin_operation(caller, WriteOperation::ChangePerson, CallTarget::None)
        .await??;
    caller.person()?;
    change_person_in_tenant(write, &caller.tenant_id, id, change).await
}

/// Locks the person before any removal effects; the product removes its rows before committing.
pub async fn remove_person(
    write: &mut Write<'_>,
    tenant: &str,
    id: &str,
) -> Result<Person, PersonError> {
    write.begin_server_operation()?;
    remove_person_in_tenant(write, tenant, id, Departure::Removed).await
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

pub async fn list_people(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<Person>, PersonError> {
    options.validate()?;
    let binding = cursor_binding(format!("users:{}", caller.tenant_id), 1, caller);
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        PersonError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Text(username) if !username.is_empty() => Some(username),
            _ => return Err(PersonError::InvalidCursor),
        },
        None => None,
    };
    state
        .run_read(caller, "list_people", CallTarget::None, async |handle| {
            caller.person()?;
            require_live_tenant(handle.transaction(), &caller.tenant_id).await?;
            let mut rows = PersonRepository::builder()
                .connection(handle.transaction())
                .build()
                .list_active(&caller.tenant_id, after.as_deref(), options.page_size + 1)
                .await?;
            let more = rows.len() as u64 > options.page_size;
            rows.truncate(options.page_size as usize);
            let next_cursor = rows
                .last()
                .filter(|_| more)
                .map(|row| encode_keyset(&binding, SortKey::Text(row.username.clone()), row.id));
            Ok(Page {
                items: rows.into_iter().map(Into::into).collect(),
                next_cursor,
            })
        })
        .await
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonAddTarget<'a> {
    tenant: &'a str,
    kind: TenantKind,
    id: &'a str,
}

async fn add_person_in_tenant(
    write: &mut Write<'_>,
    PersonAddTarget { tenant, kind, id }: PersonAddTarget<'_>,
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
        return add_existing_person(write, existing, input).await;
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
        name: input.name,
        created_at: stored_time(now_millis()?)?,
        removed_at: None,
        left: false,
        takes_ownerless: None,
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
    record_person(write, WriteOperation::AddPerson, &model);
    Ok(model.into())
}

async fn add_existing_person(
    write: &mut Write<'_>,
    existing: space_person::Model,
    input: PersonDetails,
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
    record_person(write, WriteOperation::AddPerson, &model);
    Ok(model.into())
}

async fn restore_person<C: ConnectionTrait>(
    repository: &PersonRepository<'_, C>,
    person: space_person::Model,
    username: String,
) -> Result<space_person::Model, PersonError> {
    let mut model = person.into_active_model();
    model.removed_at = Set(None);
    model.left = Set(false);
    model.takes_ownerless = Set(None);
    model.username = Set(username);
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
            write.finish_without_record();
            return Ok(person.into());
        }
        person
    } else {
        let mut model = person.into_active_model();
        model.username = Set(change.details.username);
        model.name = Set(change.details.name);
        repository
            .update(model)
            .await
            .map_err(person_update_error)?
    };
    record_person(write, WriteOperation::ChangePerson, &model);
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
    if person.removed_at.is_some() {
        write.finish_without_record();
        return Ok(person.into());
    }
    let before_grants = person.takes_ownerless.clone();
    let mut model = person.into_active_model();
    model.takes_ownerless = Set(None);
    model.removed_at = Set(Some(stored_time(now_millis()?)?));
    model.left = Set(matches!(departure, Departure::Left));
    let model = repository.update(model).await?;
    if before_grants.is_some() {
        super::person_grants::record_grants(write, &model, before_grants, None);
    }
    depart_memberships(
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
    record_person(write, WriteOperation::RemovePerson, &model);
    Ok(model.into())
}

fn record_person(write: &mut Write<'_>, operation: WriteOperation, model: &space_person::Model) {
    write.record(
        operation,
        &model.tenant_id.to_string(),
        vec![object_refs("person", model.id, None)],
    );
}
