use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::entity::space::Model;
use crate::operation::OperationAccess;
use crate::repository::{SpaceRepository, SpaceSlugRepository};
use crate::{
    Caller, LibraryState, OperationHandle, TenantError, TenantKind, person_by_id,
    require_live_tenant, resolve_tenant_slug,
};

use super::stored::stored_id;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceAccessError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Space not found")]
    NotFound,
    #[error("The space role does not allow this operation")]
    PermissionRequired,
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl SpaceAccessError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::NotFound => "space.not_found",
            Self::PermissionRequired => "space.permission_required",
            Self::Tenant(error) => error.code(),
        }
    }
}

/// The caller's own namespace, by a current or retained slug.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Namespace {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub kind: TenantKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceRole {
    Admin,
    Contributor,
    Owner,
    Viewer,
}

#[derive(Debug, Error)]
#[error("Invalid space role")]
pub struct SpaceRoleError;

impl TryFrom<&str> for SpaceRole {
    type Error = SpaceRoleError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "admin" => Ok(Self::Admin),
            "contributor" => Ok(Self::Contributor),
            "owner" => Ok(Self::Owner),
            "viewer" => Ok(Self::Viewer),
            _ => Err(SpaceRoleError),
        }
    }
}

impl SpaceRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Contributor => "contributor",
            Self::Owner => "owner",
            Self::Viewer => "viewer",
        }
    }

    /// Caps a person's role for an agent acting on their behalf.
    pub fn for_agent(self) -> Self {
        match self {
            Self::Admin | Self::Owner => Self::Contributor,
            role => role,
        }
    }

    pub(super) fn for_caller(self, caller: &Caller) -> Self {
        if caller.agent_name.is_some() {
            self.for_agent()
        } else {
            self
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceReference {
    pub id: String,
}

/// A slug that doesn't resolve to the caller's live tenant, or a caller whose person isn't active in it, is `TenantError::NotFound`.
pub async fn read_namespace(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
) -> Result<Namespace, TenantError> {
    state
        .run_read(caller, "get_namespace", None, async |handle| {
            let transaction = handle.transaction();
            let tenant = resolve_tenant_slug(transaction, slug).await?;
            if tenant.id != caller.tenant_id {
                return Err(TenantError::NotFound);
            }
            person_by_id(transaction, &tenant.id, caller.person_id())
                .await?
                .filter(|person| person.removed_at.is_none())
                .ok_or(TenantError::NotFound)?;
            Ok(Namespace::builder()
                .id(tenant.id)
                .slug(tenant.slug)
                .name(tenant.name)
                .kind(caller.tenant_kind)
                .build())
        })
        .await
}

pub async fn resolve_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
) -> Result<SpaceReference, SpaceAccessError> {
    require_live_tenant(transaction, &caller.tenant_id).await?;
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    Ok(SpaceReference {
        id: space.id.to_string(),
    })
}

pub(super) const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Owner,
    SpaceRole::Viewer,
];
pub(super) const WRITE_ROLES: &[SpaceRole] =
    &[SpaceRole::Admin, SpaceRole::Contributor, SpaceRole::Owner];

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AuthorizedSpace {
    pub space: Model,
    pub slug: String,
    pub role: SpaceRole,
}

pub(crate) async fn tenant_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
) -> Result<(Model, String), SpaceAccessError> {
    let slugs = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let row = slugs
        .by_slug(&caller.tenant_id, slug)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let space_id = row.space_id.to_string();
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&space_id)
        .await?
        .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))
        .ok_or(SpaceAccessError::NotFound)?;
    if row.retained_at.is_none() {
        return Ok((space, row.slug));
    }
    let current = slugs
        .current(&space_id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    Ok((space, current.slug))
}

pub(super) async fn check_space(
    access: OperationAccess<'_>,
    caller: &Caller,
    slug: &str,
    allowed_roles: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let handle = access.handle();
    handle.check_live_tenant(&caller.tenant_id).await?;
    let (space, slug) = tenant_space(handle.transaction(), caller, slug).await?;
    access.check_space(&space.id.to_string())?;
    let role = role_in_space(access.state(), handle, caller, &space.id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if !allowed_roles.contains(&role) {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, slug, role })
}

pub(super) async fn role_in_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space_id: &str,
) -> anyhow::Result<Option<SpaceRole>> {
    Ok(state
        .roles()
        .role(handle, caller.person_id(), space_id)
        .await?
        .map(|role| role.for_caller(caller)))
}
