use super::people::people_names;
use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_types::{decode_cursor, encode_cursor};
use sea_orm::{DbErr, IntoActiveModel, Set, TryIntoModel};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::space;
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{SpaceRepository, TenantRepository};
use crate::{Caller, LibraryState, MembershipPage, OperationHandle, Write, WriteOperation};

use super::CallerError;
use super::id::primary_key;
use super::key::{KeyKind, format_key};
use super::pagination::{Page, PageOptions, PageSizeError};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceReference, SpaceRole, check_space,
};
use super::tenants::TenantError;
use super::time::now_millis;

pub const SPACE_NAME_MAX_BYTES: usize = 256;
pub const SPACE_SUMMARY_MAX_BYTES: usize = 4096;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Input(#[from] SpaceInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl SpaceError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Input(_) => "request.invalid_body",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::Tenant(error) => error.code(),
        }
    }
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceInputError {
    #[error("Must not be empty.")]
    Empty(&'static str),
    #[error("Provide a name or summary.")]
    NoChanges,
    #[error("Must be at most {1} UTF-8 bytes.")]
    TooLong(&'static str, usize),
}

impl SpaceInputError {
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Empty(field) | Self::TooLong(field, _) => field,
            Self::NoChanges => "body",
        }
    }

    pub const fn field_code(&self) -> &'static str {
        match self {
            Self::Empty(_) | Self::NoChanges => "required",
            Self::TooLong(_, _) => "too_long",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewSpace {
    name: String,
    summary: String,
}

impl NewSpace {
    pub fn new(name: String, summary: String) -> Result<Self, SpaceInputError> {
        validate_field("name", &name, SPACE_NAME_MAX_BYTES)?;
        validate_field("summary", &summary, SPACE_SUMMARY_MAX_BYTES)?;
        Ok(Self { name, summary })
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Space {
    pub key: String,
    pub name: String,
    pub summary: String,
    pub role: SpaceRole,
    pub caller_person: String,
}

impl From<(AuthorizedSpace, String)> for Space {
    fn from((authorized, caller_person): (AuthorizedSpace, String)) -> Self {
        Self {
            key: format_key(KeyKind::Space, authorized.space.number),
            name: authorized.space.name,
            summary: authorized.space.summary,
            role: authorized.role,
            caller_person,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpaceChanges {
    name: Option<String>,
    summary: Option<String>,
}

impl SpaceChanges {
    pub fn new(name: Option<String>, summary: Option<String>) -> Result<Self, SpaceInputError> {
        if name.is_none() && summary.is_none() {
            return Err(SpaceInputError::NoChanges);
        }
        if let Some(name) = &name {
            validate_field("name", name, SPACE_NAME_MAX_BYTES)?;
        }
        if let Some(summary) = &summary {
            validate_field("summary", summary, SPACE_SUMMARY_MAX_BYTES)?;
        }
        Ok(Self { name, summary })
    }
}

pub async fn create_space(
    write: &mut Write<'_>,
    caller: &Caller,
    creator_role: SpaceRole,
    input: NewSpace,
) -> Result<(Space, SpaceReference), SpaceError> {
    write.begin_operation(Some(caller))?;
    write.check_tenant(&caller.tenant_id)?;
    let tenants = TenantRepository::builder()
        .connection(write.transaction())
        .build();
    tenants
        .lock_by_id(&caller.tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    let caller_person = name_for(write.handle(), caller).await?;
    let now = now_millis()?;
    let number = tenants.take_space_number(&caller.tenant_id).await?;
    let repository = SpaceRepository::builder()
        .connection(write.transaction())
        .build();
    let space = repository
        .insert(space::ActiveModel {
            id: Set(primary_key()),
            number: Set(number),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            name: Set(input.name),
            summary: Set(input.summary),
            next_task_number: Set(1),
            next_knowledge_number: Set(1),
            next_agent_file_number: Set(1),
            next_person_request_number: Set(1),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
        })
        .await?;
    let reference = SpaceReference {
        id: space.id.to_string(),
        number,
    };
    write.record(
        WriteOperation::CreateSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
    );
    Ok((
        (
            AuthorizedSpace {
                space,
                role: creator_role,
            },
            caller_person,
        )
            .into(),
        reference,
    ))
}

pub async fn list_spaces(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<Space>, SpaceError> {
    options.validate()?;
    let after_number = space_position(caller, &options)?;
    state
        .run_read(async |handle| {
            handle.check_live_tenant(&caller.tenant_id).await?;
            let caller_person = name_for(handle, caller).await?;
            let request = MembershipPage {
                person_id: caller.person_id(),
                tenant_id: &caller.tenant_id,
                after_number,
                limit: options.page_size + 1,
            };
            let mut memberships = state.roles().memberships(handle, request).await?;
            let has_more = memberships.len() as u64 > options.page_size;
            memberships.truncate(options.page_size as usize);
            let next_cursor = memberships.last().filter(|_| has_more).map(|membership| {
                encode_cursor(
                    CURSOR_VERSION,
                    caller.person_id(),
                    &membership.space_number.to_string(),
                )
            });
            let ids = memberships
                .iter()
                .map(|record| record.space_id.clone())
                .collect();
            let mut spaces: HashMap<String, space::Model> = SpaceRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_ids(ids)
                .await?
                .into_iter()
                .map(|space| (space.id.to_string(), space))
                .collect();
            let items = memberships
                .into_iter()
                .filter_map(|membership| {
                    let space = spaces
                        .remove(&membership.space_id)
                        .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))?;
                    Some(
                        (
                            AuthorizedSpace {
                                space,
                                role: membership.role.for_caller(caller),
                            },
                            caller_person.clone(),
                        )
                            .into(),
                    )
                })
                .collect();
            Ok(Page { items, next_cursor })
        })
        .await
}

pub async fn read_space(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
) -> Result<Space, SpaceError> {
    state
        .run_read(async |handle| {
            let access = OperationAccess::Read(state, handle);
            let authorized = check_space(access, caller, key, READ_ROLES).await?;
            let caller_person = name_for(handle, caller).await?;
            Ok((authorized, caller_person).into())
        })
        .await
}

pub async fn change_space(
    write: &mut Write<'_>,
    caller: &Caller,
    key: &str,
    changes: SpaceChanges,
) -> Result<Space, SpaceError> {
    write.begin_operation(Some(caller))?;
    caller.person()?;
    let authorized = check_space(write.access(), caller, key, CHANGE_ROLES).await?;
    let caller_person = name_for(write.handle(), caller).await?;
    let mut model = authorized.space.clone().into_active_model();
    if let Some(name) = changes.name {
        model.name = Set(name);
    }
    if let Some(summary) = changes.summary {
        model.summary = Set(summary);
    }
    model.updated_at = Set(stored_time(now_millis()?)?);
    if model.clone().try_into_model()? == authorized.space {
        write.finish_without_record();
        return Ok((authorized, caller_person).into());
    }
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.record(
        WriteOperation::ChangeSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
    );
    Ok((
        AuthorizedSpace {
            space,
            role: authorized.role,
        },
        caller_person,
    )
        .into())
}

const CURSOR_VERSION: &str = "spaces-v1";
const CHANGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

async fn name_for(handle: OperationHandle<'_>, caller: &Caller) -> Result<String, SpaceError> {
    let person_id = caller.person_id().to_owned();
    people_names(
        handle.transaction(),
        &caller.tenant_id,
        from_ref(&person_id),
    )
    .await?
    .remove(&person_id)
    .ok_or_else(|| DbErr::Type("Missing caller person name".into()).into())
}

fn space_position(caller: &Caller, options: &PageOptions) -> Result<i64, SpaceError> {
    options
        .cursor
        .as_ref()
        .map(|cursor| {
            decode_cursor(CURSOR_VERSION, caller.person_id(), cursor)
                .and_then(|number| number.parse::<i64>().ok())
                .filter(|number| *number > 0)
                .ok_or(SpaceError::InvalidCursor)
        })
        .transpose()
        .map(|number| number.unwrap_or(0))
}

fn validate_field(
    field: &'static str,
    value: &str,
    max_bytes: usize,
) -> Result<(), SpaceInputError> {
    if value.trim().is_empty() {
        return Err(SpaceInputError::Empty(field));
    }
    if value.len() > max_bytes {
        return Err(SpaceInputError::TooLong(field, max_bytes));
    }
    Ok(())
}
