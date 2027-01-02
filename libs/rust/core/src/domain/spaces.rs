use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;

use chrono::Utc;
use lorebay_http::{ApiTime, present};
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use lorebay_types::{CursorBinding, SortKey, is_unseen, is_visible, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter, QuerySelect, Set, TryIntoModel,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::CallerError;
use super::TaskKeyword;
use super::agent_space_access::ended_host_join;
use super::agent_waiting::{SESSION_START_OPERATION, session_start_space_allowed};
use super::catch_up::LIVE_INSTANCE;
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
use super::space_slug::{checked_slug, claim_new_space_slug, free_space_slug, rename_space_slug};
use super::space_state::{SpaceEntry, open_space, open_space_for_visibility_change};
use super::storage_totals::{live_scope, live_space};
use super::tenant_input::TENANT_SLUG_MAX_BYTES;
use super::tenants::{TenantError, namespace_name, resolve_tenant, tenants_by_id};
use super::time::now_millis;
use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::{change_card, member, space, space_goal, space_person, space_tenant};
use crate::members::{PersonMemberRoles, person_join_target};
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    AgentFileRepository, KnowledgeRepository, MemberRepository, PersonRepository, RESULT_BATCH,
    SpaceRepository, SpaceSlugRepository, TaskRepository,
};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, LibrarySettings, LibraryState,
    Membership, MembershipPage, MembershipPosition, OperationHandle, OverLimit,
    PERSONAL_SPACES_SURFACE, SpaceRoleCap, TargetKind, TargetSpace, TaskTextError, TenantKind,
    TextSanitizer, Write, WriteOperation, WriteSubject, check_changed, check_length, fold_letters,
    folded_words, lock_tenant_for_space_state, messages, read_memberships, slug_from_name,
    space_of_target,
};

mod discovery;
pub use discovery::*;

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum SpaceError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    ArchiveConfirm(super::ArchivePreview),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    DeleteConfirm(super::DeletePreview),
    FeatureUnsupported,
    #[error(transparent)]
    Input(#[from] SpaceInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{}", self.message().english())]
    KeywordTooLong(OverLimit),
    NameChanged {
        name: String,
    },
    NotArchived,
    PreviewChanged(Box<super::ArchivePreview>),
    SlugTaken {
        slug: String,
        suggestion: String,
    },
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl SpaceError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::KeywordTooLong(_) => "request.invalid_query",
            Self::Access(error) => error.code(),
            Self::ArchiveConfirm(_) | Self::DeleteConfirm(_) => "validation.failed",
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::FeatureUnsupported => "server.feature_unsupported",
            Self::Input(_) => "request.invalid_body",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::NameChanged { .. } => "space.name_changed",
            Self::NotArchived => "space.not_archived",
            Self::PreviewChanged(_) => "request.preview_changed",
            Self::SlugTaken { .. } => "space.slug_taken",
            Self::Tenant(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::KeywordTooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::Access(error) => error.message(),
            Self::ArchiveConfirm(_) => {
                message!(messages, "core-validation-failed-space-archive-confirm")
            }
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::DeleteConfirm(_) => {
                message!(messages, "core-validation-failed-space-delete-confirm")
            }
            Self::FeatureUnsupported => {
                message!(messages, "core-server-feature-unsupported-personal-spaces")
            }
            Self::Input(error) => error.message(),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidPageSize(error) => error.message(),
            Self::NameChanged { name } => message!(
                messages,
                "core-space-name-changed",
                name = MessageValue::Text(name.clone())
            ),
            Self::NotArchived => message!(messages, "space-not-archived"),
            Self::PreviewChanged(_) => message!(messages, "core-preview-changed"),
            Self::SlugTaken { slug, suggestion } => message!(
                messages,
                "core-space-slug-taken",
                slug = MessageValue::Text(slug.clone()),
                suggestion = MessageValue::Text(suggestion.clone())
            ),
            Self::Tenant(error) => error.message(),
        }
    }
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum SpaceInputError {
    Empty(&'static str),
    InvalidAdders,
    InvalidAgentRole,
    InvalidHoldReason,
    InvalidJoiningRole,
    InvalidSlug,
    InvalidVisibility,
    NameMismatch,
    NoChanges,
    NulByte(&'static str),
    PersonalAdders,
    PersonalVisibility,
    ReservedSlug,
    SlugRequired {
        /// A free slug the person can give.
        suggestion: String,
    },
    TooManyChars(&'static str, crate::OverLimit),
}

impl SpaceInputError {
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Empty(field) | Self::NulByte(field) | Self::TooManyChars(field, _) => field,
            Self::InvalidSlug | Self::ReservedSlug | Self::SlugRequired { .. } => "slug",
            Self::InvalidAgentRole => "agent_role",
            Self::InvalidHoldReason => "reason",
            Self::InvalidJoiningRole => "joining_role",
            Self::InvalidAdders | Self::PersonalAdders => "adders",
            Self::InvalidVisibility | Self::PersonalVisibility => "visibility",
            Self::NameMismatch => "name",
            Self::NoChanges => "body",
        }
    }

    pub const fn field_code(&self) -> &'static str {
        match self {
            Self::Empty(_) | Self::NoChanges | Self::SlugRequired { .. } => "required",
            Self::InvalidAdders
            | Self::InvalidAgentRole
            | Self::InvalidHoldReason
            | Self::InvalidJoiningRole
            | Self::InvalidSlug
            | Self::InvalidVisibility
            | Self::NameMismatch
            | Self::NulByte(_)
            | Self::PersonalAdders
            | Self::PersonalVisibility
            | Self::ReservedSlug => "invalid",
            Self::TooManyChars(_, _) => "too_long",
        }
    }

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        let count = |value: usize| MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::Empty(_) => message!(messages, "core-validation-failed-empty"),
            Self::InvalidAdders => message!(messages, "core-validation-failed-space-adders"),
            Self::InvalidAgentRole => message!(messages, "core-validation-failed-space-agent-role"),
            Self::InvalidHoldReason => {
                message!(messages, "core-validation-failed-space-hold-reason")
            }
            Self::InvalidJoiningRole => {
                message!(messages, "core-validation-failed-space-joining-role")
            }
            Self::InvalidSlug => message!(
                messages,
                "core-validation-failed-space-slug",
                max = count(TENANT_SLUG_MAX_BYTES)
            ),
            Self::ReservedSlug => {
                message!(messages, "core-validation-failed-space-slug-reserved")
            }
            Self::InvalidVisibility => {
                message!(messages, "core-validation-failed-space-visibility")
            }
            Self::NameMismatch => message!(messages, "core-validation-failed-space-name-mismatch"),
            Self::NoChanges => message!(messages, "core-validation-failed-space-no-changes"),
            Self::NulByte(_) => message!(messages, "core-validation-failed-nul-byte"),
            Self::PersonalAdders => {
                message!(messages, "core-validation-failed-space-personal-adders")
            }
            Self::PersonalVisibility => {
                message!(messages, "core-validation-failed-space-personal-visibility")
            }
            Self::SlugRequired { .. } => {
                message!(messages, "core-validation-failed-space-slug-required")
            }
            Self::TooManyChars(_, length) => message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = count(length.limit),
                actual = count(length.actual)
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, utoipa::ToSchema)]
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

/// Who may add people to an Org space.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SpaceAdders {
    Contributors,
    Leads,
}

impl SpaceAdders {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Leads => "leads",
            Self::Contributors => "contributors",
        }
    }
}

impl TryFrom<&str> for SpaceAdders {
    type Error = SpaceInputError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "leads" => Ok(Self::Leads),
            "contributors" => Ok(Self::Contributors),
            _ => Err(SpaceInputError::InvalidAdders),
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

/// Returns the IDs of all Private spaces in a tenant in ID order, including archived ones
/// and excluding deleted and erased ones.
///
/// This is for the host's own rules, takes no lock and checks no caller; do not show its
/// answer to a person who can't find those spaces.
pub async fn private_space_ids_in<C: ConnectionTrait>(
    connection: &C,
    tenant_id: Uuid,
) -> Result<Vec<Uuid>, DbErr> {
    SpaceRepository::builder()
        .connection(connection)
        .build()
        .private_ids_in(tenant_id)
        .await
}

/// Counts active spaces, including held spaces, on the supplied connection.
/// Archived spaces still count toward the separate Private space count.
/// A missing, deleted, or erased tenant returns `SpaceAccessError::NotFound`.
pub async fn active_space_count_in<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
) -> Result<u64, SpaceAccessError> {
    let tenant = stored_id(tenant).ok_or(SpaceAccessError::NotFound)?;
    let spaces = Expr::col((space::Entity, space::Column::Id));
    let query = live_scope(tenant, None)
        .expr_as(Func::count(spaces), Alias::new("active_count"))
        .left_join(
            space::Entity,
            Expr::col((space::Entity, space::Column::TenantId))
                .equals((space_tenant::Entity, space_tenant::Column::Id))
                .and(Expr::col((space::Entity, space::Column::State)).eq("active"))
                .and(live_space()),
        )
        .group_by_col((space_tenant::Entity, space_tenant::Column::Id))
        .to_owned();
    let count = connection
        .query_one(&query)
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .try_get::<i64>("", "active_count")?;
    Ok(u64::try_from(count).map_err(anyhow::Error::from)?)
}

pub(crate) async fn live_archived_space(
    connection: &impl ConnectionTrait,
    tenant: &str,
    space: Option<&str>,
) -> Result<bool, DbErr> {
    let Some((tenant, id)) = stored_id(tenant).zip(space.and_then(stored_id)) else {
        return Ok(false);
    };
    let query = live_scope(tenant, Some(id))
        .and_where(Expr::col((space::Entity, space::Column::State)).eq("archived"))
        .to_owned();
    Ok(connection.query_one(&query).await?.is_some())
}

/// The address a new space asks for.
#[derive(Clone, Debug)]
enum NewSlug {
    /// The name makes none, so a person's create is refused until one is given.
    Ask,
    Given(String),
    /// `space` or the next free one, for an agent's create whose name makes none.
    Pick,
}

#[derive(Clone, Debug)]
pub struct NewSpace {
    name: String,
    slug: NewSlug,
    agent_ok: bool,
    agent_role: SpaceRole,
    visibility: Option<SpaceVisibility>,
}

impl NewSpace {
    /// A new space has no About line; `change_space` sets one.
    pub fn new(mut name: String, slug: Option<String>) -> Result<Self, SpaceInputError> {
        clean_space_name(&mut name)?;
        let slug = match slug.or_else(|| slug_from_name(&name)) {
            Some(slug) => NewSlug::Given(checked_slug(slug)?),
            None => NewSlug::Ask,
        };
        Ok(Self::with_slug(name, slug))
    }

    /// As `new`, but never refuses a name that sets no slug: the space takes `space` or the next free one.
    pub fn for_agent(mut name: String, slug: Option<String>) -> Result<Self, SpaceInputError> {
        clean_space_name(&mut name)?;
        let slug = match slug {
            Some(slug) => NewSlug::Given(checked_slug(slug)?),
            None => slug_from_name(&name)
                .and_then(|slug| checked_slug(slug).ok())
                .map_or(NewSlug::Pick, NewSlug::Given),
        };
        Ok(Self::with_slug(name, slug))
    }

    fn with_slug(name: String, slug: NewSlug) -> Self {
        Self {
            name,
            slug,
            agent_ok: false,
            agent_role: SpaceRole::Contributor,
            visibility: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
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

/// People by the role their cap allows.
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

#[derive(Clone, Debug, PartialEq, Eq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberPreview {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceSettings {
    pub joining_role: SpaceRole,
    /// None in a Personal namespace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adders: Option<SpaceAdders>,
    pub agent_ok: bool,
    pub agent_role: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceGoalHealth {
    #[builder(default = 0)]
    pub off_track: u64,
    #[builder(default = 0)]
    pub blocked_goal: u64,
    #[builder(default = 0)]
    pub at_risk: u64,
    #[builder(default = 0)]
    pub update_missing: u64,
    #[builder(default = 0)]
    pub on_track: u64,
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
    // MCP results serialize this struct; agents read people with `list_members`.
    #[serde(skip_serializing)]
    #[builder(default = Vec::new())]
    pub member_preview: Vec<SpaceMemberPreview>,
    pub created_at: i64,
    /// When the caller joined, filled by the space list alone.
    // Skipped so that agents' answers stay as short as they were.
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub joined_at: Option<i64>,
    /// When the space last changed, filled by the space list alone.
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub last_change_at: Option<Option<ApiTime>>,
    /// Active goals counted by health, filled by the space list alone.
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub goal_health: Option<SpaceGoalHealth>,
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
    let mut previews = member_previews_by_id(transaction, tenant_id, &space_ids).await?;
    let space_role_cap = SpaceRoleCap::of(caller_person);
    let identities = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .identities(tenant_id, &space_ids, &settings.catalogs)
        .await?;
    items
        .into_iter()
        .map(|authorized| {
            let space_id = authorized.space.id;
            let identity = identities
                .get(&space_id)
                .ok_or(SpaceAccessError::NotFound)?;
            let visibility = stored_visibility(authorized.space.visibility.as_deref())?;
            let space_settings = stored_space_settings(&authorized.space, visibility)?;
            Ok(Space {
                id: space_id.to_string(),
                slug: authorized.slug,
                namespace: namespace.clone(),
                name: authorized.space.name,
                about: authorized.space.about,
                visibility,
                settings: space_settings,
                short_link: space_short_link(settings, &authorized.space.link_token),
                role: authorized.role,
                space_role_cap: space_role_cap.clone(),
                caller_person: caller_person.name.clone(),
                agent_ok: authorized.space.agent_ok,
                agent_role: authorized.space.agent_role,
                counts: counts.get(&space_id).cloned().unwrap_or_default(),
                member_preview: previews.remove(&space_id).unwrap_or_default(),
                created_at: wire_time(authorized.space.created_at),
                joined_at: None,
                last_change_at: None,
                goal_health: None,
                state: identity.state.clone(),
                archived_by: identity.archived_by.clone(),
                archived_at: identity.archived_at,
                hold: identity.hold.clone(),
                held: identity.hold.is_some(),
            })
        })
        .collect()
}

fn space_short_link(settings: &LibrarySettings, link_token: &str) -> Option<String> {
    settings
        .released
        .contains(crate::SHORT_LINKS_SURFACE)
        .then(|| short_link_address(&settings.web_base, LinkKind::Space, link_token))
}

pub(crate) fn stored_visibility(value: Option<&str>) -> Result<Option<SpaceVisibility>, DbErr> {
    value
        .map(SpaceVisibility::try_from)
        .transpose()
        .map_err(|error| DbErr::Type(error.to_string()))
}

fn stored_space_settings(
    space: &space::Model,
    visibility: Option<SpaceVisibility>,
) -> Result<SpaceSettings, DbErr> {
    Ok(SpaceSettings {
        joining_role: stored_joining_role(&space.joining_role)?,
        adders: visibility
            .map(|_| stored_adders(&space.adders))
            .transpose()?,
        agent_ok: space.agent_ok,
        agent_role: space.agent_role.clone(),
    })
}

pub(crate) fn stored_joining_role(value: &str) -> Result<SpaceRole, DbErr> {
    SpaceRole::try_from(value).map_err(|error| DbErr::Type(error.to_string()))
}

pub(crate) fn stored_adders(value: &str) -> Result<SpaceAdders, DbErr> {
    SpaceAdders::try_from(value).map_err(|error| DbErr::Type(error.to_string()))
}

pub(super) async fn space_namespace(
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

async fn member_previews_by_id(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<SpaceMemberPreview>>, DbErr> {
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .space_member_previews(tenant_id, space_ids)
        .await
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
    pub(super) async fn identity(
        &self,
        handle: OperationHandle<'_>,
    ) -> anyhow::Result<SpaceIdentity> {
        space_identity(handle, &self.space.id.to_string()).await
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
    adders: Option<SpaceAdders>,
    expected_name: Option<String>,
}

/// The settings a `change_space` Approval asks for and stores, before they are checked.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SpaceChangeArguments {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    // Only `about` takes null, which clears it, as on the person's own change.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub about: Option<Option<String>>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_role: Option<SpaceRole>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub visibility: Option<SpaceVisibility>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub joining_role: Option<SpaceRole>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub adders: Option<SpaceAdders>,
}

impl TryFrom<SpaceChangeArguments> for SpaceChanges {
    type Error = SpaceInputError;

    fn try_from(asked: SpaceChangeArguments) -> Result<Self, SpaceInputError> {
        Self::with_access(
            asked.name,
            asked.about,
            asked.slug,
            (asked.agent_ok, asked.agent_role),
            (asked.visibility, asked.joining_role, asked.adders),
        )
    }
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
        Self::with_access(
            name,
            about,
            slug,
            (agent_ok, agent_role),
            (None, None, None),
        )
    }

    pub fn with_access(
        name: Option<String>,
        about: Option<Option<String>>,
        slug: Option<String>,
        (agent_ok, agent_role): (Option<bool>, Option<SpaceRole>),
        (visibility, joining_role, adders): (
            Option<SpaceVisibility>,
            Option<SpaceRole>,
            Option<SpaceAdders>,
        ),
    ) -> Result<Self, SpaceInputError> {
        if name.is_none()
            && about.is_none()
            && slug.is_none()
            && agent_ok.is_none()
            && agent_role.is_none()
            && visibility.is_none()
            && joining_role.is_none()
            && adders.is_none()
        {
            return Err(SpaceInputError::NoChanges);
        }
        let (mut name, mut about) = (name, about);
        if let Some(name) = &mut name {
            clean_space_name(name)?;
        }
        if let Some(Some(about)) = &mut about {
            TextSanitizer::new().clean(about, "about");
            validate_required("about", about)?;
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
            adders,
            expected_name: None,
        })
    }

    /// Requires the space's current name to match before applying the change.
    pub fn with_expected_name(mut self, expected_name: String) -> Self {
        self.expected_name = Some(expected_name);
        self
    }

    pub(super) fn limit_subject(&self) -> Option<WriteSubject<'static>> {
        self.visibility.map(WriteSubject::SpaceVisibility)
    }

    pub(super) fn refuse_in_namespace(&self, kind: TenantKind) -> Result<(), SpaceInputError> {
        if kind == TenantKind::Personal && self.visibility.is_some() {
            return Err(SpaceInputError::PersonalVisibility);
        }
        if kind == TenantKind::Personal && self.adders.is_some() {
            return Err(SpaceInputError::PersonalAdders);
        }
        Ok(())
    }

    pub(super) fn only_open_visibility(&self) -> bool {
        self.visibility == Some(SpaceVisibility::Open)
            && self.name.is_none()
            && self.about.is_none()
            && self.slug.is_none()
            && self.agent_ok.is_none()
            && self.agent_role.is_none()
            && self.joining_role.is_none()
            && self.adders.is_none()
    }
}

pub(crate) async fn begin_space_creation(
    write: &mut Write<'_>,
    caller: &Caller,
    mut input: NewSpace,
) -> Result<NewSpace, SpaceError> {
    check_personal_release(write.state().settings(), caller.tenant_kind)?;
    input.visibility = input.resolved_visibility(caller.tenant_kind)?;
    write
        .begin_operation(caller, WriteOperation::CreateSpace, CallTarget::None)
        .await??;
    write.allow_space_creation(caller, input.visibility).await?;
    Ok(input)
}

/// Checks personal-token space membership without locking the space row.
pub async fn check_personal_token_space_membership(
    write: &crate::Write<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<(Uuid, SpaceRole, String), SpaceError> {
    let authorized = super::space_access::check_space_membership(
        write.access(),
        caller,
        reference,
        super::space_access::READ_ROLES,
        true,
    )
    .await?;
    Ok((authorized.space.id, authorized.role, authorized.space.name))
}

/// Reads whether a live (non-deleted) space exists without taking locks.
pub async fn live_space_exists(tx: &DatabaseTransaction, space_id: Uuid) -> Result<bool, DbErr> {
    Ok(SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .is_some())
}

/// Reads whether an agent holds an active membership sponsored by `person_id` in a space.
pub async fn agent_active_in_space(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    person_id: Uuid,
    agent_id: Uuid,
) -> Result<bool, DbErr> {
    Ok(MemberRepository::builder()
        .connection(tx)
        .build()
        .by_agent(space_id, agent_id)
        .await?
        .is_some_and(|row| row.account_id == person_id && row.state == "active"))
}

/// Reads a live space's current display name without taking locks.
pub async fn live_personal_token_space_name(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    space_id: Uuid,
    catalogs: &Catalogs,
) -> Result<Option<String>, DbErr> {
    Ok(SpaceRepository::builder()
        .connection(tx)
        .build()
        .identities(tenant_id, &[space_id], catalogs)
        .await?
        .remove(&space_id)
        .map(|identity| identity.name))
}

/// Checks membership and locks the space before a personal token is created.
pub async fn check_personal_token_space(
    write: &mut Write<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<(Uuid, SpaceRole), SpaceError> {
    let authorized = super::space_access::check_space_membership(
        write.access(),
        caller,
        reference,
        super::space_access::READ_ROLES,
        true,
    )
    .await?;
    let locked = lock_space(write.transaction(), authorized).await?;
    let role = crate::read_role(
        write.transaction(),
        caller.person_id(),
        &locked.space.id.to_string(),
    )
    .await?
    .ok_or(SpaceAccessError::NotFound)?;
    Ok((locked.space.id, role))
}

pub async fn create_space(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
) -> Result<(Space, SpaceReference), SpaceError> {
    let input = begin_space_creation(write, caller, input).await?;
    let (authorized, caller_person, reference) =
        create_begun_space(write, caller, input, primary_key()).await?;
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
    space_id: Uuid,
) -> Result<(AuthorizedSpace, space_person::Model, SpaceReference), SpaceError> {
    check_length(&input.name, write.state().settings().core.texts.name)
        .map_err(|over| SpaceInputError::TooManyChars("name", over))?;
    let caller_person = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(TenantError::NotFound)?;
    let slug = match input.slug.clone() {
        NewSlug::Given(slug) => Some(slug),
        NewSlug::Pick => None,
        NewSlug::Ask => {
            let suggestion = free_space_slug(
                (
                    write.transaction(),
                    write.state().settings().core.new_name_tries,
                ),
                &caller.tenant_id,
            )
            .await?;
            return Err(SpaceInputError::SlugRequired { suggestion }.into());
        }
    };
    let now = write.now_millis()?;
    let space = insert_space(write, caller, &input, space_id, now).await?;
    let reference = SpaceReference {
        id: space.id.to_string(),
    };
    let slug = claim_new_space_slug(
        (
            write.transaction(),
            write.state().settings().core.new_name_tries,
        ),
        &caller.tenant_id,
        &reference.id,
        slug,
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
            slug,
            role: roles.authorized().for_caller(caller),
        },
        caller_person,
        reference,
    ))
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
    options.validate(state.settings().core.pages.largest)?;
    let call = CallContext {
        caller,
        operation: SESSION_START_OPERATION.into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(SpaceError::from)?;
    let hash = space_cursor_scope(caller, None, SpaceView::Active, None)?;
    let binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let position = space_position(&binding, &options)?;
    space_page_in(
        state,
        handle,
        caller,
        (
            options,
            (None, None),
            SpaceView::Active,
            SESSION_START_OPERATION,
        ),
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
    options.validate(state.settings().core.pages.largest)?;
    let hash = space_cursor_scope(caller, q, view, None)?;
    let binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let position = space_position(&binding, &options)?;
    state
        .run_read(caller, operation, CallTarget::None, async |handle| {
            space_page_in(
                state,
                handle,
                caller,
                (options, (q, None), view, operation),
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
    (options, (q, visibility), view, operation): (
        PageOptions,
        SpaceFilters<'_>,
        SpaceView,
        &'static str,
    ),
    (binding, position): (&CursorBinding, Option<(String, String)>),
) -> Result<Page<Space>, SpaceError> {
    handle.check_live_tenant(&caller.tenant_id).await?;
    let caller_person = person_for(handle, caller).await?;
    let request = MembershipPage {
        token_space: caller.token_space(),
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
        visibility,
    };
    let mut joined = HashMap::new();
    let (spaces, has_more) = if operation == SESSION_START_OPERATION {
        session_space_page(state, handle, caller, request).await?
    } else {
        let mut memberships = caller_memberships(handle, caller, request).await?;
        let has_more = memberships.len() as u64 > options.page_size;
        memberships.truncate(options.page_size as usize);
        joined.extend(
            memberships
                .iter()
                .map(|membership| (membership.space_id.clone(), membership.joined_at)),
        );
        (
            membership_spaces(handle, caller, memberships).await?,
            has_more,
        )
    };
    let next_cursor = spaces.last().filter(|_| has_more).map(|row| {
        let name = SortKey::Text(row.space.name_folded.clone());
        encode_keyset(binding, name, row.space.id)
    });
    let space_ids: Vec<Uuid> = spaces.iter().map(|row| row.space.id).collect();
    let mut items = build_spaces(
        handle.transaction(),
        state.settings(),
        &caller.tenant_id,
        spaces,
        &caller_person,
    )
    .await?;
    for item in &mut items {
        item.joined_at = joined.get(&item.id).copied();
    }
    if operation != SESSION_START_OPERATION && !items.is_empty() {
        attach_space_list_facts(state, handle.transaction(), caller, &space_ids, &mut items)
            .await?;
    }
    Ok(Page { items, next_cursor })
}

async fn attach_space_list_facts(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_ids: &[Uuid],
    items: &mut [Space],
) -> Result<(), SpaceError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let last_changes = space_last_changes(tx, tenant, space_ids).await?;
    let mut goal_health = space_goal_health(state, tx, caller, tenant, space_ids).await?;
    for (&space_id, item) in space_ids.iter().zip(items) {
        item.last_change_at = Some(last_changes.get(&space_id).copied());
        item.goal_health = Some(goal_health.remove(&space_id).unwrap_or_default());
    }
    Ok(())
}

async fn space_last_changes(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, ApiTime>, DbErr> {
    if space_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, DateTimeWithTimeZone)> = change_card::Entity::find()
        .filter(change_card::Column::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(change_card::Column::TenantId.eq(tenant))
        .filter(change_card::Column::SpaceId.is_in(space_ids.iter().copied()))
        .filter(change_card::Column::MergedInto.is_null())
        .select_only()
        .column(change_card::Column::SpaceId)
        .column_as(change_card::Column::LastAt.max(), "last_change_at")
        .group_by(change_card::Column::SpaceId)
        .into_tuple()
        .all(tx)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(space_id, at)| (space_id, ApiTime(at.with_timezone(&Utc))))
        .collect())
}

async fn space_goal_health(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    tenant: Uuid,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, SpaceGoalHealth>, SpaceError> {
    if space_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, Uuid, Option<String>)> = space_goal::Entity::find()
        .filter(space_goal::Column::TenantId.eq(tenant))
        .filter(space_goal::Column::SpaceId.is_in(space_ids.iter().copied()))
        .filter(space_goal::Column::State.eq("active"))
        .filter(space_goal::Column::Health.is_in([
            "off_track",
            "blocked_goal",
            "at_risk",
            "update_missing",
            "on_track",
        ]))
        .filter(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Record,
            Expr::col((space_goal::Entity, space_goal::Column::Id)),
        )))
        .select_only()
        .column(space_goal::Column::Id)
        .column(space_goal::Column::SpaceId)
        .column(space_goal::Column::Health)
        .into_tuple()
        .all(tx)
        .await?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let answers = allow_goals(state, tx, caller, &rows).await?;
    let mut counts = HashMap::<Uuid, SpaceGoalHealth>::new();
    for ((_, space_id, health), answer) in rows.into_iter().zip(answers) {
        if matches!(answer, Allowance::Allowed) {
            record_goal_health(counts.entry(space_id).or_default(), health.as_deref());
        }
    }
    Ok(counts)
}

async fn allow_goals(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    rows: &[(Uuid, Uuid, Option<String>)],
) -> Result<Vec<Allowance>, SpaceError> {
    let keys: Vec<_> = rows.iter().map(|(id, _, _)| id.to_string()).collect();
    let calls: Vec<_> = keys
        .iter()
        .map(|key| CallContext {
            caller,
            operation: CallOperation::Read("get_goal"),
            target: CallTarget::Object(TargetKind::Goal, key),
            space: None,
            person_add: None,
            new_agent: false,
            host_kind: None,
        })
        .collect();
    let mut answers = Vec::with_capacity(calls.len());
    for batch in calls.chunks(RESULT_BATCH) {
        answers.extend(state.allow_caller_policy_batch(tx, batch).await?);
    }
    Ok(answers)
}

fn record_goal_health(counts: &mut SpaceGoalHealth, health: Option<&str>) {
    match health {
        Some("off_track") => counts.off_track += 1,
        Some("blocked_goal") => counts.blocked_goal += 1,
        Some("at_risk") => counts.at_risk += 1,
        Some("update_missing") => counts.update_missing += 1,
        Some("on_track") => counts.on_track += 1,
        _ => {}
    }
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
            .map(|row| (row.space.name_folded.clone(), row.space.id.to_string()));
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
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .agent_membership_page(request, caller.agent()?)
        .await?;
    let roles = roles_in_spaces(
        handle,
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

async fn has_reach(transaction: &DatabaseTransaction, caller: &Caller) -> Result<bool, DbErr> {
    if caller.is_agent() || caller.token_space().is_some() {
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
        .token_space(caller.token_space())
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
    let texts = &write.state().settings().core.texts;
    if let Some(name) = changes.name.as_deref() {
        check_changed(name, Some(&locked.space.name), texts.name)
            .map_err(|over| SpaceInputError::TooManyChars("name", over))?;
    }
    if let Some(Some(about)) = &changes.about {
        check_changed(about, locked.space.about.as_deref(), texts.about)
            .map_err(|over| SpaceInputError::TooManyChars("about", over))?;
    }
    let caller_person = person_for(write.handle(), caller).await?;
    let updated = apply_space_changes(write, caller, locked, changes).await?;
    build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        updated,
        caller_person,
    )
    .await
}

/// Writes `changes` to a space its caller has locked and may change.
pub(super) async fn apply_space_changes(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: AuthorizedSpace,
    changes: SpaceChanges,
) -> Result<AuthorizedSpace, SpaceError> {
    if let Some(expected) = &changes.expected_name
        && locked.space.name != *expected
    {
        return Err(SpaceError::NameChanged {
            name: locked.space.name,
        });
    }
    let Some((model, new_slug)) = planned_change(&locked.space, &locked.slug, changes)? else {
        write.finish_without_record();
        return Ok(locked);
    };
    persist_space_change(write, caller, model, locked, new_slug).await
}

/// The row and new address `changes` would write; none where the space already holds them.
pub(super) fn planned_change(
    space: &space::Model,
    slug: &str,
    changes: SpaceChanges,
) -> Result<Option<(space::ActiveModel, Option<String>)>, DbErr> {
    let new_slug = changes.slug.as_ref().filter(|new| **new != slug).cloned();
    let model = space_change_model(space, changes);
    let unchanged = new_slug.is_none() && model.clone().try_into_model()? == *space;
    Ok((!unchanged).then_some((model, new_slug)))
}

async fn lock_space_for_change(
    write: &Write<'_>,
    caller: &Caller,
    slug: &str,
    changes: &SpaceChanges,
) -> Result<AuthorizedSpace, SpaceError> {
    let access_setting = changes.joining_role.is_some() || changes.adders.is_some();
    let authorized = if changes.visibility.is_some() || access_setting {
        lock_tenant_for_space_state(write.transaction(), &caller.tenant_id).await?;
        let authorized =
            check_space_membership(write.access(), caller, slug, CHANGE_ROLES, false).await?;
        changes.refuse_in_namespace(caller.tenant_kind)?;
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
            changes.limit_subject(),
        )
        .await??;
    lock_space(write.transaction(), authorized).await
}

fn space_change_model(space: &space::Model, changes: SpaceChanges) -> space::ActiveModel {
    let mut model = space.clone().into_active_model();
    if let Some(name) = changes.name {
        model.name_folded = Set(fold_letters(&name));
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
    if let Some(adders) = changes.adders {
        model.adders = Set(adders.as_str().into());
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
        ("adders", json!(before.adders), json!(after.adders)),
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
            (
                write.transaction(),
                write.state().settings().core.new_name_tries,
            ),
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
/// Adding a member goes through `write_add_member_once` instead.
pub async fn authorize_repeat(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    if matches!(
        operation,
        WriteOperation::AddMember
            | WriteOperation::ChangeMember
            | WriteOperation::ChangeSpace
            | WriteOperation::LeaveSpace
            | WriteOperation::RemoveMember
            | WriteOperation::RotateJoinCode
    ) {
        caller.person()?;
    }
    state
        .run_read_after(
            caller,
            (operation, target),
            async |handle| {
                if operation == WriteOperation::JoinSpace && !caller.is_agent() {
                    let CallTarget::Space(space) = target else {
                        return Err(SpaceAccessError::NotFound.into());
                    };
                    person_join_target(handle, caller, space).await?;
                }
                Ok(())
            },
            async |handle, ()| authorize_repeat_in(state, handle, caller, operation, target).await,
        )
        .await
}

async fn authorize_repeat_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    if operation == WriteOperation::ProposeGoalChange {
        return super::goals::authorize_change_proposal_repeat(handle, caller, target).await;
    }
    let roles = match repeat_roles(caller, operation)? {
        RepeatAccess::Roles(roles) => roles,
        RepeatAccess::Reach => {
            let CallTarget::Space(slug) = target else {
                return Err(SpaceAccessError::NotFound.into());
            };
            reach_space(handle, caller, slug).await?;
            return Ok(());
        }
        RepeatAccess::GoalDecision => {
            return super::goals::authorize_decision_repeat(
                state, handle, caller, operation, target,
            )
            .await;
        }
        RepeatAccess::GoalOwner => {
            return super::goals::authorize_owner_repeat(handle, caller, target).await;
        }
        RepeatAccess::Leave => {
            caller.person()?;
            return Ok(());
        }
        RepeatAccess::Pin => {
            let CallTarget::Space(space) = target else {
                return Err(SpaceAccessError::NotFound.into());
            };
            super::pins::authorize_pin_write(handle, caller, space).await?;
            return Ok(());
        }
        RepeatAccess::Export => {
            return super::exports::authorize_export_repeat(state, handle, caller, target).await;
        }
        RepeatAccess::PersonalContext(action) => {
            return authorize_personal_context_repeat(state, handle, caller, action, target).await;
        }
    };
    authorize_repeat_target(handle, caller, operation, target, roles).await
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
        require_goal_creator_role(operation, &authorized)?;
        if matches!(
            operation,
            WriteOperation::ChangeSpaceLayout
                | WriteOperation::ChangeSpaceTemplate
                | WriteOperation::DismissSetupCard
                | WriteOperation::RestoreSpaceLayout
        ) {
            super::space_layout::require_lead(&authorized)?;
        }
        if operation == WriteOperation::EraseKnowledge {
            super::knowledge_erase::require_erase_owner(&authorized.space, authorized.role)?;
        }
        if operation == WriteOperation::RemoveComment {
            super::comments::require_removal_owner(&authorized)?;
        }
        authorize_space_task_repeat(handle, caller, (operation, target, authorized.role)).await?;
    }
    Ok(())
}

async fn authorize_space_task_repeat(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (operation, target, role): (WriteOperation, CallTarget<'_>, SpaceRole),
) -> Result<(), SpaceError> {
    if matches!(
        operation,
        WriteOperation::CancelTask | WriteOperation::RemoveTaskBlocker
    ) {
        authorize_cancel_repeat(handle, caller, target, role).await?;
    }
    if matches!(
        operation,
        WriteOperation::ChangeTask | WriteOperation::FinishTask
    ) && !matches!(role, SpaceRole::Owner | SpaceRole::Admin)
    {
        authorize_task_change_repeat(handle, caller, target).await?;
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
        .token_space(caller.token_space())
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
    handle: OperationHandle<'_>,
    space_id: &str,
) -> anyhow::Result<SpaceIdentity> {
    SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .identity(space_id, handle.catalogs())
        .await?
        .ok_or_else(|| anyhow::anyhow!("Space has no current identity"))
}

pub(super) async fn lock_space(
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

const CURSOR_VERSION: u16 = 5;
pub(super) const CHANGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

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

fn check_personal_release(settings: &LibrarySettings, kind: TenantKind) -> Result<(), SpaceError> {
    if kind == TenantKind::Personal && !settings.released.contains(PERSONAL_SPACES_SURFACE) {
        return Err(SpaceError::FeatureUnsupported);
    }
    Ok(())
}

async fn insert_space(
    write: &Write<'_>,
    caller: &Caller,
    input: &NewSpace,
    space_id: Uuid,
    now: i64,
) -> Result<space::Model, SpaceError> {
    let link_token = reserve_link_token(
        write.transaction(),
        LinkKind::Space,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    Ok(SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space::ActiveModel {
            id: Set(space_id),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            name: Set(input.name.clone()),
            name_folded: Set(fold_letters(&input.name)),
            about: Set(None),
            visibility: Set(input
                .visibility
                .map(|visibility| visibility.as_str().into())),
            joining_role: Set(SpaceRole::Contributor.as_str().into()),
            adders: Set(SpaceAdders::Leads.as_str().into()),
            link_token: Set(link_token),
            join_code: Set(Uuid::now_v7().simple().to_string()),
            agent_ok: Set(input.agent_ok),
            agent_role: Set(input.agent_role.as_str().to_owned()),
            next_task_number: Set(1),
            next_goal_number: Set(1),
            next_knowledge_number: Set(1),
            next_agent_file_number: Set(1),
            next_person_request_number: Set(1),
            next_suggestion_number: Set(1),
            next_decision_number: Set(1),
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
        agent_name_folded: Set(None),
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
        .live_by_ids(ids)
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

type SpaceFilters<'a> = (Option<&'a TaskKeyword>, Option<SpaceVisibility>);

fn space_cursor_scope(
    caller: &Caller,
    q: Option<&TaskKeyword>,
    view: SpaceView,
    visibility: Option<SpaceVisibility>,
) -> Result<String, SpaceError> {
    let words = q.map(|value| folded_words(value.as_str()));
    let scope = serde_json::to_string(&(&caller.tenant_id, words, view, visibility))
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
        SortKey::Text(name) if valid_space_position(&name, position.id) => {
            Ok(Some((name, position.id.to_string())))
        }
        _ => Err(SpaceError::InvalidCursor),
    }
}

fn valid_space_position(name: &str, id: Uuid) -> bool {
    !id.is_nil() && !name.contains('\0')
}

fn clean_space_name(name: &mut String) -> Result<(), SpaceInputError> {
    TextSanitizer::new().clean(name, "name");
    super::reject_nul(name, || SpaceInputError::NulByte("name"))?;
    if !name.chars().any(|c| !is_unseen(c) && is_visible(c)) {
        return Err(SpaceInputError::Empty("name"));
    }
    Ok(())
}

fn validate_required(field: &'static str, value: &str) -> Result<(), SpaceInputError> {
    super::reject_nul(value, || SpaceInputError::NulByte(field))?;
    if value.trim().is_empty() {
        return Err(SpaceInputError::Empty(field));
    }
    Ok(())
}

/// An agent's create that has passed the Entitlements and locked its person.
#[derive(Clone, Debug)]
pub struct BegunAgentSpace(NewSpace);

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedAgentSpace {
    #[serde(flatten)]
    pub space: Space,
    pub address: String,
    /// The person already had this space, with the agent in it: nothing was created.
    #[serde(skip)]
    #[builder(default = false)]
    pub existing: bool,
    /// This create gave the sign-in its first agent.
    #[serde(skip)]
    #[builder(default = false)]
    pub first_agent: bool,
}

/// The active space named exactly `name` that the caller's person owns and their agent is a member of.
pub async fn own_space_named(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    name: &str,
) -> Result<Option<Uuid>, SpaceError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let agent = require_stored_id(caller.agent()?)?;
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .owned_with_agent(tenant, (person, agent), name)
        .await?)
}

/// Where `asked` names another namespace than the caller's, or none, what an agent's create answers.
pub async fn created_namespace_refusal(
    state: &LibraryState,
    caller: &Caller,
    asked: &str,
) -> Result<Option<String>, SpaceError> {
    state
        .run_server_read(async |handle| {
            let transaction = handle.transaction();
            match resolve_tenant(transaction, asked).await {
                Ok(tenant) if tenant.id == caller.tenant_id => return Ok(None),
                Ok(_) | Err(TenantError::NotFound) => {}
                Err(error) => return Err(error.into()),
            }
            let (own, person) = refusal_names(transaction, caller).await?;
            Ok(Some(format!(
                "This connection works in {own} only, not in the organization you named. Nothing was created. Use that organization's own Lorebay connection. If there is none, ask {person} to copy its message from Lorebay."
            )))
        })
        .await
}

pub fn space_address(web_base: &str, namespace: &str, slug: &str) -> String {
    format!("{}/{namespace}/{slug}", web_base.trim_end_matches('/'))
}

/// What an agent's create answers where a join by that agent would wait for an OK.
#[expect(
    clippy::disallowed_methods,
    reason = "agent-only refusal stays English"
)]
pub(crate) async fn created_join_waiting(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Message, SpaceError> {
    let (own, person) = refusal_names(transaction, caller).await?;
    Ok(Message::verbatim(format!(
        "Nothing was created. New agents in {own} need an OK first, and only joining a space asks for it. Ask {person} to paste a space's join prompt here, from Agents in Lorebay. With no space to join, {person} can create one in Lorebay first."
    )))
}

/// The namespace's name and the person's, as a refused create says them.
async fn refusal_names(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(String, String), SpaceError> {
    let person = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .name;
    let tenant = tenants_by_id(transaction, from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or(SpaceAccessError::NotFound)?;
    let own = namespace_name(caller.tenant_kind, tenant.name).name;
    Ok((own, person))
}

/// Creates a space and admits an already verified agent in the same write.
///
/// Asks the join policy, with `new_agent` as a join of this agent would have it.
pub async fn create_space_for_agent_in(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewSpace,
    new_agent: bool,
) -> Result<CreatedAgentSpace, SpaceError> {
    caller.agent()?;
    let begun = begin_agent_space(write, caller, input).await?;
    create_begun_agent_space(write, caller, begun, new_agent).await
}

/// The first half of [`create_space_for_agent_in`], for an agent still to be named.
///
/// Asks the Entitlements and locks the caller's person, so call it before any row that refers to them.
pub async fn begin_agent_space(
    write: &mut Write<'_>,
    caller: &Caller,
    mut input: NewSpace,
) -> Result<BegunAgentSpace, SpaceError> {
    check_personal_release(write.state().settings(), caller.tenant_kind)?;
    input.visibility = input.resolved_visibility(caller.tenant_kind)?;
    write
        .begin_space_for_agent(caller, input.visibility)
        .await?;
    check_length(&input.name, write.state().settings().core.texts.name)
        .map_err(|over| SpaceInputError::TooManyChars("name", over))?;
    PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(TenantError::NotFound)?;
    Ok(BegunAgentSpace(input))
}

/// Finishes what [`begin_agent_space`] started in this write, as the agent `caller` carries.
pub async fn create_begun_agent_space(
    write: &mut Write<'_>,
    caller: &Caller,
    BegunAgentSpace(input): BegunAgentSpace,
    new_agent: bool,
) -> Result<CreatedAgentSpace, SpaceError> {
    let agent = caller.agent.as_ref().ok_or(CallerError::AgentNotNamed)?;
    // Creating a space joins it, and the write above is authorized as the sponsor alone.
    if let Some(error @ SpaceAccessError::AgentJoinWithdrawn { .. }) = Box::pin(ended_host_join(
        (write.transaction(), write.handle().catalogs()),
        caller,
    ))
    .await?
    {
        return Err(error.into());
    }
    write.act_as(caller);
    let space_id = primary_key();
    let target = TargetSpace {
        id: space_id.to_string(),
        name: input.name.clone(),
    };
    write
        .ask_created_space_join(caller, &target, (&agent.name, new_agent))
        .await?;
    let owner = (
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(caller.person_id())?,
    );
    write
        .charge_agent_write(owner, &agent.id, &agent.name)
        .await??;
    let (authorized, caller_person, _) = create_begun_space(write, caller, input, space_id).await?;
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
        existing: false,
        first_agent: false,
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
    new_agent: bool,
) -> Result<CreatedAgentSpace, SpaceError> {
    caller.agent()?;
    state
        .run_write(async |write| create_space_for_agent_in(write, caller, input, new_agent).await)
        .await
}

enum RepeatAccess {
    Export,
    GoalDecision,
    GoalOwner,
    Leave,
    PersonalContext(super::personal_context::PersonalContextAction),
    Pin,
    Reach,
    Roles(&'static [SpaceRole]),
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
fn repeat_roles(
    caller: &Caller,
    operation: WriteOperation,
) -> Result<RepeatAccess, SpaceAccessError> {
    use super::personal_context::PersonalContextAction;
    use WriteOperation::{
        AcceptTask, AddAccountEvent, AddCheckpoint, AddComment, AddExportContents, AddFileTexts,
        AddHomeOpen, AddMember, AddMute, AddPerson, AddPin, AddRenditions, AddRequestReminders,
        AddRun, AddressSuggestion, AnswerRequest, ApprovePersonRequest,
        ApprovePersonalContextProposal, ApproveRequest, ArchiveSpace, AskApproval, AskQuestion,
        BindAgentSession, BindGoal, CancelTask, ChangeAccountStop, ChangeAppearance,
        ChangeConnectTool, ChangeHomeLayout, ChangeHomePins, ChangeHomeTemplate,
        ChangeKnowledgeEntry, ChangeLapsedClaims, ChangeMember, ChangeNotificationSettings,
        ChangePassword, ChangePerson, ChangePersonGrants, ChangeProfile, ChangeQuietFlags,
        ChangeSession, ChangeSpace, ChangeSpaceHold, ChangeSpaceLayout, ChangeSpaceRoleCap,
        ChangeSpaceTemplate, ChangeTask, ChangeTenant, ChangeViewChoice, ClaimTask,
        CompleteAgentFile, CorrectSuggestion, CreateAccount, CreateAgentSignIn, CreateCliSignIn,
        CreateConfirmLink, CreateExport, CreateHomeLayout, CreateKnowledgeEntry, CreateSession,
        CreateSetupLink, CreateSpace, CreateStepUp, CreateTask, CreateTenant, CreateToken,
        DeclineAgent, DeclinePersonalContextProposal, DeclineRequest, DeclineSuggestion,
        DeclineTask, DeleteAccount, DeleteCliSignIn, DeleteComment, DeleteExpiredAccountLinks,
        DeleteExpiredAuthorizationCodes, DeleteExpiredDeviceSignInRequests, DeleteExpiredHandOffs,
        DeleteExpiredSignIns, DeleteFile, DeleteKnowledgeEntry, DeletePersonalContext,
        DeleteReadyExports, DeleteReplacedRefreshTokens, DeleteSession, DeleteSpace, DeleteTask,
        DeleteTenant, DeleteUnusedClients, DisconnectAgent, DisconnectSignIn, DismissKnowledge,
        DismissSetupCard, EditComment, EndAbandonedStores, EraseKnowledge, EraseRecordField,
        FinishTask, HandOffRequest, HideHomeSuggestion, HideSetupCard, JoinOrg, JoinSpace,
        JoinSpaceAsOwner, LeaveSpace, LinkFile, MarkInboxRead, MarkRequestOpened, MarkSeen,
        MarkUnusedAgentSignIn, MovePin, NotMeKnowledge, NotMeRequest, NotMeTask, OkAgent,
        PassPersonRequest, ProposePersonalContext, PursueGoal, ReadBackSuggestion, ReassignRequest,
        RecordKeyOutcome, RecordKnowledgeReads, RecordRequestPickup, RecordSpaceContextDelivery,
        RecordStepUpOpener, RecordSuggestionPickup, RefuseAgentFile, RegisterAgentFile,
        RejectPersonRequest, ReleaseGoal, RemoveAgent, RemoveComment, RemoveFile, RemoveMember,
        RemoveMute, RemovePerson, RemovePin, RemoveTaskBlocker, ReportFile, RestoreFile,
        RestoreHomeLayout, RestoreSpace, RestoreSpaceLayout, ReturnTask, ReviewDateKnowledge,
        ReviewTask, RevisePersonRequest, RevokeExports, RevokeToken, RollBackKnowledgeEntry,
        RotateJoinCode, RuleKnowledge, SetGoal, SetPersonalContext, StartTask, SubmitPersonRequest,
        SuggestGoal, SuggestTask, UpToDateKnowledge, VerifyTask, ViewKnowledge,
        WithdrawPersonRequest, WithdrawReport, WithdrawRequest, WithdrawSuggestion,
    };
    match operation {
        WriteOperation::MakeGoalStanding
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::DropGoal
        | WriteOperation::ReopenGoal => Ok(RepeatAccess::GoalOwner),
        WriteOperation::ApproveGoal
        | WriteOperation::DeclineGoal
        | WriteOperation::ConfirmGoal
        | WriteOperation::AckGoal
        | WriteOperation::AnswerGoal
        | WriteOperation::AcceptGoal
        | WriteOperation::OfferGoal
        | WriteOperation::NotYetGoal => Ok(RepeatAccess::GoalDecision),
        WriteOperation::AddFinding
        | WriteOperation::BlockGoal
        | WriteOperation::AddRound
        | WriteOperation::AddGoalUpdate
        | WriteOperation::AddSpendReport
        | WriteOperation::RevisePlan
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::AddGoalPeriods
        | WriteOperation::JoinGoal
        | PursueGoal
        | BindGoal
        | ReleaseGoal => Ok(RepeatAccess::Roles(WRITE_ROLES)),
        AddPin | MovePin | RemovePin => {
            caller.person()?;
            Ok(RepeatAccess::Pin)
        }
        ArchiveSpace | DeleteSpace | RestoreSpace => {
            caller.person()?;
            Ok(RepeatAccess::Roles(&[SpaceRole::Owner]))
        }
        DeleteFile => {
            caller.person()?;
            Ok(RepeatAccess::Roles(CHANGE_ROLES))
        }
        RemoveTaskBlocker => {
            caller.person()?;
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        CreateExport => {
            caller.person()?;
            Ok(RepeatAccess::Export)
        }
        AddMember | ChangeMember | ChangeSpace | RemoveMember | RotateJoinCode => {
            Ok(RepeatAccess::Roles(CHANGE_ROLES))
        }
        RestoreFile | ReviewDateKnowledge | ReassignRequest => {
            caller.person()?;
            Ok(RepeatAccess::Roles(CHANGE_ROLES))
        }
        CorrectSuggestion
        | SuggestGoal
        | SuggestTask
        | AddComment
        | DismissKnowledge
        | ViewKnowledge
        | ChangeKnowledgeEntry
        | WriteOperation::AttachKnowledge
        | CreateKnowledgeEntry
        | CreateSpace
        | DeclineAgent
        | DeleteComment
        | DeleteKnowledgeEntry
        | EditComment
        | OkAgent
        | RollBackKnowledgeEntry
        | RuleKnowledge
        | RemoveFile => {
            caller.person()?;
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        UpToDateKnowledge => Ok(RepeatAccess::Roles(WRITE_ROLES)),
        CompleteAgentFile | RegisterAgentFile if !caller.is_agent() => {
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        AddCheckpoint | AskApproval | ClaimTask | CompleteAgentFile | CreateTask | FinishTask
        | LinkFile | RegisterAgentFile | StartTask => {
            caller.agent()?;
            Ok(RepeatAccess::Roles(WRITE_ROLES))
        }
        WriteOperation::ProposeGoal | WriteOperation::ProposeGoalChange => {
            if !caller.is_agent() {
                return Err(SpaceAccessError::GoalDecisionOwnerRequired(message!(
                    messages,
                    "goal-propose-agent-only"
                )));
            }
            caller.agent()?;
            Ok(RepeatAccess::Roles(READ_ROLES))
        }
        MarkInboxRead | MarkSeen | EraseKnowledge | EraseRecordField | RemoveComment | SetGoal
        | AddHomeOpen | AddMute | RemoveMute | ChangeHomeLayout | ChangeHomePins
        | ChangeHomeTemplate | ChangeViewChoice | ChangeConnectTool | CreateHomeLayout
        | HideHomeSuggestion | RestoreHomeLayout | ChangeSpaceLayout | ChangeSpaceTemplate
        | RestoreSpaceLayout | HideSetupCard | DismissSetupCard | ReportFile | WithdrawReport => {
            caller.person()?;
            Ok(RepeatAccess::Roles(READ_ROLES))
        }
        JoinSpace if !caller.is_agent() => Ok(RepeatAccess::Roles(READ_ROLES)),
        JoinSpaceAsOwner => {
            caller.person()?;
            Ok(RepeatAccess::Reach)
        }
        LeaveSpace => {
            caller.person()?;
            Ok(RepeatAccess::Leave)
        }
        // An approval's own change can leave its approver a Viewer, who still reads its outcome.
        ApproveRequest | WithdrawRequest | WithdrawSuggestion | ReadBackSuggestion
        | AddressSuggestion | DeclineSuggestion => Ok(RepeatAccess::Roles(READ_ROLES)),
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
        | AnswerRequest
        | AskQuestion
        | WriteOperation::AskSponsor
        | BindAgentSession
        | CancelTask
        | ChangeAccountStop
        | ChangeAppearance
        | ChangeLapsedClaims
        | ChangeNotificationSettings
        | ChangePerson
        | ChangePersonGrants
        | ChangePassword
        | ChangeProfile
        | ChangeQuietFlags
        | ChangeSpaceHold
        | ChangeSpaceRoleCap
        | ChangeTask
        | ChangeTenant
        | CreateAccount
        | AddRun
        | CreateAgentSignIn
        | CreateToken
        | RevokeToken
        | CreateCliSignIn
        | DeleteCliSignIn
        | CreateSession
        | CreateSetupLink
        | CreateConfirmLink
        | CreateTenant
        | DeleteAccount
        | DeclineRequest
        | DeleteExpiredAccountLinks
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredHandOffs
        | DeleteExpiredDeviceSignInRequests
        | DeleteExpiredSignIns
        | DeleteReplacedRefreshTokens
        | AddAccountEvent
        | ChangeSession
        | DeleteSession
        | DeleteTask
        | DeleteTenant
        | DeleteUnusedClients
        | DisconnectAgent
        | DisconnectSignIn
        | EndAbandonedStores
        | AddFileTexts
        | AddRenditions
        | AddExportContents
        | DeleteReadyExports
        | RevokeExports
        | JoinOrg
        | JoinSpace
        | MarkUnusedAgentSignIn
        | PassPersonRequest
        | HandOffRequest
        | RecordKeyOutcome
        | RecordSuggestionPickup
        | RecordRequestPickup
        | MarkRequestOpened
        | RecordSpaceContextDelivery
        | CreateStepUp
        | RecordKnowledgeReads
        | RecordStepUpOpener
        | RefuseAgentFile
        | RemoveAgent
        | RemovePerson
        | ReviewTask
        | RevisePersonRequest
        | SubmitPersonRequest
        | VerifyTask
        | AcceptTask
        | DeclineTask
        | RejectPersonRequest
        | ApprovePersonRequest
        | NotMeKnowledge
        | NotMeRequest
        | NotMeTask
        | ReturnTask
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
        .token_space(caller.token_space())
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

fn require_goal_creator_role(
    operation: WriteOperation,
    authorized: &AuthorizedSpace,
) -> Result<(), SpaceError> {
    if matches!(
        operation,
        WriteOperation::SetGoal | WriteOperation::ProposeGoal | WriteOperation::ProposeGoalChange
    ) && authorized.role == SpaceRole::Viewer
    {
        return Err(SpaceAccessError::GoalRoleRequired {
            space: authorized.space.name.clone(),
        }
        .into());
    }
    Ok(())
}
