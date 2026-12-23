use std::collections::HashMap;

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use uuid::Uuid;

use super::{HomeError, HomePinKind};
use crate::domain::space_access::{READ_ROLES, check_space, read_operation_allowed};
use crate::domain::stored::require_stored_id;
use crate::entity::space_goal as goal;
use crate::repository::{KnowledgeRepository, SpaceRepository};
use crate::{CallTarget, Caller, OperationAccess, SpaceAccessError, Write};

/// Checks what one write names: the person can read it and no erasure covers it.
/// The write guards the scopes this collects, all in one call, before it commits.
pub(super) struct Targets<'a> {
    write: &'a Write<'a>,
    caller: &'a Caller,
    spaces: HashMap<String, Uuid>,
    scopes: Vec<Scope>,
}

impl<'a> Targets<'a> {
    pub(super) fn new(write: &'a Write<'a>, caller: &'a Caller) -> Self {
        Self {
            write,
            caller,
            spaces: HashMap::new(),
            scopes: Vec::new(),
        }
    }

    pub(super) fn write(&self) -> &'a Write<'a> {
        self.write
    }

    pub(super) fn into_scopes(self) -> Vec<Scope> {
        self.scopes
    }

    /// The ID of the space `reference` names, checked once per write.
    pub(super) async fn space(&mut self, reference: &str) -> Result<Uuid, HomeError> {
        if let Some(id) = self.spaces.get(reference) {
            return Ok(*id);
        }
        let access = OperationAccess::Read(self.write.handle());
        let found = check_space(access, self.caller, reference, READ_ROLES).await?;
        let id = found.space.id;
        self.kept(ScopeKind::Space, id).await?;
        self.allowed(id, "get_space").await?;
        self.spaces.insert(reference.to_owned(), id);
        Ok(id)
    }

    /// The space of a goal or published entry; an unreadable one answers as an unknown one does.
    pub(super) async fn pinned(&mut self, kind: HomePinKind, id: Uuid) -> Result<Uuid, HomeError> {
        let tx = self.write.transaction();
        let tenant = require_stored_id(&self.caller.tenant_id)?;
        let (space, operation) = match kind {
            HomePinKind::Entry => {
                let repository = KnowledgeRepository::builder().connection(tx).build();
                let space = repository
                    .space_of(&self.caller.tenant_id, &id.to_string(), true)
                    .await?;
                (space, "get_knowledge")
            }
            HomePinKind::Goal => {
                let found = goal::Entity::find_by_id(id)
                    .filter(goal::Column::TenantId.eq(tenant))
                    .one(tx)
                    .await?;
                (found.map(|goal| goal.space_id), "get_goal")
            }
        };
        let space = space.ok_or(HomeError::NotFound)?;
        self.kept(ScopeKind::Record, id).await?;
        // Only an ID of this tenant's live space: a slug may have a UUID's shape.
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(&space.to_string())
            .await?
            .filter(|found| found.tenant_id == tenant)
            .ok_or(HomeError::NotFound)?;
        let access = OperationAccess::Read(self.write.handle());
        check_space(access, self.caller, &space.to_string(), READ_ROLES)
            .await
            .map_err(hidden)?;
        self.kept(ScopeKind::Space, space).await?;
        self.allowed(space, operation).await?;
        Ok(space)
    }

    async fn kept(&mut self, kind: ScopeKind, id: Uuid) -> Result<(), HomeError> {
        let scope = Scope { kind, id };
        let erased = covering_tombstones(self.write.transaction(), &[scope])
            .await
            .map_err(anyhow::Error::from)?
            .iter()
            .any(|row| row.cause != ErasureCause::Removal);
        if erased {
            return Err(HomeError::NotFound);
        }
        self.scopes.push(scope);
        Ok(())
    }

    async fn allowed(&self, space: Uuid, operation: &'static str) -> Result<(), HomeError> {
        let space = space.to_string();
        let allowed = read_operation_allowed(
            self.write.transaction(),
            self.write.state(),
            self.caller,
            CallTarget::Space(&space),
            operation,
        )
        .await?;
        if !allowed {
            return Err(HomeError::NotFound);
        }
        Ok(())
    }
}

fn hidden(error: SpaceAccessError) -> HomeError {
    match error {
        SpaceAccessError::Caller(error) => error.into(),
        SpaceAccessError::Database(error) => error.into(),
        SpaceAccessError::Internal(error) => error.into(),
        _ => HomeError::NotFound,
    }
}
