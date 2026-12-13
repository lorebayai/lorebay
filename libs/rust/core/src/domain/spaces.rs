use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_types::{decode_cursor, encode_cursor};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set, TryIntoModel};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::CallerError;
use super::id::primary_key;
use super::pagination::{Page, PageOptions, PageSizeError};
use super::people::people_names;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceReference, SpaceRole, WRITE_ROLES,
    check_space, roles_in_spaces,
};
use super::space_slug::{
    SETTINGS_SLUG, checked_slug, claim_space_slug, rename_space_slug, slug_from_name,
};
use super::tenant_input::TENANT_SLUG_MAX_BYTES;
use super::tenants::TenantError;
use super::time::now_millis;
use crate::domain::stored::{
    require_stored_id, stored_id, stored_time, valid_wire_time, wire_time,
};
use crate::entity::{member, space};
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRepository, SpaceRepository, SpaceSlugRepository, TenantRepository,
};
use crate::{
    CallTarget, Caller, LibraryState, Membership, MembershipPage, MembershipPosition,
    OperationHandle, Write, WriteOperation, read_memberships, space_of_target,
};

pub const SPACE_NAME_MAX_CHARS: usize = 100;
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
    #[error("Personal spaces are not released on this server.")]
    FeatureUnsupported,
    #[error(transparent)]
    Input(#[from] SpaceInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{slug} is taken in this namespace. Try {suggestion}.")]
    SlugTaken { slug: String, suggestion: String },
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl SpaceError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::FeatureUnsupported => "server.feature_unsupported",
            Self::Input(_) => "request.invalid_body",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::SlugTaken { .. } => "space.slug_taken",
            Self::Tenant(error) => error.code(),
        }
    }
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceInputError {
    #[error("Must not be empty.")]
    Empty(&'static str),
    #[error("An agent joins as contributor or viewer.")]
    InvalidAgentRole,
    #[error(
        "Use 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit, other than {SETTINGS_SLUG}."
    )]
    InvalidSlug,
    #[error("Provide a name, summary or slug.")]
    NoChanges,
    #[error("Must not contain NUL bytes.")]
    NulByte(&'static str),
    #[error("Give a slug: the name has no letters or digits to make one.")]
    SlugRequired,
    #[error("Must be at most {1} UTF-8 bytes.")]
    TooLong(&'static str, usize),
    #[error("Must be at most {1} characters.")]
    TooManyChars(&'static str, usize),
}

impl SpaceInputError {
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Empty(field)
            | Self::NulByte(field)
            | Self::TooLong(field, _)
            | Self::TooManyChars(field, _) => field,
            Self::InvalidSlug | Self::SlugRequired => "slug",
            Self::InvalidAgentRole => "agent_role",
            Self::NoChanges => "body",
        }
    }

    pub const fn field_code(&self) -> &'static str {
        match self {
            Self::Empty(_) | Self::NoChanges | Self::SlugRequired => "required",
            Self::InvalidAgentRole | Self::InvalidSlug | Self::NulByte(_) => "invalid",
            Self::TooLong(_, _) | Self::TooManyChars(_, _) => "too_long",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewSpace {
    name: String,
    summary: String,
    slug: String,
    agent_ok: bool,
    agent_role: SpaceRole,
}

impl NewSpace {
    /// MCP creation needs only a name and optional slug; HTTP and CLI creation still require a summary.
    pub fn from_mcp(name: String, slug: Option<String>) -> Result<Self, SpaceInputError> {
        validate_chars("name", &name, SPACE_NAME_MAX_CHARS)?;
        let slug = slug.map_or_else(|| slug_from_name(&name), checked_slug)?;
        Ok(Self {
            name,
            summary: String::new(),
            slug,
            agent_ok: false,
            agent_role: SpaceRole::Contributor,
        })
    }

    pub fn new(
        name: String,
        summary: String,
        slug: Option<String>,
    ) -> Result<Self, SpaceInputError> {
        validate_chars("name", &name, SPACE_NAME_MAX_CHARS)?;
        validate_field("summary", &summary, SPACE_SUMMARY_MAX_BYTES)?;
        let slug = slug.map_or_else(|| slug_from_name(&name), checked_slug)?;
        Ok(Self {
            name,
            summary,
            slug,
            agent_ok: false,
            agent_role: SpaceRole::Contributor,
        })
    }
    pub fn agent_joining(
        mut self,
        approval: bool,
        role: SpaceRole,
    ) -> Result<Self, SpaceInputError> {
        if !matches!(role, SpaceRole::Contributor | SpaceRole::Viewer) {
            return Err(SpaceInputError::InvalidAgentRole);
        }
        self.agent_ok = approval;
        self.agent_role = role;
        Ok(self)
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Space {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub role: SpaceRole,
    pub caller_person: String,
    pub agent_ok: bool,
    pub agent_role: String,
}

impl From<(AuthorizedSpace, String)> for Space {
    fn from((authorized, caller_person): (AuthorizedSpace, String)) -> Self {
        Self {
            id: authorized.space.id.to_string(),
            slug: authorized.slug,
            name: authorized.space.name,
            summary: authorized.space.summary,
            role: authorized.role,
            caller_person,
            agent_ok: authorized.space.agent_ok,
            agent_role: authorized.space.agent_role,
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceIdentity {
    pub id: String,
    pub slug: String,
    pub name: String,
}

impl From<AuthorizedSpace> for SpaceIdentity {
    fn from(authorized: AuthorizedSpace) -> Self {
        Self {
            id: authorized.space.id.to_string(),
            slug: authorized.slug,
            name: authorized.space.name,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpaceChanges {
    name: Option<String>,
    summary: Option<String>,
    slug: Option<String>,
    agent_ok: Option<bool>,
    agent_role: Option<SpaceRole>,
}

impl SpaceChanges {
    pub fn new(
        name: Option<String>,
        summary: Option<String>,
        slug: Option<String>,
        agent_ok: Option<bool>,
        agent_role: Option<SpaceRole>,
    ) -> Result<Self, SpaceInputError> {
        if name.is_none()
            && summary.is_none()
            && slug.is_none()
            && agent_ok.is_none()
            && agent_role.is_none()
        {
            return Err(SpaceInputError::NoChanges);
        }
        if let Some(name) = &name {
            validate_chars("name", name, SPACE_NAME_MAX_CHARS)?;
        }
        if let Some(summary) = &summary {
            validate_field("summary", summary, SPACE_SUMMARY_MAX_BYTES)?;
        }
        if agent_role
            .is_some_and(|role| !matches!(role, SpaceRole::Contributor | SpaceRole::Viewer))
        {
            return Err(SpaceInputError::InvalidAgentRole);
        }
        let slug = slug.map(checked_slug).transpose()?;
        Ok(Self {
            name,
            summary,
            slug,
            agent_ok,
            agent_role,
        })
    }
}

/// Creates the space with the caller's person as its Owner.
pub async fn create_space(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<(Space, SpaceReference), SpaceError> {
    write
        .begin_operation(caller, WriteOperation::CreateSpace, CallTarget::None)
        .await??;
    create_begun_space(write, caller, input).await
}

/// Creates the space, with the caller's person as its Owner, in a write whose `CreateSpace` operation has begun.
pub(crate) async fn create_begun_space(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<(Space, SpaceReference), SpaceError> {
    write.check_tenant(&caller.tenant_id)?;
    TenantRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_for_person_change(&caller.tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    super::tenants::refuse_erased_tenant(write.transaction(), &caller.tenant_id).await?;
    let caller_person = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(TenantError::NotFound)?
        .name;
    let now = now_millis()?;
    let space = insert_space(write, caller, &input, now).await?;
    let reference = SpaceReference {
        id: space.id.to_string(),
    };
    claim_space_slug(
        write.transaction(),
        &caller.tenant_id,
        &reference.id,
        &input.slug,
        now,
    )
    .await?;
    insert_owner(write, caller, space.id, now).await?;
    write.record(
        WriteOperation::CreateSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
    );
    Ok((
        (
            AuthorizedSpace {
                space,
                slug: input.slug,
                role: SpaceRole::Owner.for_caller(caller),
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
    space_page(state, caller, options, "list_spaces").await
}

/// Reads spaces while composing the agent's allowed session-start response.
pub async fn read_agent_session_start_spaces(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<Space>, SpaceError> {
    space_page(state, caller, options, "get_session_start").await
}

async fn space_page(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    operation: &'static str,
) -> Result<Page<Space>, SpaceError> {
    options.validate()?;
    let position = space_position(caller, &options)?;
    state
        .run_read(caller, operation, CallTarget::None, async |handle| {
            handle.check_live_tenant(&caller.tenant_id).await?;
            let caller_person = name_for(handle, caller).await?;
            let request = MembershipPage {
                person_id: caller.person_id(),
                tenant_id: &caller.tenant_id,
                after: position
                    .as_ref()
                    .map(|(joined_at, space_id)| MembershipPosition {
                        joined_at: *joined_at,
                        space_id,
                    }),
                limit: options.page_size + 1,
            };
            let mut memberships = caller_memberships(handle, caller, request).await?;
            let has_more = memberships.len() as u64 > options.page_size;
            memberships.truncate(options.page_size as usize);
            let next_cursor = memberships.last().filter(|_| has_more).map(|membership| {
                encode_cursor(
                    CURSOR_VERSION,
                    caller.person_id(),
                    &format!("{}:{}", membership.joined_at, membership.space_id),
                )
            });
            let items = membership_spaces(handle, caller, &caller_person, memberships).await?;
            Ok(Page { items, next_cursor })
        })
        .await
}

async fn caller_memberships(
    handle: OperationHandle<'_>,
    caller: &Caller,
    request: MembershipPage<'_>,
) -> Result<Vec<Membership>, SpaceError> {
    if !caller.is_agent() {
        return Ok(read_memberships(handle, request).await?);
    }
    let rows = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .agent_membership_page(request, caller.agent()?)
        .await?;
    let roles = roles_in_spaces(
        handle.transaction(),
        caller,
        &rows.iter().map(|row| row.space_id).collect::<Vec<_>>(),
    )
    .await?;
    let memberships = rows
        .into_iter()
        .filter_map(|row| {
            roles.get(&row.space_id).map(|role| Membership {
                space_id: row.space_id.to_string(),
                joined_at: wire_time(row.created_at),
                role: *role,
            })
        })
        .collect();
    Ok(memberships)
}

pub async fn read_space(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
) -> Result<Space, SpaceError> {
    state
        .run_read(
            caller,
            "get_space",
            CallTarget::Space(slug),
            async |handle| {
                let access = OperationAccess::Read(handle);
                let authorized = check_space(access, caller, slug, READ_ROLES).await?;
                let caller_person = name_for(handle, caller).await?;
                Ok((authorized, caller_person).into())
            },
        )
        .await
}

pub async fn change_space(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    changes: SpaceChanges,
) -> Result<Space, SpaceError> {
    write
        .begin_operation(caller, WriteOperation::ChangeSpace, CallTarget::Space(slug))
        .await??;
    caller.person()?;
    let authorized = check_space(write.access(), caller, slug, CHANGE_ROLES).await?;
    let caller_person = name_for(write.handle(), caller).await?;
    // The row lock makes concurrent changes of one space read and rename its slug one at a time.
    let locked = lock_space(write.transaction(), authorized).await?;
    let new_slug = changes.slug.filter(|slug| *slug != locked.slug);
    let mut model = locked.space.clone().into_active_model();
    if let Some(name) = changes.name {
        model.name = Set(name);
    }
    if let Some(summary) = changes.summary {
        model.summary = Set(summary);
    }
    if let Some(approval) = changes.agent_ok {
        model.agent_ok = Set(approval);
    }
    if let Some(role) = changes.agent_role {
        model.agent_role = Set(role.as_str().into());
    }
    if new_slug.is_none() && model.clone().try_into_model()? == locked.space {
        write.finish_without_record();
        return Ok((locked, caller_person).into());
    }
    let now = now_millis()?;
    model.updated_at = Set(stored_time(now)?);
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    if let Some(new_slug) = &new_slug {
        let space_id = space.id.to_string();
        rename_space_slug(
            write.transaction(),
            &caller.tenant_id,
            &space_id,
            new_slug,
            now,
        )
        .await?;
    }
    write.record(
        WriteOperation::ChangeSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
    );
    Ok((
        AuthorizedSpace {
            space,
            slug: new_slug.unwrap_or(locked.slug),
            role: locked.role,
        },
        caller_person,
    )
        .into())
}

/// Authorizes the repeat of a committed write as the write itself, without running it: the caller policy, then a role that writes in the target's space.
/// It asks no Entitlements, which the first run already passed, and lets a target in no space the caller is in pass, since the read that answers the repeat refuses it.
pub async fn authorize_repeat(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    state
        .run_read(caller, operation, target, async |handle| {
            let space = match target {
                CallTarget::Space(space) => Some(space.to_owned()),
                _ => space_of_target(handle.transaction(), caller, target)
                    .await?
                    .map(|space| space.id),
            };
            if let Some(space) = space {
                check_space(OperationAccess::Read(handle), caller, &space, WRITE_ROLES).await?;
            }
            Ok(())
        })
        .await
}

pub(crate) async fn space_identity(
    transaction: &DatabaseTransaction,
    space_id: &str,
) -> anyhow::Result<SpaceIdentity> {
    // READ COMMITTED writes need the name and slug in one statement snapshot.
    let (id, name, slug) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .current_identity(space_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Space has no current identity"))?;
    Ok(SpaceIdentity {
        id: id.to_string(),
        slug,
        name,
    })
}

async fn lock_space(
    transaction: &DatabaseTransaction,
    authorized: AuthorizedSpace,
) -> Result<AuthorizedSpace, SpaceError> {
    let space_id = authorized.space.id.to_string();
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&space_id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let slug = SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .current(&space_id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .slug;
    Ok(AuthorizedSpace {
        space,
        slug,
        role: authorized.role,
    })
}

const CURSOR_VERSION: &str = "spaces-v2";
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

async fn insert_space(
    write: &Write<'_>,
    caller: &Caller,
    input: &NewSpace,
    now: i64,
) -> Result<space::Model, SpaceError> {
    Ok(SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            name: Set(input.name.clone()),
            summary: Set(input.summary.clone()),
            join_code: Set(Uuid::now_v7().simple().to_string()),
            agent_ok: Set(input.agent_ok),
            agent_role: Set(input.agent_role.as_str().to_owned()),
            next_task_number: Set(1),
            next_knowledge_number: Set(1),
            next_agent_file_number: Set(1),
            next_person_request_number: Set(1),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
        })
        .await?)
}

async fn insert_owner(
    write: &Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    now: i64,
) -> Result<(), SpaceError> {
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(member::ActiveModel {
            agent_id: Set(None),
            agent_name: Set(None),
            state: Set("active".to_owned()),
            id: Set(primary_key()),
            space_id: Set(space_id),
            account_id: Set(require_stored_id(caller.person_id())?),
            role: Set(SpaceRole::Owner.as_str().to_owned()),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
            ..Default::default()
        })
        .await?;
    Ok(())
}

async fn membership_spaces(
    handle: OperationHandle<'_>,
    caller: &Caller,
    caller_person: &str,
    memberships: Vec<Membership>,
) -> Result<Vec<Space>, SpaceError> {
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
    let space_ids: Vec<Uuid> = spaces.values().map(|space| space.id).collect();
    let mut slugs: HashMap<Uuid, String> = SpaceSlugRepository::builder()
        .connection(handle.transaction())
        .build()
        .current_of(&space_ids)
        .await?
        .into_iter()
        .map(|row| (row.space_id, row.slug))
        .collect();
    Ok(memberships
        .into_iter()
        .filter_map(|membership| {
            let space = spaces
                .remove(&membership.space_id)
                .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))?;
            let slug = slugs.remove(&space.id)?;
            Some(
                (
                    AuthorizedSpace {
                        space,
                        slug,
                        role: membership.role.for_caller(caller),
                    },
                    caller_person.to_owned(),
                )
                    .into(),
            )
        })
        .collect())
}

fn space_position(
    caller: &Caller,
    options: &PageOptions,
) -> Result<Option<(i64, String)>, SpaceError> {
    options
        .cursor
        .as_ref()
        .map(|cursor| {
            decode_cursor(CURSOR_VERSION, caller.person_id(), cursor)
                .and_then(|value| {
                    let (joined_at, space_id) = value.split_once(':')?;
                    let joined_at = joined_at
                        .parse::<i64>()
                        .ok()
                        .filter(|joined_at| valid_wire_time(*joined_at))?;
                    stored_id(space_id)?;
                    Some((joined_at, space_id.to_owned()))
                })
                .ok_or(SpaceError::InvalidCursor)
        })
        .transpose()
}

fn validate_required(field: &'static str, value: &str) -> Result<(), SpaceInputError> {
    super::reject_nul(value, || SpaceInputError::NulByte(field))?;
    if value.trim().is_empty() {
        return Err(SpaceInputError::Empty(field));
    }
    Ok(())
}

fn validate_chars(
    field: &'static str,
    value: &str,
    max_chars: usize,
) -> Result<(), SpaceInputError> {
    validate_required(field, value)?;
    if value.chars().count() > max_chars {
        return Err(SpaceInputError::TooManyChars(field, max_chars));
    }
    Ok(())
}

fn validate_field(
    field: &'static str,
    value: &str,
    max_bytes: usize,
) -> Result<(), SpaceInputError> {
    validate_required(field, value)?;
    if value.len() > max_bytes {
        return Err(SpaceInputError::TooLong(field, max_bytes));
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedAgentSpace {
    #[serde(flatten)]
    pub space: Space,
    pub address: String,
    pub short_link: Option<String>,
}

/// Creates a space inside a started write after `Write::begin_space_for_agent` checks caller identity and entitlements.
pub async fn create_begun_space_for_agent(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<CreatedAgentSpace, SpaceError> {
    let (space, _) = create_begun_space(write, caller, input).await?;
    let stored = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&space.id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    super::agent_members::admit_created_agent(write, caller, stored)
        .await
        .map_err(anyhow::Error::from)?;
    let tenant = crate::tenants_by_id(write.transaction(), from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or(TenantError::NotFound)?;
    Ok(CreatedAgentSpace {
        address: format!(
            "{}/{}/spaces/{}",
            write.state().settings().web_base.trim_end_matches('/'),
            tenant.slug,
            space.slug
        ),
        short_link: None,
        space,
    })
}

/// Creates a space for the sponsor and immediately admits the named agent at its agent role.
pub async fn create_space_for_agent(
    state: &LibraryState,
    caller: &Caller,
    input: NewSpace,
) -> Result<CreatedAgentSpace, SpaceError> {
    caller.agent()?;
    if caller.tenant_kind == crate::TenantKind::Personal
        && !state.settings().personal_spaces_released
    {
        return Err(SpaceError::FeatureUnsupported);
    }
    state
        .run_write(async |write| {
            write.begin_space_for_agent(caller).await??;
            create_begun_space_for_agent(write, caller, input).await
        })
        .await
}
