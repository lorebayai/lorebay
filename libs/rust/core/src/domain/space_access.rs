use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::entity::space::Model;
use crate::operation::OperationAccess;
use crate::repository::{SpaceRepository, SpaceSlugRepository};
use crate::{
    CallTarget, Caller, LibraryState, OrgRole, TenantError, TenantKind, person_by_id, read_role,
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
    pub address: String,
    pub role: Option<OrgRole>,
    pub permissions: Vec<String>,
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

    pub(crate) fn for_caller(self, caller: &Caller) -> Self {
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
        .run_read(caller, "get_namespace", CallTarget::None, async |handle| {
            let transaction = handle.transaction();
            let tenant = resolve_tenant_slug(transaction, slug).await?;
            if tenant.id != caller.tenant_id {
                return Err(TenantError::NotFound);
            }
            person_by_id(transaction, &tenant.id, caller.person_id())
                .await?
                .filter(|person| person.removed_at.is_none())
                .ok_or(TenantError::NotFound)?;
            if caller.tenant_kind == TenantKind::Org && caller.org_role.is_none() {
                return Err(anyhow::anyhow!("missing org role").into());
            }
            let permissions = state.permissions(transaction, caller).await?;
            let address = format!(
                "{}/{}",
                state.settings().web_base.trim_end_matches('/'),
                tenant.slug
            );
            Ok(Namespace::builder()
                .id(tenant.id)
                .slug(tenant.slug)
                .name(tenant.name)
                .kind(caller.tenant_kind)
                .address(address)
                .role(if caller.tenant_kind == TenantKind::Org {
                    caller.org_role
                } else {
                    None
                })
                .permissions(permissions)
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

/// The caller's space by its ID, else by a current or retained slug, with its current slug.
pub(crate) async fn tenant_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &str,
) -> Result<(Model, String), SpaceAccessError> {
    let spaces = SpaceRepository::builder().connection(transaction).build();
    let slugs = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let tenant = stored_id(&caller.tenant_id);
    // A slug may have a UUID's shape, so an ID naming no space in the tenant is tried as a slug.
    if let Some(found) = spaces
        .by_id(space)
        .await?
        .filter(|found| Some(found.tenant_id) == tenant)
    {
        let current = slugs
            .current(space)
            .await?
            .ok_or(SpaceAccessError::NotFound)?;
        return Ok((found, current.slug));
    }
    let row = slugs
        .by_slug(&caller.tenant_id, space)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let space_id = row.space_id.to_string();
    let found = spaces
        .by_id(&space_id)
        .await?
        .filter(|found| Some(found.tenant_id) == tenant)
        .ok_or(SpaceAccessError::NotFound)?;
    if row.retained_at.is_none() {
        return Ok((found, row.slug));
    }
    let current = slugs
        .current(&space_id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    Ok((found, current.slug))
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
    let role = role_in_space(handle.transaction(), caller, &space.id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if !allowed_roles.contains(&role) {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, slug, role })
}

pub(crate) async fn role_in_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
) -> anyhow::Result<Option<SpaceRole>> {
    Ok(read_role(transaction, caller.person_id(), space_id)
        .await?
        .map(|role| role.for_caller(caller)))
}
