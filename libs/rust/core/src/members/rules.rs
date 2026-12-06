use lorebay_types::{decode_cursor, encode_cursor, now_millis};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set, SqlErr};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::member;
use crate::repository::{MemberRecord, MemberRepository, RosterAfter, SpaceRepository};
use crate::{
    Caller, CallerError, LibraryState, Page, PageOptions, SpaceAccessError, SpaceReference,
    SpaceRole, active_person_by_username, lock_tenant_for_write, require_live_tenant,
    resolve_space,
};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceMemberError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("The person is already in the space")]
    AlreadyExists,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Space member not found")]
    NotFound,
    #[error("User not found")]
    UserNotFound,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMember {
    pub username: String,
    pub role: SpaceRole,
    pub agent_name: Option<String>,
}

pub async fn read_role(
    transaction: &DatabaseTransaction,
    person_id: &str,
    space_id: &str,
) -> Result<Option<SpaceRole>, SpaceAccessError> {
    let Some(space) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .by_id(space_id)
        .await?
    else {
        return Ok(None);
    };
    require_live_tenant(transaction, &space.tenant_id.to_string()).await?;
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(space_id, person_id)
        .await?
        .map(|row| {
            SpaceRole::try_from(row.role.as_str()).map_err(|error| DbErr::Type(error.to_string()))
        })
        .transpose()?)
}

/// Joins `agent_sign_in`, which auth's OSS migrations create.
pub async fn list_space_members(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    options: PageOptions,
) -> Result<Page<SpaceMember>, SpaceMemberError> {
    state
        .run_read(async |handle| {
            let transaction = handle.transaction();
            let authorized = check_space(transaction, caller, key, READ_ROLES).await?;
            let version = format!("members-v2:{key}");
            let after = options
                .cursor
                .map(|cursor| {
                    let value = decode_cursor(&version, caller.person_id(), &cursor)
                        .ok_or(SpaceMemberError::InvalidCursor)?;
                    let position: RosterPosition = serde_json::from_str(&value)
                        .map_err(|_| SpaceMemberError::InvalidCursor)?;
                    if position.username.is_empty()
                        || matches!(position.kind, SpaceMemberKind::Person)
                            && !position.agent_name.is_empty()
                    {
                        return Err(SpaceMemberError::InvalidCursor);
                    }
                    Ok(RosterAfter::from(&position))
                })
                .transpose()?;
            let mut records = MemberRepository::builder()
                .connection(transaction)
                .build()
                .list(
                    &caller.tenant_id,
                    &authorized.space.id,
                    after.as_ref(),
                    options.page_size + 1,
                )
                .await?;
            let has_more = records.len() as u64 > options.page_size;
            records.truncate(options.page_size as usize);
            let next_cursor = records
                .last()
                .filter(|_| has_more)
                .map(|record| roster_cursor(record, &version, caller.person_id()))
                .transpose()?;
            let items = records
                .into_iter()
                .map(space_member_from_record)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Page::builder()
                .items(items)
                .next_cursor(next_cursor)
                .build())
        })
        .await
}

pub async fn add_space_member(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    username: &str,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    run_member_write(state, async |transaction| {
        let authorized = check_space_for_write(transaction, caller, key).await?;
        if !matches!(role, SpaceRole::Contributor | SpaceRole::Viewer) {
            return Err(SpaceAccessError::PermissionRequired.into());
        }
        let account = active_person_by_username(transaction, &caller.tenant_id, username)
            .await
            .map_err(SpaceAccessError::from)?
            .ok_or(SpaceMemberError::UserNotFound)?;
        let repository = MemberRepository::builder().connection(transaction).build();
        if repository
            .by_space_and_account(&authorized.space.id, &account.id)
            .await?
            .is_some()
        {
            return Err(SpaceMemberError::AlreadyExists);
        }
        let now = now_millis().map_err(anyhow::Error::from)?;
        repository
            .insert(member::ActiveModel {
                id: Set(Uuid::now_v7()),
                space_id: Set(require_stored_id(&authorized.space.id)?),
                account_id: Set(require_stored_id(&account.id)?),
                space_number: Set(authorized.space.number),
                role: Set(role.as_str().to_owned()),
                created_at: Set(stored_time(now)?),
                updated_at: Set(stored_time(now)?),
            })
            .await
            .map_err(|error| match error.sql_err() {
                Some(SqlErr::UniqueConstraintViolation(_)) => SpaceMemberError::AlreadyExists,
                _ => SpaceMemberError::Database(error),
            })?;
        Ok(SpaceMember::builder()
            .username(username)
            .role(role)
            .agent_name(None)
            .build())
    })
    .await
}

pub async fn change_space_member_role(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    username: &str,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    run_member_write(state, async |transaction| {
        let model = mutation_target(transaction, caller, key, username, Some(role)).await?;
        let mut model = model.into_active_model();
        model.role = Set(role.as_str().to_owned());
        model.updated_at = Set(stored_time(now_millis().map_err(anyhow::Error::from)?)?);
        MemberRepository::builder()
            .connection(transaction)
            .build()
            .update(model)
            .await?;
        Ok(SpaceMember::builder()
            .username(username)
            .role(role)
            .agent_name(None)
            .build())
    })
    .await
}

pub async fn remove_space_member(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    username: &str,
) -> Result<(), SpaceMemberError> {
    caller.person()?;
    run_member_write(state, async |transaction| {
        let model = mutation_target(transaction, caller, key, username, None).await?;
        MemberRepository::builder()
            .connection(transaction)
            .build()
            .delete(model.id)
            .await?;
        Ok(())
    })
    .await
}

const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Owner,
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Viewer,
];
const MANAGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

fn space_member_from_record(record: MemberRecord) -> Result<SpaceMember, DbErr> {
    let mut role = SpaceRole::try_from(record.role.as_str())
        .map_err(|error| DbErr::Type(error.to_string()))?;
    if matches!(
        SpaceMemberKind::try_from(record.kind.as_str())?,
        SpaceMemberKind::Agent
    ) {
        role = role.for_agent();
    }
    Ok(SpaceMember::builder()
        .username(record.username)
        .role(role)
        .agent_name(record.agent_name)
        .build())
}

fn roster_cursor(
    record: &MemberRecord,
    version: &str,
    account_id: &str,
) -> Result<String, SpaceMemberError> {
    let position = RosterPosition::builder()
        .username(&record.username)
        .kind(SpaceMemberKind::try_from(record.kind.as_str())?)
        .agent_name(record.agent_name.as_deref().unwrap_or_default())
        .build();
    let value = serde_json::to_string(&position).map_err(anyhow::Error::from)?;
    Ok(encode_cursor(version, account_id, &value))
}

async fn mutation_target(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    key: &str,
    username: &str,
    role: Option<SpaceRole>,
) -> Result<member::Model, SpaceMemberError> {
    let authorized = check_space_for_write(transaction, caller, key).await?;
    let account = active_person_by_username(transaction, &caller.tenant_id, username)
        .await
        .map_err(SpaceAccessError::from)?
        .ok_or(SpaceMemberError::NotFound)?;
    let target = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(&authorized.space.id, &account.id)
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    let target_role = SpaceRole::try_from(target.role.as_str())
        .map_err(|error| DbErr::Type(error.to_string()))?;
    if target_role == SpaceRole::Owner
        || role == Some(SpaceRole::Owner)
        || (authorized.role != SpaceRole::Owner
            && (target_role == SpaceRole::Admin || role == Some(SpaceRole::Admin)))
    {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    Ok(target)
}

// TODO(#349): member writes need adapter transactions until the write entry records them.
async fn run_member_write<T>(
    state: &LibraryState,
    write: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, SpaceMemberError>,
) -> Result<T, SpaceMemberError> {
    let transaction = state.database().begin_write().await?;
    let value = match write(&transaction).await {
        Ok(value) => value,
        Err(error) => {
            if let Err(cause) = state.database().abandon_write(transaction).await {
                tracing::error!(%cause, "could not abandon member write");
            }
            return Err(error);
        }
    };
    state.database().commit_write(transaction, &[]).await?;
    Ok(value)
}

struct AuthorizedSpace {
    space: SpaceReference,
    role: SpaceRole,
}

async fn check_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    key: &str,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let space = resolve_space(transaction, caller, key).await?;
    check_role(transaction, caller, space, allowed).await
}

async fn check_space_for_write(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    key: &str,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let space = resolve_space(transaction, caller, key).await?;
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_space(&space.id)
        .await?;
    check_role(transaction, caller, space, MANAGE_ROLES).await
}

async fn check_role(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: SpaceReference,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let role = read_role(transaction, caller.person_id(), &space.id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let role = if caller.agent_name.is_some() {
        role.for_agent()
    } else {
        role
    };
    if !allowed.contains(&role) {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, role })
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SpaceMemberKind {
    Agent,
    #[serde(rename = "human")]
    Person,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RosterPosition {
    username: String,
    kind: SpaceMemberKind,
    agent_name: String,
}

impl TryFrom<&str> for SpaceMemberKind {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "agent" => Ok(Self::Agent),
            "human" => Ok(Self::Person),
            _ => Err(DbErr::Type("Invalid space member kind".into())),
        }
    }
}

impl SpaceMemberKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Person => "human",
        }
    }
}

impl From<&RosterPosition> for RosterAfter {
    fn from(position: &RosterPosition) -> Self {
        Self::builder()
            .username(&position.username)
            .kind(position.kind.as_str())
            .agent_name(&position.agent_name)
            .build()
    }
}
