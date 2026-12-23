use std::collections::BTreeSet;

use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

use crate::domain::key::{KeyKind, format_key};
use crate::domain::{display_name_or_derived, file_display_name};
use crate::entity::space_search_name::{ActiveModel, Column, Entity};
use crate::entity::{space, space_agent_file, space_goal, space_knowledge, space_task};
use crate::search_text::stored_name;

#[derive(Clone, Copy)]
pub(super) enum NameKind {
    File,
    Goal,
    Knowledge,
    Space,
    Task,
}

/// One record's row in the name index.
pub(super) struct SearchName {
    tenant_id: Uuid,
    space_id: Uuid,
    kind: NameKind,
    object_id: Uuid,
    name: String,
}

/// Keeps `space_search_name` in step with the five source tables, in their writes' transactions.
pub(super) struct SearchNameRepository<'a, C>(pub &'a C);

impl NameKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Goal => "goal",
            Self::Knowledge => "knowledge",
            Self::Space => "space",
            Self::Task => "task",
        }
    }
}

impl From<&space_agent_file::Model> for SearchName {
    fn from(file: &space_agent_file::Model) -> Self {
        let key = format_key(KeyKind::File, file.number);
        Self {
            tenant_id: file.tenant_id,
            space_id: file.space_id,
            kind: NameKind::File,
            object_id: file.id,
            name: stored_name([key.as_str(), &file_display_name(file)]),
        }
    }
}

impl From<&space_goal::Model> for SearchName {
    fn from(goal: &space_goal::Model) -> Self {
        let key = format_key(KeyKind::Goal, goal.number);
        Self {
            tenant_id: goal.tenant_id,
            space_id: goal.space_id,
            kind: NameKind::Goal,
            object_id: goal.id,
            name: stored_name([key.as_str(), &goal.title]),
        }
    }
}

impl From<&space_knowledge::Model> for SearchName {
    fn from(entry: &space_knowledge::Model) -> Self {
        let key = format_key(KeyKind::Knowledge, entry.number);
        let title = display_name_or_derived(&entry.path, entry.display_name.as_deref());
        Self {
            tenant_id: entry.tenant_id,
            space_id: entry.space_id,
            kind: NameKind::Knowledge,
            object_id: entry.id,
            name: stored_name([key.as_str(), &title, &entry.path]),
        }
    }
}

impl From<&space::Model> for SearchName {
    fn from(space: &space::Model) -> Self {
        Self {
            tenant_id: space.tenant_id,
            space_id: space.id,
            kind: NameKind::Space,
            object_id: space.id,
            name: stored_name([space.name.as_str()]),
        }
    }
}

impl From<&space_task::Model> for SearchName {
    fn from(task: &space_task::Model) -> Self {
        let key = format_key(KeyKind::Task, task.number);
        Self {
            tenant_id: task.tenant_id,
            space_id: task.space_id,
            kind: NameKind::Task,
            object_id: task.id,
            name: stored_name([key.as_str(), &task.title]),
        }
    }
}

impl<C: ConnectionTrait> SearchNameRepository<'_, C> {
    pub async fn insert(&self, row: impl Into<SearchName>) -> Result<(), DbErr> {
        Entity::insert(active_model(row.into()))
            .exec_without_returning(self.0)
            .await?;
        Ok(())
    }

    /// Never inserts, so a later write of a record can't bring back a purged row.
    pub async fn rename(&self, row: impl Into<SearchName>) -> Result<(), DbErr> {
        let row = row.into();
        Entity::update_many()
            .col_expr(Column::Name, Expr::value(row.name.clone()))
            .filter(Column::TenantId.eq(row.tenant_id))
            .filter(Column::Kind.eq(row.kind.as_str()))
            .filter(Column::ObjectId.eq(row.object_id))
            .filter(Column::Name.ne(row.name))
            .exec(self.0)
            .await?;
        Ok(())
    }

    /// An entry is named only while it is published and not removed.
    pub async fn set_or_remove(&self, entry: &space_knowledge::Model) -> Result<(), DbErr> {
        if entry.latest_version.is_none() || entry.deleted_at.is_some() {
            return self
                .remove(NameKind::Knowledge, &[(entry.tenant_id, entry.id)])
                .await;
        }
        let row = SearchName::from(entry);
        let changed = Expr::col((Entity, Column::Name)).ne(row.name.clone());
        Entity::insert(active_model(row))
            .on_conflict(
                OnConflict::columns([Column::TenantId, Column::Kind, Column::ObjectId])
                    .update_column(Column::Name)
                    .action_and_where(changed)
                    .to_owned(),
            )
            .exec_without_returning(self.0)
            .await?;
        Ok(())
    }

    /// Removes the rows of the `(tenant, record)` pairs.
    pub async fn remove(&self, kind: NameKind, records: &[(Uuid, Uuid)]) -> Result<(), DbErr> {
        for chunk in records.chunks(super::RESULT_BATCH) {
            let tenants = chunk.iter().map(|record| record.0).collect::<BTreeSet<_>>();
            Entity::delete_many()
                .filter(Column::TenantId.is_in(tenants))
                .filter(Column::Kind.eq(kind.as_str()))
                .filter(Column::ObjectId.is_in(chunk.iter().map(|record| record.1)))
                .exec(self.0)
                .await?;
        }
        Ok(())
    }
}

fn active_model(row: SearchName) -> ActiveModel {
    ActiveModel {
        tenant_id: Set(row.tenant_id),
        space_id: Set(row.space_id),
        kind: Set(row.kind.as_str().to_owned()),
        object_id: Set(row.object_id),
        name: Set(row.name),
    }
}
