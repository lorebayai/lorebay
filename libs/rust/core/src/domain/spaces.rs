use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;

use lorebay_http::ApiTime;
use lorebay_types::{CursorBinding, KeysetPosition, SortKey, decode_keyset_cursor, sha256_hex};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set, TryIntoModel};
use serde::Serialize;
use serde_json::{Map, Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::CallerError;
use super::TaskKeyword;
use super::agent_waiting::{SESSION_START_OPERATION, session_start_space_allowed};
use super::id::primary_key;
use super::pagination::{
    Page, PageOptions, PageSizeError, cursor_binding, decode_keyset, encode_keyset,
};
use super::personal_context::authorize_personal_context_repeat;
use super::short_links::{LinkKind, reserve_link_token, short_link_address};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceReference, SpaceRole, WRITE_ROLES,
    check_space, check_space_membership, roles_in_spaces, tenant_space,
};
use super::space_slug::{
    SETTINGS_SLUG, checked_slug, claim_space_slug, rename_space_slug, slug_from_name,
};
use super::space_state::{SpaceEntry, open_space, open_space_for_visibility_change};
use super::tenant_input::TENANT_SLUG_MAX_BYTES;
use super::tenants::{TenantError, tenants_by_id};
use super::time::now_millis;
use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::{member, space, space_person};
use crate::members::PersonMemberRoles;
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    AgentFileRepository, KnowledgeRepository, MemberRepository, PersonRepository, SpaceRepository,
    SpaceSlugRepository, TaskRepository, TenantRepository,
};
use crate::{
    CallContext, CallTarget, Caller, LibrarySettings, LibraryState, Membership, MembershipPage,
    MembershipPosition, OperationHandle, SpaceRoleCap, TenantKind, Write, WriteOperation,
    WriteSubject, lock_tenant_for_space_state, read_memberships, space_of_target,
};

pub const SPACE_NAME_MAX_CHARS: usize = 100;
pub const SPACE_ABOUT_MAX_CHARS: usize = 120;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("Review the archive before continuing.")]
    ArchiveConfirm(super::ArchivePreview),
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
            Self::ArchiveConfirm(_) => "validation.failed",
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
    #[error("Use 1 to 100 ASCII letters, digits, periods, underscores or hyphens.")]
    InvalidHoldReason,
    #[error("Must not contain control characters.")]
    InvalidHoldSentence,
    #[error("A person joins as admin, contributor or viewer.")]
    InvalidJoiningRole,
    #[error(
        "Use 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit, other than {SETTINGS_SLUG}."
    )]
    InvalidSlug,
    #[error("Use open or private.")]
    InvalidVisibility,
    #[error("Provide a name, slug, about, visibility, joining_role, agent_ok or agent_role.")]
    NoChanges,
    #[error("Must not contain NUL bytes.")]
    NulByte(&'static str),
    #[error("Spaces in a Personal namespace don't have visibility.")]
    PersonalVisibility,
    #[error("Give a slug: the name has no letters or digits to make one.")]
    SlugRequired,
    #[error("Must be at most {1} characters.")]
    TooManyChars(&'static str, usize),
}

impl SpaceInputError {
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Empty(field) | Self::NulByte(field) | Self::TooManyChars(field, _) => field,
            Self::InvalidSlug | Self::SlugRequired => "slug",
            Self::InvalidAgentRole => "agent_role",
            Self::InvalidHoldReason => "reason",
            Self::InvalidHoldSentence => "sentence",
            Self::InvalidJoiningRole => "joining_role",
            Self::InvalidVisibility | Self::PersonalVisibility => "visibility",
            Self::NoChanges => "body",
        }
    }

    pub const fn field_code(&self) -> &'static str {
        match self {
            Self::Empty(_) | Self::NoChanges | Self::SlugRequired => "required",
            Self::InvalidAgentRole
            | Self::InvalidHoldReason
            | Self::InvalidHoldSentence
            | Self::InvalidJoiningRole
            | Self::InvalidSlug
            | Self::InvalidVisibility
            | Self::NulByte(_)
            | Self::PersonalVisibility => "invalid",
            Self::TooManyChars(_, _) => "too_long",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SpaceVisibility {
    Open,
    Private,
}

impl SpaceVisibility {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Private => "private",
        }
    }
}

impl TryFrom<&str> for SpaceVisibility {
    type Error = SpaceInputError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "open" => Ok(Self::Open),
            "private" => Ok(Self::Private),
            _ => Err(SpaceInputError::InvalidVisibility),
        }
    }
}

pub(crate) fn resolve_visibility(
    kind: TenantKind,
    visibility: Option<SpaceVisibility>,
) -> Result<Option<SpaceVisibility>, SpaceInputError> {
    match (kind, visibility) {
        (TenantKind::Org, visibility) => Ok(Some(visibility.unwrap_or(SpaceVisibility::Open))),
        (TenantKind::Personal, None) => Ok(None),
        (TenantKind::Personal, Some(_)) => Err(SpaceInputError::PersonalVisibility),
    }
}

/// Counts all Private spaces in a tenant, including archived ones.
pub async fn count_private_spaces<C: ConnectionTrait>(
    connection: &C,
    tenant_id: Uuid,
) -> Result<u64, DbErr> {
    SpaceRepository::builder()
        .connection(connection)
        .build()
        .count_private(tenant_id)
        .await
}

#[derive(Clone, Debug)]
pub struct NewSpace {
    name: String,
    slug: String,
    agent_ok: bool,
    agent_role: SpaceRole,
    visibility: Option<SpaceVisibility>,
}

impl NewSpace {
    /// A new space has no About line; `change_space` sets one.
    pub fn new(name: String, slug: Option<String>) -> Result<Self, SpaceInputError> {
        validate_chars("name", &name, SPACE_NAME_MAX_CHARS)?;
        let slug = slug.map_or_else(|| slug_from_name(&name), checked_slug)?;
        Ok(Self {
            name,
            slug,
            agent_ok: false,
            agent_role: SpaceRole::Contributor,
            visibility: None,
        })
    }

    pub fn with_visibility(mut self, visibility: SpaceVisibility) -> Self {
        self.visibility = Some(visibility);
        self
    }

    pub fn resolved_visibility(
        &self,
        kind: TenantKind,
    ) -> Result<Option<SpaceVisibility>, SpaceInputError> {
        resolve_visibility(kind, self.visibility)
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceNamespace {
    pub id: String,
    pub slug: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceRoleCounts {
    pub owner: u64,
    pub admin: u64,
    pub contributor: u64,
    pub viewer: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceCounts {
    pub people: u64,
    pub agents: u64,
    pub by_role: SpaceRoleCounts,
    pub tasks: u64,
    pub knowledge: u64,
    pub files: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceSettings {
    pub joining_role: SpaceRole,
    pub agent_ok: bool,
    pub agent_role: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Space {
    pub id: String,
    pub slug: String,
    pub namespace: SpaceNamespace,
    pub name: String,
    pub about: Option<String>,
    pub visibility: Option<SpaceVisibility>,
    pub settings: SpaceSettings,
    pub short_link: Option<String>,
    pub role: SpaceRole,
    pub space_role_cap: Option<SpaceRoleCap>,
    pub caller_person: String,
    pub agent_ok: bool,
    pub agent_role: String,
    pub counts: SpaceCounts,
    pub created_at: i64,
    #[builder(default = "active".into())]
    pub state: String,
    #[builder(default = None)]
    pub archived_by: Option<String>,
    #[builder(default = None)]
    pub archived_at: Option<ApiTime>,
    #[builder(default = None)]
    pub hold: Option<crate::SpaceHold>,
    #[builder(default = false)]
    pub held: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
#[expect(
    clippy::large_enum_variant,
    reason = "hosts construct and match the full Space record by value"
)]
pub enum ListedSpace {
    Found(FoundSpace),
    Member(Space),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FoundSpace {
    pub id: String,
    pub slug: String,
    pub namespace: SpaceNamespace,
    pub name: String,
    pub visibility: &'static str,
}

impl FoundSpace {
    fn new(
        (id, name, slug, visibility): (Uuid, String, String, Option<String>),
        namespace: SpaceNamespace,
    ) -> Result<Self, SpaceError> {
        let visibility =
            stored_visibility(visibility.as_deref())?.ok_or(SpaceAccessError::NotFound)?;
        Ok(Self {
            id: id.to_string(),
            slug,
            namespace,
            name,
            visibility: visibility.as_str(),
        })
    }
}

pub(crate) async fn build_space(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant_id: &str,
    authorized: AuthorizedSpace,
    caller_person: space_person::Model,
) -> Result<Space, SpaceError> {
    let mut spaces = build_spaces(
        transaction,
        settings,
        tenant_id,
        vec![authorized],
        &caller_person,
    )
    .await?;
    spaces
        .pop()
        .ok_or_else(|| SpaceAccessError::NotFound.into())
}

async fn build_spaces(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant_id: &str,
    items: Vec<AuthorizedSpace>,
    caller_person: &space_person::Model,
) -> Result<Vec<Space>, SpaceError> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let namespace = space_namespace(transaction, tenant_id).await?;
    let space_ids: Vec<Uuid> = items.iter().map(|item| item.space.id).collect();
    let counts = space_counts_by_id(transaction, tenant_id, &space_ids).await?;
    let space_role_cap = SpaceRoleCap::of(caller_person);
    let identities = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .identities(tenant_id, &space_ids)
        .await?;
    items
        .into_iter()
        .map(|authorized| {
            let space_id = authorized.space.id;
            let identity = identities
                .get(&space_id)
                .ok_or(SpaceAccessError::NotFound)?;
            Ok(Space {
                id: space_id.to_string(),
                slug: authorized.slug,
                namespace: namespace.clone(),
                name: authorized.space.name,
                about: authorized.space.about,
                visibility: stored_visibility(authorized.space.visibility.as_deref())?,
                settings: SpaceSettings {
                    joining_role: stored_joining_role(&authorized.space.joining_role)?,
                    agent_ok: authorized.space.agent_ok,
                    agent_role: authorized.space.agent_role.clone(),
                },
                short_link: settings
                    .released
                    .contains(crate::SHORT_LINKS_SURFACE)
                    .then(|| {
                        short_link_address(
                            &settings.web_base,
                            LinkKind::Space,
                            &authorized.space.link_token,
                        )
                    }),
                role: authorized.role,
                space_role_cap: space_role_cap.clone(),
                caller_person: caller_person.name.clone(),
                agent_ok: authorized.space.agent_ok,
                agent_role: authorized.space.agent_role,
                counts: counts.get(&space_id).cloned().unwrap_or_default(),
                created_at: wire_time(authorized.space.created_at),
                state: identity.state.clone(),
                archived_by: identity.archived_by.clone(),
                archived_at: identity.archived_at,
                hold: identity.hold.clone(),
                held: identity.hold.is_some(),
            })
        })
        .collect()
}

pub(crate) fn stored_visibility(value: Option<&str>) -> Result<Option<SpaceVisibility>, DbErr> {
    value
        .map(SpaceVisibility::try_from)
        .transpose()
        .map_err(|error| DbErr::Type(error.to_string()))
}

pub(crate) fn stored_joining_role(value: &str) -> Result<SpaceRole, DbErr> {
    SpaceRole::try_from(value).map_err(|error| DbErr::Type(error.to_string()))
}

async fn space_namespace(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<SpaceNamespace, SpaceError> {
    let tenant = tenants_by_id(transaction, from_ref(&tenant_id.to_owned()))
        .await?
        .remove(tenant_id)
        .ok_or(TenantError::NotFound)?;
    Ok(SpaceNamespace {
        id: tenant.id,
        slug: tenant.slug,
    })
}

async fn space_counts_by_id(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, SpaceCounts>, SpaceError> {
    let member_counts = MemberRepository::builder()
        .connection(transaction)
        .build()
        .space_member_counts(tenant_id, space_ids)
        .await?;
    let task_counts = TaskRepository::builder()
        .connection(transaction)
        .build()
        .count_by_spaces(space_ids)
        .await?;
    let knowledge_counts = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .count_by_spaces(space_ids)
        .await?;
    let file_counts = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .count_by_spaces(space_ids)
        .await?;
    Ok(space_ids
        .iter()
        .copied()
        .map(|space_id| {
            let members = member_counts.get(&space_id).cloned().unwrap_or_default();
            (
                space_id,
                SpaceCounts {
                    people: members.people,
                    agents: members.agents,
                    by_role: members.by_role,
                    tasks: task_counts.get(&space_id).copied().unwrap_or(0),
                    knowledge: knowledge_counts.get(&space_id).copied().unwrap_or(0),
                    files: file_counts.get(&space_id).copied().unwrap_or(0),
                },
            )
        })
        .collect())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceIdentity {
    pub id: String,
    pub slug: String,
    pub name: String,
    #[builder(default = "active".into())]
    pub state: String,
    #[builder(default = None)]
    pub archived_by: Option<String>,
    #[builder(default = None)]
    pub archived_at: Option<ApiTime>,
    #[builder(default = None)]
    pub hold: Option<crate::SpaceHold>,
}

impl AuthorizedSpace {
    pub(super) async fn identity(&self, tx: &DatabaseTransaction) -> anyhow::Result<SpaceIdentity> {
        space_identity(tx, &self.space.id.to_string()).await
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, Serialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum SpaceView {
    #[default]
    Active,
    Archived,
}

impl SpaceView {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpaceChanges {
    name: Option<String>,
    about: Option<Option<String>>,
    slug: Option<String>,
    agent_ok: Option<bool>,
    agent_role: Option<SpaceRole>,
    visibility: Option<SpaceVisibility>,
    joining_role: Option<SpaceRole>,
}

impl SpaceChanges {
    /// `about` is `Some(None)` to clear the About line.
    pub fn new(
        name: Option<String>,
        about: Option<Option<String>>,
        slug: Option<String>,
        agent_ok: Option<bool>,
        agent_role: Option<SpaceRole>,
    ) -> Result<Self, SpaceInputError> {
        Self::with_access(name, about, slug, (agent_ok, agent_role), (None, None))
    }

    pub fn with_access(
        name: Option<String>,
        about: Option<Option<String>>,
        slug: Option<String>,
        (agent_ok, agent_role): (Option<bool>, Option<SpaceRole>),
        (visibility, joining_role): (Option<SpaceVisibility>, Option<SpaceRole>),
    ) -> Result<Self, SpaceInputError> {
        if name.is_none()
            && about.is_none()
            && slug.is_none()
            && agent_ok.is_none()
            && agent_role.is_none()
            && visibility.is_none()
            && joining_role.is_none()
        {
            return Err(SpaceInputError::NoChanges);
        }
        if let Some(name) = &name {
            validate_chars("name", name, SPACE_NAME_MAX_CHARS)?;
        }
        if let Some(Some(about)) = &about {
            validate_chars("about", about, SPACE_ABOUT_MAX_CHARS)?;
        }
        if agent_role
            .is_some_and(|role| !matches!(role, SpaceRole::Contributor | SpaceRole::Viewer))
        {
            return Err(SpaceInputError::InvalidAgentRole);
        }
        if joining_role == Some(SpaceRole::Owner) {
            return Err(SpaceInputError::InvalidJoiningRole);
        }
        let slug = slug.map(checked_slug).transpose()?;
        Ok(Self {
            name,
            about,
            slug,
            agent_ok,
            agent_role,
            visibility,
            joining_role,
        })
    }

    fn only_open_visibility(&self) -> bool {
        self.visibility == Some(SpaceVisibility::Open)
            && self.name.is_none()
            && self.about.is_none()
            && self.slug.is_none()
            && self.agent_ok.is_none()
            && self.agent_role.is_none()
            && self.joining_role.is_none()
    }
}

pub(crate) async fn begin_space_creation(
    write: &mut Write<'_>,
    caller: &Caller,
    mut input: NewSpace,
) -> Result<NewSpace, SpaceError> {
    input.visibility = input.resolved_visibility(caller.tenant_kind)?;
    write
        .begin_operation_on(
            caller,
            WriteOperation::CreateSpace,
            CallTarget::None,
            input.visibility.map(WriteSubject::SpaceVisibility),
        )
        .await??;
    Ok(input)
}

/// Creates the space with the caller's person as its Owner.
pub async fn create_space(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<(Space, SpaceReference), SpaceError> {
    let input = begin_space_creation(write, caller, input).await?;
    let (authorized, caller_person, reference) = create_begun_space(write, caller, input).await?;
    let space = build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        authorized,
        caller_person,
    )
    .await?;
    Ok((space, reference))
}

/// Creates the space, with the caller's person as its Owner, in a write whose `CreateSpace` operation has begun.
pub(crate) async fn create_begun_space(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<(AuthorizedSpace, space_person::Model, SpaceReference), SpaceError> {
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
        .ok_or(TenantError::NotFound)?;
    let now = write.now_millis()?;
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
    let roles = insert_owner(write, &caller_person, space.id).await?;
    write.record(
        WriteOperation::CreateSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
    );
    Ok((
        AuthorizedSpace {
            space,
            slug: input.slug,
            role: roles.authorized().for_caller(caller),
        },
        caller_person,
        reference,
    ))
}

pub async fn list_spaces(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
) -> Result<Page<Space>, SpaceError> {
    list_spaces_in(state, caller, options, q, SpaceView::Active).await
}

pub async fn list_spaces_in(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
    view: SpaceView,
) -> Result<Page<Space>, SpaceError> {
    space_page(state, caller, options, q, (view, "list_spaces")).await
}

/// Lists memberships first, then private space identities for a person with reach.
pub async fn list_spaces_with_reach(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
) -> Result<Page<ListedSpace>, SpaceError> {
    options.validate()?;
    let hash = space_cursor_scope(caller, q, SpaceView::Active)?;
    let member_binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let found_binding = cursor_binding(format!("spaces-reach:{hash}"), CURSOR_VERSION, caller);
    let found_position = options
        .cursor
        .as_deref()
        .and_then(|cursor| decode_keyset_cursor(&found_binding, cursor).ok());
    state
        .run_read(caller, "list_spaces", CallTarget::None, async |handle| {
            let limit = options.page_size;
            let (mut items, next_cursor) = if found_position.is_some() {
                handle.check_live_tenant(&caller.tenant_id).await?;
                (Vec::new(), None)
            } else {
                let position = space_position(&member_binding, &options)?;
                let page = space_page_in(
                    state,
                    handle,
                    caller,
                    (options, q, SpaceView::Active, "list_spaces"),
                    (&member_binding, position),
                )
                .await?;
                (
                    page.items.into_iter().map(ListedSpace::Member).collect(),
                    page.next_cursor,
                )
            };
            if next_cursor.is_some() {
                return Ok(Page { items, next_cursor });
            }
            if !has_reach(handle.transaction(), caller).await? {
                if found_position.is_some() {
                    return Err(SpaceError::InvalidCursor);
                }
                return Ok(Page { items, next_cursor });
            }
            let remaining = limit - items.len() as u64;
            let found = found_space_page(
                handle,
                caller,
                remaining,
                q,
                (&found_binding, found_position),
            )
            .await?;
            items.extend(found.items);
            Ok(Page {
                items,
                next_cursor: found.next_cursor,
            })
        })
        .await
}

async fn found_space_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    limit: u64,
    q: Option<&TaskKeyword>,
    (binding, position): (&CursorBinding, Option<KeysetPosition>),
) -> Result<Page<ListedSpace>, SpaceError> {
    let after = match position {
        None => None,
        Some(position) => match position.sort_key {
            SortKey::Integer(0) if position.id.is_nil() => None,
            SortKey::Text(name) if validate_chars("name", &name, SPACE_NAME_MAX_CHARS).is_ok() => {
                Some((name, position.id.to_string()))
            }
            _ => return Err(SpaceError::InvalidCursor),
        },
    };
    let person = require_stored_id(caller.person_id())?;
    let mut found = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .outside_page(
            (&caller.tenant_id, person),
            after.as_ref().map(|(name, id)| MembershipPosition {
                space_name: name,
                space_id: id,
            }),
            limit + 1,
            q,
        )
        .await?;
    let has_more = found.len() as u64 > limit;
    found.truncate(limit as usize);
    let next_cursor = has_more.then(|| {
        let (key, id) = found.last().map_or_else(
            || (SortKey::Integer(0), Uuid::nil()),
            |(id, name, _, _)| (SortKey::Text(name.clone()), *id),
        );
        encode_keyset(binding, key, id)
    });
    let mut items = Vec::new();
    if !found.is_empty() {
        let namespace = space_namespace(handle.transaction(), &caller.tenant_id).await?;
        for space in found {
            items.push(ListedSpace::Found(FoundSpace::new(
                space,
                namespace.clone(),
            )?));
        }
    }
    Ok(Page { items, next_cursor })
}

/// Reads spaces while composing the agent's allowed session-start response.
pub async fn read_agent_session_start_spaces(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<Space>, SpaceError> {
    space_page(
        state,
        caller,
        options,
        None,
        (SpaceView::Active, SESSION_START_OPERATION),
    )
    .await
}

pub(super) async fn read_agent_session_start_spaces_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<Space>, SpaceError> {
    options.validate()?;
    let call = CallContext {
        caller,
        operation: SESSION_START_OPERATION.into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(SpaceError::from)?;
    let hash = space_cursor_scope(caller, None, SpaceView::Active)?;
    let binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let position = space_position(&binding, &options)?;
    space_page_in(
        state,
        handle,
        caller,
        (options, None, SpaceView::Active, SESSION_START_OPERATION),
        (&binding, position),
    )
    .await
}

async fn space_page(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
    (view, operation): (SpaceView, &'static str),
) -> Result<Page<Space>, SpaceError> {
    options.validate()?;
    let hash = space_cursor_scope(caller, q, view)?;
    let binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let position = space_position(&binding, &options)?;
    state
        .run_read(caller, operation, CallTarget::None, async |handle| {
            space_page_in(
                state,
                handle,
                caller,
                (options, q, view, operation),
                (&binding, position),
            )
            .await
        })
        .await
}

async fn space_page_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (options, q, view, operation): (PageOptions, Option<&TaskKeyword>, SpaceView, &'static str),
    (binding, position): (&CursorBinding, Option<(String, String)>),
) -> Result<Page<Space>, SpaceError> {
    handle.check_live_tenant(&caller.tenant_id).await?;
    let caller_person = person_for(handle, caller).await?;
    let request = MembershipPage {
        person_id: caller.person_id(),
        tenant_id: &caller.tenant_id,
        after: position
            .as_ref()
            .map(|(space_name, space_id)| MembershipPosition {
                space_name,
                space_id,
            }),
        limit: options.page_size + 1,
        q,
        view,
    };
    let (spaces, has_more) = if operation == SESSION_START_OPERATION {
        session_space_page(state, handle, caller, request).await?
    } else {
        let mut memberships = caller_memberships(handle, caller, request).await?;
        let has_more = memberships.len() as u64 > options.page_size;
        memberships.truncate(options.page_size as usize);
        (
            membership_spaces(handle, caller, memberships).await?,
            has_more,
        )
    };
    let items = build_spaces(
        handle.transaction(),
        state.settings(),
        &caller.tenant_id,
        spaces,
        &caller_person,
    )
    .await?;
    let next_cursor = items
        .last()
        .filter(|_| has_more)
        .map(|space| {
            Ok::<_, SpaceError>(encode_keyset(
                binding,
                SortKey::Text(space.name.clone()),
                require_stored_id(&space.id)?,
            ))
        })
        .transpose()?;
    Ok(Page { items, next_cursor })
}

async fn session_space_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    request: MembershipPage<'_>,
) -> Result<(Vec<AuthorizedSpace>, bool), SpaceError> {
    // Continue past denied memberships so only allowed spaces fill the page or set its cursor.
    let mut position: Option<(String, String)> = None;
    let mut allowed = Vec::new();
    loop {
        let batch = MembershipPage {
            after: position
                .as_ref()
                .map(|(name, id)| MembershipPosition {
                    space_name: name,
                    space_id: id,
                })
                .or(request.after),
            ..request.clone()
        };
        let memberships = caller_memberships(handle, caller, batch).await?;
        let full_batch = memberships.len() as u64 == request.limit;
        let spaces = membership_spaces(handle, caller, memberships).await?;
        position = spaces
            .last()
            .map(|row| (row.space.name.clone(), row.space.id.to_string()));
        for space in spaces {
            if !session_start_space_allowed(
                state,
                handle.transaction(),
                caller,
                &space.space.id.to_string(),
            )
            .await?
            {
                continue;
            }
            if allowed.len() as u64 + 1 == request.limit {
                return Ok((allowed, true));
            }
            allowed.push(space);
        }
        if !full_batch || position.is_none() {
            return Ok((allowed, false));
        }
    }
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
                let caller_person = person_for(handle, caller).await?;
                build_space(
                    handle.transaction(),
                    state.settings(),
                    &caller.tenant_id,
                    authorized,
                    caller_person,
                )
                .await
            },
        )
        .await
}

/// Reads a membership record, or only the space's identity for a person with reach outside it.
pub async fn get_space_with_reach(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
) -> Result<ListedSpace, SpaceError> {
    match read_space(state, caller, slug).await {
        Ok(space) => return Ok(ListedSpace::Member(space)),
        Err(SpaceError::Access(SpaceAccessError::NotFound)) if !caller.is_agent() => {}
        Err(error) => return Err(error),
    }
    state
        .run_read(
            caller,
            "get_space",
            CallTarget::Space(slug),
            async |handle| {
                handle.check_live_tenant(&caller.tenant_id).await?;
                let transaction = handle.transaction();
                if !has_reach(transaction, caller).await? {
                    return Err(SpaceAccessError::NotFound.into());
                }
                let (space, slug) = tenant_space(transaction, caller, slug).await?;
                let namespace = space_namespace(transaction, &caller.tenant_id).await?;
                Ok(ListedSpace::Found(FoundSpace::new(
                    (space.id, space.name, slug, space.visibility),
                    namespace,
                )?))
            },
        )
        .await
}

async fn has_reach(transaction: &DatabaseTransaction, caller: &Caller) -> Result<bool, DbErr> {
    if caller.is_agent() {
        return Ok(false);
    }
    Ok(PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .is_some_and(|person| person.removed_at.is_none() && person.reach))
}

async fn reach_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    slug: &str,
) -> Result<Uuid, SpaceError> {
    caller.person()?;
    handle.check_live_tenant(&caller.tenant_id).await?;
    let transaction = handle.transaction();
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    let is_member = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(&space.id.to_string(), caller.person_id())
        .await?
        .is_some();
    if is_member || has_reach(transaction, caller).await? {
        Ok(space.id)
    } else {
        Err(SpaceAccessError::NotFound.into())
    }
}

/// Resolves a join target for an active member or a person with reach.
pub async fn resolve_reach_space(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
) -> Result<String, SpaceError> {
    state
        .run_read(
            caller,
            WriteOperation::JoinSpaceAsOwner,
            CallTarget::Space(slug),
            async |handle| Ok(reach_space(handle, caller, slug).await?.to_string()),
        )
        .await
}

pub async fn change_space(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    changes: SpaceChanges,
) -> Result<Space, SpaceError> {
    caller.person()?;
    write
        .begin_operation(caller, WriteOperation::ChangeSpace, CallTarget::Space(slug))
        .await??;
    let locked = lock_space_for_change(write, caller, slug, &changes).await?;
    let caller_person = person_for(write.handle(), caller).await?;
    let new_slug = changes
        .slug
        .as_ref()
        .filter(|slug| **slug != locked.slug)
        .cloned();
    let model = space_change_model(&locked.space, changes);
    let updated = if new_slug.is_none() && model.clone().try_into_model()? == locked.space {
        write.finish_without_record();
        locked
    } else {
        persist_space_change(write, caller, model, locked, new_slug).await?
    };
    build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        updated,
        caller_person,
    )
    .await
}

async fn lock_space_for_change(
    write: &Write<'_>,
    caller: &Caller,
    slug: &str,
    changes: &SpaceChanges,
) -> Result<AuthorizedSpace, SpaceError> {
    let authorized = if changes.visibility.is_some() || changes.joining_role.is_some() {
        lock_tenant_for_space_state(write.transaction(), &caller.tenant_id).await?;
        let authorized =
            check_space_membership(write.access(), caller, slug, CHANGE_ROLES, false).await?;
        if caller.tenant_kind == TenantKind::Personal && changes.visibility.is_some() {
            return Err(SpaceInputError::PersonalVisibility.into());
        }
        write.check_planned_space(authorized.space.id)?;
        if changes.only_open_visibility() {
            open_space_for_visibility_change(write, caller, &authorized).await?;
        } else {
            open_space(
                write,
                authorized.space.id,
                SpaceEntry::Target(authorized.role),
            )
            .await?;
        }
        authorized
    } else {
        check_space(write.access(), caller, slug, CHANGE_ROLES).await?
    };
    write
        .allow_write(
            caller,
            WriteOperation::ChangeSpace,
            Some(&authorized.space.id.to_string()),
            changes.visibility.map(WriteSubject::SpaceVisibility),
        )
        .await??;
    lock_space(write.transaction(), authorized).await
}

fn space_change_model(space: &space::Model, changes: SpaceChanges) -> space::ActiveModel {
    let mut model = space.clone().into_active_model();
    if let Some(name) = changes.name {
        model.name = Set(name);
    }
    if let Some(about) = changes.about {
        model.about = Set(about);
    }
    if let Some(approval) = changes.agent_ok {
        model.agent_ok = Set(approval);
    }
    if let Some(role) = changes.agent_role {
        model.agent_role = Set(role.as_str().into());
    }
    if let Some(visibility) = changes.visibility {
        model.visibility = Set(Some(visibility.as_str().into()));
    }
    if let Some(role) = changes.joining_role {
        model.joining_role = Set(role.as_str().into());
    }
    model
}

fn space_setting_changes(before: &space::Model, after: &space::Model) -> BTreeMap<String, Value> {
    let mut from = Map::new();
    let mut to = Map::new();
    for (field, old, new) in [
        (
            "visibility",
            json!(before.visibility),
            json!(after.visibility),
        ),
        (
            "joining_role",
            json!(before.joining_role),
            json!(after.joining_role),
        ),
        ("agent_ok", json!(before.agent_ok), json!(after.agent_ok)),
        (
            "agent_role",
            json!(before.agent_role),
            json!(after.agent_role),
        ),
    ] {
        if old != new {
            from.insert(field.into(), old);
            to.insert(field.into(), new);
        }
    }
    if from.is_empty() {
        return BTreeMap::new();
    }
    [
        ("before".into(), Value::Object(from)),
        ("after".into(), Value::Object(to)),
    ]
    .into()
}

async fn persist_space_change(
    write: &mut Write<'_>,
    caller: &Caller,
    mut model: space::ActiveModel,
    locked: AuthorizedSpace,
    new_slug: Option<String>,
) -> Result<AuthorizedSpace, SpaceError> {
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
    write.record_metadata(
        WriteOperation::ChangeSpace,
        &space.tenant_id.to_string(),
        vec![object_refs("space", space.id, Some(space.id))],
        space_setting_changes(&locked.space, &space),
    );
    Ok(AuthorizedSpace {
        space,
        slug: new_slug.unwrap_or(locked.slug),
        role: locked.role,
    })
}

/// Rechecks current caller kind and access without charging or repeating state transitions.
pub async fn authorize_repeat(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    if operation == WriteOperation::ChangeSpace {
        caller.person()?;
    }
    state
        .run_read_after(
            caller,
            operation,
            target,
            async |handle| {
                if operation == WriteOperation::JoinSpace && !caller.is_agent() {
                    let CallTarget::Space(space) = target else {
                        return Err(SpaceAccessError::NotFound.into());
                    };
                    crate::members::person_join_target(handle, caller, space).await?;
                }
                Ok(())
            },
            async |handle, ()| {
                let roles = match repeat_roles(caller, operation)? {
                    RepeatAccess::Roles(roles) => roles,
                    RepeatAccess::Reach => {
                        let CallTarget::Space(slug) = target else {
                            return Err(SpaceAccessError::NotFound.into());
                        };
                        reach_space(handle, caller, slug).await?;
                        return Ok(());
                    }
                    RepeatAccess::GoalOwner => {
                        return super::goals::authorize_owner_repeat(handle, caller, target).await;
                    }
                    RepeatAccess::Pin => {
                        let CallTarget::Space(space) = target else {
                            return Err(SpaceAccessError::NotFound.into());
                        };
                        super::pins::authorize_pin_write(handle, caller, space).await?;
                        return Ok(());
                    }
                    RepeatAccess::Export => {
                        return super::exports::authorize_export_repeat(
                            state, handle, caller, target,
                        )
                        .await;
                    }
                    RepeatAccess::PersonalContext(action) => {
                        return authorize_personal_context_repeat(
                            state, handle, caller, action, target,
                        )
                        .await;
                    }
                };
                authorize_repeat_target(handle, caller, operation, target, roles).await
            },
        )
        .await
}

async fn authorize_repeat_target(
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
    roles: &[SpaceRole],
) -> Result<(), SpaceError> {
    match (operation, target) {
        (WriteOperation::WithdrawRequest, CallTarget::Object(crate::TargetKind::Request, id)) => {
            return super::person_request_withdraw::authorize_withdrawal_repeat(handle, caller, id)
                .await
                .map_err(SpaceError::from);
        }
        (
            WriteOperation::OkAgent | WriteOperation::DeclineAgent,
            CallTarget::Object(_, request),
        ) => {
            return super::agent_members::authorize_agent_join_decision_repeat(
                handle.transaction(),
                caller,
                request,
            )
            .await
            .map_err(SpaceError::from);
        }
        _ => {}
    }
    let space = match target {
        CallTarget::Space(space) => Some(space.to_owned()),
        _ => space_of_target(handle.transaction(), caller, target)
            .await?
            .map(|space| space.id),
    };
    if let Some(space) = space {
        let authorized = check_space(OperationAccess::Read(handle), caller, &space, roles).await?;
        if operation == WriteOperation::SetGoal && authorized.role == SpaceRole::Viewer {
            return Err(SpaceAccessError::GoalRoleRequired {
                space: authorized.space.name,
            }
            .into());
        }
        if operation == WriteOperation::RemoveComment {
            super::comments::require_removal_owner(&authorized)?;
        }
        if operation == WriteOperation::CancelTask {
            authorize_cancel_repeat(handle, caller, target, authorized.role).await?;
        }
        if matches!(
            operation,
            WriteOperation::ChangeTask | WriteOperation::FinishTask
        ) && !matches!(authorized.role, SpaceRole::Owner | SpaceRole::Admin)
        {
            authorize_task_change_repeat(handle, caller, target).await?;
        }
    }
    Ok(())
}

async fn authorize_task_change_repeat(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    let CallTarget::Object(crate::TargetKind::Task, id) = target else {
        return Err(SpaceAccessError::PermissionRequired.into());
    };
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_random_id(id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if task.person_id.to_string() != caller.person_id {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    Ok(())
}

pub(crate) async fn space_identity(
    transaction: &DatabaseTransaction,
    space_id: &str,
) -> anyhow::Result<SpaceIdentity> {
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .identity(space_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Space has no current identity"))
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

const CURSOR_VERSION: u16 = 3;
const CHANGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

pub(super) async fn person_for(
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<space_person::Model, SpaceError> {
    PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or_else(|| DbErr::Type("Missing caller person".into()).into())
}

async fn insert_space(
    write: &Write<'_>,
    caller: &Caller,
    input: &NewSpace,
    now: i64,
) -> Result<space::Model, SpaceError> {
    let link_token = reserve_link_token(write.transaction(), LinkKind::Space).await?;
    Ok(SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            name: Set(input.name.clone()),
            about: Set(None),
            visibility: Set(input
                .visibility
                .map(|visibility| visibility.as_str().into())),
            joining_role: Set(SpaceRole::Contributor.as_str().into()),
            link_token: Set(link_token),
            join_code: Set(Uuid::now_v7().simple().to_string()),
            agent_ok: Set(input.agent_ok),
            agent_role: Set(input.agent_role.as_str().to_owned()),
            next_task_number: Set(1),
            next_goal_number: Set(1),
            next_knowledge_number: Set(1),
            next_agent_file_number: Set(1),
            next_person_request_number: Set(1),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
            state: Set("active".into()),
            archived_by: Set(None),
            archived_at: Set(None),
        })
        .await?)
}

async fn insert_owner(
    write: &Write<'_>,
    person: &space_person::Model,
    space_id: Uuid,
) -> Result<PersonMemberRoles, SpaceError> {
    let roles = PersonMemberRoles::of(person, SpaceRole::Owner)?;
    let now = write.clock_time().fixed_offset();
    let mut model = member::ActiveModel {
        agent_id: Set(None),
        agent_name: Set(None),
        state: Set("active".to_owned()),
        id: Set(primary_key()),
        tenant_id: Set(person.tenant_id),
        space_id: Set(space_id),
        account_id: Set(person.id),
        context_revision: Set(Some(Uuid::now_v7())),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    roles.set_on(&mut model);
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(model)
        .await?;
    Ok(roles)
}

async fn membership_spaces(
    handle: OperationHandle<'_>,
    caller: &Caller,
    memberships: Vec<Membership>,
) -> Result<Vec<AuthorizedSpace>, SpaceError> {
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
    let tenant_id = stored_id(&caller.tenant_id);
    Ok(memberships
        .into_iter()
        .filter_map(|membership| {
            let space = spaces
                .remove(&membership.space_id)
                .filter(|space| Some(space.tenant_id) == tenant_id)?;
            let slug = slugs.remove(&space.id)?;
            Some(AuthorizedSpace {
                space,
                slug,
                role: membership.role.for_caller(caller),
            })
        })
        .collect())
}

fn space_cursor_scope(
    caller: &Caller,
    q: Option<&TaskKeyword>,
    view: SpaceView,
) -> Result<String, SpaceError> {
    let scope = serde_json::to_string(&(&caller.tenant_id, q.map(TaskKeyword::as_str), view))
        .map_err(anyhow::Error::from)?;
    Ok(sha256_hex(&scope))
}

fn space_position(
    binding: &CursorBinding,
    options: &PageOptions,
) -> Result<Option<(String, String)>, SpaceError> {
    let Some(position) = decode_keyset(
        binding,
        options.cursor.as_deref(),
        SpaceError::InvalidCursor,
    )?
    else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Text(name) if validate_chars("name", &name, SPACE_NAME_MAX_CHARS).is_ok() => {
            Ok(Some((name, position.id.to_string())))
        }
        _ => Err(SpaceError::InvalidCursor),
    }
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

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedAgentSpace {
    #[serde(flatten)]
    pub space: Space,
    pub address: String,
}

pub fn space_address(web_base: &str, namespace: &str, slug: &str) -> String {
    format!("{}/{namespace}/{slug}", web_base.trim_end_matches('/'))
}

/// Creates a space and admits an already verified agent in the same write.
pub async fn create_space_for_agent_in(
    write: &mut Write<'_>,
    caller: &Caller,
    mut input: NewSpace,
) -> Result<CreatedAgentSpace, SpaceError> {
    caller.agent()?;
    input.visibility = input.resolved_visibility(caller.tenant_kind)?;
    write
        .begin_space_for_agent(caller, input.visibility)
        .await??;
    let (authorized, caller_person, _) = create_begun_space(write, caller, input).await?;
    super::agent_members::admit_created_agent(write, caller, authorized.space.clone())
        .await
        .map_err(anyhow::Error::from)?;
    let space = build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        authorized,
        caller_person,
    )
    .await?;
    Ok(CreatedAgentSpace {
        address: space_address(
            &write.state().settings().web_base,
            &space.namespace.slug,
            &space.slug,
        ),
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
        && !state
            .settings()
            .released
            .contains(crate::PERSONAL_SPACES_SURFACE)
    {
        return Err(SpaceError::FeatureUnsupported);
    }
    state
        .run_write(async |write| create_space_for_agent_in(write, caller, input).await)
        .await
}

enum RepeatAccess {
    Export,
    GoalOwner,
    PersonalContext(super::personal_context::PersonalContextAction),
    Pin,
    Reach,
    Roles(&'static [SpaceRole]),
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
fn repeat_roles(caller: &Caller, operation: WriteOperation) -> Result<RepeatAccess, CallerError> {
    use super::personal_context::PersonalContextAction;
    use WriteOperation::{
        AcceptTask, AddCheckpoint, AddComment, AddExportContents, AddMember, AddPerson, AddPin,
        AddRequestReminders, AnswerRequest, ApprovePersonRequest, ApprovePersonalContextProposal,
        ApproveRequest, ArchiveSpace, AskApproval, AskQuestion, BindAgentSession, CancelTask,
        ChangeKnowledgeEntry, ChangeLapsedClaims, ChangeMember, ChangeNotificationSettings,
        ChangePerson, ChangePersonGrants, ChangeProfile, ChangeQuietFlags, ChangeSpace,
        ChangeSpaceHold, ChangeSpaceRoleCap, ChangeTask, ChangeTenant, ClaimTask,
        CompleteAgentFile, CreateAccount, CreateAgentSignIn, CreateCliSignIn, CreateConfirmLink,
        CreateExport, CreateKnowledgeEntry, CreateSession, CreateSetupLink, CreateSpace,
        CreateTask, CreateTenant, DeclineAgent, DeclinePersonalContextProposal, DeclineRequest,
        DeclineTask, DeleteAccount, DeleteAgentFile, DeleteComment,
        DeleteExpiredAuthorizationCodes, DeleteExpiredConsentHandOffs,
        DeleteExpiredDeviceSignInRequests, DeleteExpiredSignIns, DeleteKnowledgeEntry,
        DeletePersonalContext, DeleteReadyExports, DeleteReplacedRefreshTokens, DeleteSession,
        DeleteTask, DeleteTenant, DeleteUnusedClients, DisconnectAgent, DisconnectSignIn,
        DismissKnowledge, EditComment, EndAbandonedStores, FinishTask, JoinSpace, JoinSpaceAsOwner,
        LinkFile, MarkInboxRead, MarkSeen, MarkUnusedAgentSignIn, MovePin, NotMeKnowledge,
        NotMeRequest, OkAgent, PassPersonRequest, ProposePersonalContext, RecordRequestPickup,
        RecordSpaceContextDelivery, RefuseAgentFile, RegisterAgentFile, RejectPersonRequest,
        RemoveAgent, RemoveComment, RemoveMember, RemovePerson, RemovePin, RestoreSpace,
        ReturnTask, ReviewTask, RevisePersonRequest, RevokeExports, RollBackKnowledgeEntry,
        RotateJoinCode, RuleKnowledge, SetGoal, SetPersonalContext, StartTask, SubmitPersonRequest,
        VerifyTask, WithdrawPersonRequest, WithdrawRequest,
    };
    match operation {
        WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::DropGoal
        | WriteOperation::ReopenGoal => Ok(RepeatAccess::GoalOwner),
        WriteOperation::ChangeGoalHealth => Ok(RepeatAccess::Roles(WRITE_ROLES)),
        AddPin | MovePin | RemovePin => {
            caller.person()?;
            Ok(RepeatAccess::Pin)
        }
        ArchiveSpace | RestoreSpace => {
            caller.person()?;
            Ok(RepeatAccess::Roles(&[SpaceRole::Owner]))
        }
        CreateExport => {
            caller.person()?;
            Ok(RepeatAccess::Export)
        }
        ChangeSpace => Ok(RepeatAccess::Roles(CHANGE_ROLES)),
        AddMember | ChangeMember | RemoveMember | RotateJoinCode => {
            caller.person()?;
            Ok(RepeatAccess::Roles(CHANGE_ROLES))
        }
        AcceptTask
        | AddComment
        | AnswerRequest
        | DismissKnowledge
        | ApproveRequest
        | ChangeKnowledgeEntry
        | CreateKnowledgeEntry
        | CreateSpace
        | DeclineAgent
        | DeclineRequest
        | DeclineTask
        | DeleteComment
        | DeleteKnowledgeEntry
        | EditComment
        | OkAgent
        | ReturnTask
        | RollBackKnowledgeEntry
        | RuleKnowledge => {
            caller.person()?;
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        AddCheckpoint | AskApproval | ClaimTask | CompleteAgentFile | CreateTask | FinishTask
        | LinkFile | RegisterAgentFile | StartTask => {
            caller.agent()?;
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        MarkInboxRead | MarkSeen | RemoveComment | SetGoal => {
            caller.person()?;
            Ok(RepeatAccess::Roles(READ_ROLES))
        }
        JoinSpace if !caller.is_agent() => Ok(RepeatAccess::Roles(READ_ROLES)),
        JoinSpaceAsOwner => {
            caller.person()?;
            Ok(RepeatAccess::Reach)
        }
        WithdrawRequest => Ok(RepeatAccess::Roles(READ_ROLES)),
        ApprovePersonalContextProposal => Ok(RepeatAccess::PersonalContext(
            PersonalContextAction::ApproveProposal,
        )),
        DeclinePersonalContextProposal => Ok(RepeatAccess::PersonalContext(
            PersonalContextAction::DeclineProposal,
        )),
        DeletePersonalContext => Ok(RepeatAccess::PersonalContext(PersonalContextAction::Delete)),
        ProposePersonalContext => Ok(RepeatAccess::PersonalContext(
            PersonalContextAction::Propose,
        )),
        SetPersonalContext => Ok(RepeatAccess::PersonalContext(PersonalContextAction::Set)),
        AddPerson
        | AddRequestReminders
        | AskQuestion
        | BindAgentSession
        | CancelTask
        | ChangeLapsedClaims
        | ChangeNotificationSettings
        | ChangePerson
        | ChangePersonGrants
        | ChangeProfile
        | ChangeQuietFlags
        | ChangeSpaceHold
        | ChangeSpaceRoleCap
        | ChangeTask
        | ChangeTenant
        | CreateAccount
        | CreateAgentSignIn
        | CreateCliSignIn
        | CreateSession
        | CreateSetupLink
        | CreateConfirmLink
        | CreateTenant
        | DeleteAccount
        | DeleteAgentFile
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredConsentHandOffs
        | DeleteExpiredDeviceSignInRequests
        | DeleteExpiredSignIns
        | DeleteReplacedRefreshTokens
        | DeleteSession
        | DeleteTask
        | DeleteTenant
        | DeleteUnusedClients
        | DisconnectAgent
        | DisconnectSignIn
        | EndAbandonedStores
        | AddExportContents
        | DeleteReadyExports
        | RevokeExports
        | JoinSpace
        | MarkUnusedAgentSignIn
        | PassPersonRequest
        | RecordRequestPickup
        | RecordSpaceContextDelivery
        | RefuseAgentFile
        | RemoveAgent
        | RemovePerson
        | ReviewTask
        | RevisePersonRequest
        | SubmitPersonRequest
        | VerifyTask
        | RejectPersonRequest
        | ApprovePersonRequest
        | NotMeKnowledge
        | NotMeRequest
        | WithdrawPersonRequest => Ok(RepeatAccess::Roles(WRITE_ROLES)),
    }
}

async fn authorize_cancel_repeat(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
    role: SpaceRole,
) -> Result<(), SpaceError> {
    let CallTarget::Object(crate::TargetKind::Task, id) = target else {
        return Err(SpaceAccessError::PermissionRequired.into());
    };
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_random_id(id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let sponsor = if task.state == "planned" {
        task.planner_person_id.unwrap_or(task.person_id)
    } else {
        task.person_id
    };
    if (caller.is_agent() && task.agent_id != caller.agent_id())
        || (!caller.is_agent()
            && !matches!(role, SpaceRole::Owner | SpaceRole::Admin)
            && sponsor.to_string() != caller.person_id)
    {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    Ok(())
}
