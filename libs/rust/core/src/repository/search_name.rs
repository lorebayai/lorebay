use std::collections::BTreeSet;

use sea_orm::sea_query::{
    CaseStatement, Expr, ExprTrait, Func, OnConflict, Query, SelectStatement, SimpleExpr,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, FromQueryResult, QueryFilter, QueryOrder,
    QuerySelect, Select, Set,
};
use uuid::Uuid;

use crate::domain::key::{KeyKind, format_key};
use crate::domain::{display_name_or_derived, file_display_name};
use crate::entity::space_search_name::{ActiveModel, Column, Entity};
use crate::entity::{space, space_agent_file, space_goal, space_knowledge, space_task};
use crate::repository::knowledge::collated;
use crate::search_text::stored_name;

#[derive(Clone, Copy)]
pub(crate) enum NameKind {
    File,
    Goal,
    Knowledge,
    Space,
    Task,
}

/// One record's row in the name index.
pub(crate) struct SearchName {
    tenant_id: Uuid,
    space_id: Uuid,
    kind: NameKind,
    object_id: Uuid,
    name: String,
}

/// The columns of a Knowledge entry that name it, read without its stored body.
#[derive(FromQueryResult)]
pub(crate) struct KnowledgeName {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub number: i64,
    pub link_token: String,
    pub path: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
}

/// The name a record would be stored under now.
pub(crate) fn current_name(row: impl Into<SearchName>) -> String {
    row.into().name
}

/// The spaces a search reads rows of.
pub(crate) struct SearchSpaces {
    pub tenant: Uuid,
    /// The space whose rows come first.
    pub current: Option<Uuid>,
    /// Spaces whose records the caller can open.
    pub readable: SelectStatement,
    /// Spaces the caller sees from outside: the space itself, never its records.
    pub directory: Option<SelectStatement>,
}

impl SearchSpaces {
    pub fn of_records(&self, column: impl ColumnTrait) -> Expr {
        column.in_subquery(self.readable.clone())
    }

    pub fn of_spaces(&self, column: impl ColumnTrait) -> Expr {
        let readable = self.of_records(column);
        match &self.directory {
            Some(directory) => readable.or(column.in_subquery(directory.clone())),
            None => readable,
        }
    }

    /// The current space first, archived spaces last.
    pub fn order(&self, column: impl ColumnTrait) -> SimpleExpr {
        let archived = Query::select()
            .column(space::Column::Id)
            .from(space::Entity)
            .and_where(space::Column::TenantId.eq(self.tenant))
            .and_where(space::Column::State.eq("archived"))
            .to_owned();
        CaseStatement::new()
            .case(column.eq(self.current.unwrap_or_default()), 0)
            .case(column.in_subquery(archived), 2)
            .finally(1)
            .into()
    }
}

#[derive(FromQueryResult)]
pub(crate) struct SearchRow {
    pub object_id: Uuid,
    pub space_id: Uuid,
    pub kind: String,
    pub name: String,
    pub space_order: i32,
}

/// The spaces' own rows, or the rows of the records in them.
#[derive(Clone, Copy)]
pub(crate) enum NameRows {
    Records,
    Spaces,
}

/// Reads of the name index that see only the given spaces' rows.
pub(crate) struct SearchNames<'a, C>(pub &'a C, pub &'a SearchSpaces);

impl<C: ConnectionTrait> SearchNames<'_, C> {
    /// One kind's rows that hold every word, best first. `fold` leaves no `%`, `_` or `\`
    /// in a word, so `LIKE` needs no escaping.
    pub async fn matching(
        &self,
        kind: &str,
        words: &[&str],
        (offset, limit): (u64, u64),
    ) -> Result<Vec<SearchRow>, DbErr> {
        let phrase = words.join(" ");
        let rank: SimpleExpr = CaseStatement::new()
            .case(Column::Name.like(format!("%\n{phrase}\n%")), 0)
            .case(Column::Name.like(format!("%\n{phrase}%")), 1)
            .case(Column::Name.like(format!("% {phrase}%")), 2)
            .finally(3)
            .into();
        let rows = if kind == NameKind::Space.as_str() {
            NameRows::Spaces
        } else {
            NameRows::Records
        };
        let mut query = self.rows(Column::Kind.eq(kind), rows);
        for word in words {
            query = query.filter(Column::Name.like(format!("%{word}%")));
        }
        let backend = self.0.get_database_backend();
        query
            .order_by_asc(self.1.order(Column::SpaceId))
            .order_by_asc(rank)
            .order_by_asc(Func::char_length(Expr::col(Column::Name)))
            .order_by_asc(collated(backend, Expr::col(Column::Name)))
            .order_by_asc(Column::ObjectId)
            .offset(offset)
            .limit(limit)
            .into_model()
            .all(self.0)
            .await
    }

    /// Up to `limit` of those rows, current space and newest first.
    pub async fn newest(&self, rows: NameRows, limit: u64) -> Result<Vec<SearchRow>, DbErr> {
        let space = NameKind::Space.as_str();
        let kind = match rows {
            NameRows::Spaces => Column::Kind.eq(space),
            NameRows::Records => Column::Kind.ne(space),
        };
        self.rows(kind, rows)
            .order_by_asc(self.1.order(Column::SpaceId))
            .order_by_desc(Column::ObjectId)
            .limit(limit)
            .into_model()
            .all(self.0)
            .await
    }

    fn rows(&self, kind: Expr, rows: NameRows) -> Select<Entity> {
        let allowed = match rows {
            NameRows::Spaces => self.1.of_spaces(Column::SpaceId),
            NameRows::Records => self.1.of_records(Column::SpaceId),
        };
        Entity::find()
            .select_only()
            .columns([
                Column::ObjectId,
                Column::SpaceId,
                Column::Kind,
                Column::Name,
            ])
            .expr_as(self.1.order(Column::SpaceId), "space_order")
            .filter(Column::TenantId.eq(self.1.tenant))
            .filter(kind)
            .filter(allowed)
    }
}

/// Keeps `space_search_name` in step with the five source tables, in their writes' transactions.
pub(crate) struct SearchNameRepository<'a, C>(pub &'a C);

impl NameKind {
    pub(crate) const fn as_str(self) -> &'static str {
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
        Self::from(&KnowledgeName {
            id: entry.id,
            tenant_id: entry.tenant_id,
            space_id: entry.space_id,
            number: entry.number,
            link_token: entry.link_token.clone(),
            path: entry.path.clone(),
            display_name: entry.display_name.clone(),
            derived_display_name: entry.derived_display_name.clone(),
        })
    }
}

impl From<&KnowledgeName> for SearchName {
    fn from(entry: &KnowledgeName) -> Self {
        let key = format_key(KeyKind::Knowledge, entry.number);
        let title = display_name_or_derived(
            &entry.path,
            entry.display_name.as_deref(),
            entry.derived_display_name.as_deref(),
        );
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

    pub async fn insert_many<'a, R>(&self, rows: &'a [R]) -> Result<(), DbErr>
    where
        SearchName: From<&'a R>,
    {
        Entity::insert_many(rows.iter().map(|row| active_model(row.into())))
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
        self.upsert(SearchName::from(entry)).await
    }

    pub async fn set_attachment(&self, file: &space_agent_file::Model) -> Result<(), DbErr> {
        self.upsert(SearchName::from(file)).await
    }

    async fn upsert(&self, row: SearchName) -> Result<(), DbErr> {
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
