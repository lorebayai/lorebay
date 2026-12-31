use std::collections::BTreeSet;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::extension::{postgres::PgExpr, sqlite::SqliteExpr};
use sea_orm::sea_query::{Condition, Expr, ExprTrait, Func, JoinType, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, FromQueryResult, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::notification::{ActiveModel, Column, Entity, Model};
use crate::entity::notification_code::{Column as CodeColumn, Entity as CodeEntity};
use crate::entity::notification_read::{Column as ReadColumn, Entity as ReadEntity};
use crate::repository::notification_generation::active_generation;
use crate::types::COMMENT_MENTIONED;
use crate::{ANSWER_NOT_SENT_KEY, InboxQuery, SPACES_REMOVED, UpdateKind};

pub(crate) type UpdateCandidate = (Uuid, i32, Uuid);

pub(crate) struct NotificationRows<'a, C> {
    connection: &'a C,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StoredUpdate {
    #[sea_orm(nested)]
    pub(crate) row: Model,
    pub(crate) read: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxBatchQuery<'a> {
    pub(crate) account_id: Uuid,
    #[builder(default = None)]
    pub(crate) after: Option<(DateTimeWithTimeZone, Uuid)>,
    #[builder(default = None)]
    pub(crate) agent_id: Option<Uuid>,
    pub(crate) limit: u64,
    pub(crate) newest_first: bool,
    pub(crate) since: DateTimeWithTimeZone,
    #[builder(default = None)]
    pub(crate) space_id: Option<Uuid>,
    pub(crate) tenant_id: Uuid,
    #[builder(default = None)]
    pub(crate) type_keys: Option<&'a [String]>,
    pub(crate) unread_only: bool,
    #[builder(default = None)]
    pub(crate) visible_spaces: Option<&'a [Uuid]>,
}

pub(crate) struct DigestPage {
    pub(crate) account: Uuid,
    pub(crate) tenant: Uuid,
    pub(crate) person: Uuid,
    pub(crate) start: DateTimeWithTimeZone,
    pub(crate) end: DateTimeWithTimeZone,
    pub(crate) before: Option<(DateTimeWithTimeZone, Uuid)>,
}

impl<'a, C: ConnectionTrait> NotificationRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn expired_before(
        &self,
        cutoff: DateTimeWithTimeZone,
        limit: u64,
    ) -> Result<Vec<UpdateCandidate>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Generation, Column::AccountId])
            .filter(Column::OccurredAt.lt(cutoff))
            .order_by_asc(Column::OccurredAt)
            .order_by_asc(Column::Id)
            .order_by_asc(Column::Generation)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn delete_expired(
        &self,
        cutoff: DateTimeWithTimeZone,
        candidates: &[UpdateCandidate],
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut claimed = Entity::find()
            .select_only()
            .columns([Column::Id, Column::Generation])
            .filter(
                Expr::tuple([Column::Id, Column::Generation, Column::AccountId].map(Expr::col))
                    .is_in(candidates.iter().map(|&(id, generation, account)| {
                        Expr::tuple([Expr::val(id), Expr::val(generation), Expr::val(account)])
                    })),
            )
            .filter(Column::OccurredAt.lt(cutoff))
            .order_by_asc(Column::Id)
            .order_by_asc(Column::Generation);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            claimed = claimed.lock_exclusive();
        }
        let keys = claimed
            .into_tuple::<(Uuid, i32)>()
            .all(self.connection)
            .await?;
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut delete = Entity::delete_many()
            .filter(
                Expr::tuple([Column::Id, Column::Generation].map(Expr::col)).is_in(
                    keys.into_iter().map(|(id, generation)| {
                        Expr::tuple([Expr::val(id), Expr::val(generation)])
                    }),
                ),
            )
            .into_query();
        delete.returning(Query::returning().columns([Column::Id, Column::AccountId]));
        self.connection
            .query_all(&delete)
            .await?
            .iter()
            .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
            .collect()
    }

    pub(crate) async fn generation_page(
        &self,
        generation: i32,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        let mut select = Entity::find()
            .select_only()
            .columns([Column::Id, Column::AccountId])
            .filter(Column::Generation.eq(generation));
        if let Some(after) = after {
            select = select.filter(Column::Id.gt(after));
        }
        select
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn delete_generation(
        &self,
        generation: i32,
        ids: &[Uuid],
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Generation.eq(generation))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn surviving_ids(&self, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .distinct()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn find_code(
        &self,
        account_id: Uuid,
        code: &str,
    ) -> Result<Option<StoredUpdate>, DbErr> {
        let reservation = Query::select()
            .column(CodeColumn::NotificationId)
            .from(CodeEntity)
            .and_where(CodeColumn::AccountId.eq(account_id))
            .and_where(CodeColumn::Code.eq(code))
            .take();
        with_read_state(account_id)
            .filter(Expr::col((Entity, Column::Id)).eq(Expr::from(reservation)))
            .into_model()
            .one(self.connection)
            .await
    }

    pub(crate) async fn insert_many(&self, rows: &[ActiveModel]) -> Result<Vec<Uuid>, DbErr> {
        let mut accounts = Vec::new();
        for batch in rows.chunks(INSERT_BATCH) {
            let mut insert = Entity::insert_many(batch.iter().cloned())
                .on_conflict(
                    OnConflict::columns([Column::Id, Column::Generation])
                        .do_nothing()
                        .to_owned(),
                )
                .as_query()
                .to_owned();
            insert.returning(Query::returning().columns([Column::AccountId]));
            for row in self.connection.query_all(&insert).await? {
                accounts.push(row.try_get("", "account_id")?);
            }
        }
        Ok(accounts)
    }

    pub(crate) async fn list(&self, query: &InboxQuery) -> Result<Vec<StoredUpdate>, DbErr> {
        let mut select = with_read_state(query.account_id).filter(namespace(query.tenant_id));
        if let Some(space_id) = query.space_id {
            select = select.filter(Column::SpaceId.eq(space_id));
        }
        if let Some(kind) = query.kind.as_deref() {
            select = select.filter(Column::Kind.eq(kind));
        }
        if let Some(agent_id) = query.agent_id {
            select = select.filter(Column::AgentId.eq(agent_id));
        }
        let mut cursor = select.cursor_by(Column::Id).into_model();
        cursor.desc().first(query.limit);
        if let Some(before) = query.before {
            cursor.after(before);
        }
        cursor.all(self.connection).await
    }

    pub(crate) async fn unread_in_window(
        &self,
        scope: &DigestPage,
        limit: u64,
    ) -> Result<Vec<StoredUpdate>, DbErr> {
        let mut select = with_read_state(scope.account)
            .filter(Column::TenantId.eq(scope.tenant))
            .filter(Column::PersonId.eq(scope.person))
            .filter(ReadColumn::NotificationId.is_null())
            .filter(Column::OccurredAt.gte(scope.start))
            .filter(Column::OccurredAt.lt(scope.end));
        if let Some((at, id)) = scope.before {
            select = select.filter(
                Condition::any().add(Column::OccurredAt.lt(at)).add(
                    Condition::all()
                        .add(Column::OccurredAt.eq(at))
                        .add(Column::Id.lt(id)),
                ),
            );
        }
        select
            .order_by_desc(Column::OccurredAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .into_model()
            .all(self.connection)
            .await
    }

    pub(crate) async fn recovery_accounts(
        &self,
        event_ids: &[Uuid],
        after: Option<Uuid>,
        fan_out: usize,
    ) -> Result<Vec<Uuid>, DbErr> {
        let mut accounts = BTreeSet::new();
        for ids in event_ids.chunks(QUERY_PART) {
            let mut query = Entity::find()
                .select_only()
                .column(Column::AccountId)
                .distinct()
                .filter(Column::Generation.in_subquery(active_generation()))
                .filter(Column::EventId.is_in(ids.iter().copied()))
                .order_by_asc(Column::AccountId)
                .limit(fan_out as u64);
            if let Some(after) = after {
                query = query.filter(Column::AccountId.gt(after));
            }
            for account in query.into_tuple::<Uuid>().all(self.connection).await? {
                accounts.insert(account);
                if accounts.len() > fan_out {
                    accounts.pop_last();
                }
            }
        }
        Ok(accounts.into_iter().collect())
    }

    pub(crate) async fn mention_accounts(
        &self,
        (tenant, record, comment): (Uuid, Uuid, Uuid),
        after: Option<Uuid>,
        fan_out: usize,
    ) -> Result<Vec<Uuid>, DbErr> {
        let fields = Expr::col(Column::Fields);
        let comment_id = if self.connection.get_database_backend() == DbBackend::Postgres {
            PgExpr::cast_json_field(fields, "comment_id")
        } else {
            SqliteExpr::cast_json_field(fields, "comment_id")
        };
        let mut query = Entity::find()
            .select_only()
            .column(Column::AccountId)
            .distinct()
            .filter(Column::Generation.in_subquery(active_generation()))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RecordId.eq(record))
            .filter(Column::TypeKey.eq(COMMENT_MENTIONED))
            .filter(comment_id.eq(comment.to_string()))
            .order_by_asc(Column::AccountId)
            .limit(fan_out as u64);
        if let Some(after) = after {
            query = query.filter(Column::AccountId.gt(after));
        }
        query.into_tuple().all(self.connection).await
    }

    pub(crate) async fn inbox_batch(
        &self,
        q: &InboxBatchQuery<'_>,
    ) -> Result<Vec<StoredUpdate>, DbErr> {
        if q.type_keys.is_some_and(<[String]>::is_empty) {
            return Ok(Vec::new());
        }
        let mut s = with_read_state(q.account_id)
            .filter(namespace(q.tenant_id))
            .filter(Column::OccurredAt.gte(q.since));
        if let Some(space) = q.space_id {
            s = s.filter(Column::SpaceId.eq(space));
        } else if let Some(vis) = q.visible_spaces {
            let cond = Condition::any()
                .add(Column::SpaceId.is_null())
                .add(Column::TypeKey.is_in([ANSWER_NOT_SENT_KEY, "tokens.stopped"]))
                .add(
                    Condition::all()
                        .add(Column::TypeKey.eq(SPACES_REMOVED))
                        .add(Column::Kind.ne(UpdateKind::Org.key())),
                );
            s = s.filter(if vis.is_empty() {
                cond
            } else {
                cond.add(Column::SpaceId.is_in(vis.iter().copied()))
            });
        }
        if let Some(keys) = q.type_keys {
            s = s.filter(Column::TypeKey.is_in(keys.iter().cloned()));
        }
        if let Some(agent) = q.agent_id {
            s = s.filter(Column::AgentId.eq(agent));
        }
        if q.unread_only {
            s = s.filter(ReadColumn::NotificationId.is_null());
        }
        if let Some(after) = q.after {
            s = s.filter(after_position(after, q.newest_first));
        }
        s = if q.newest_first {
            s.order_by_desc(Column::OccurredAt)
                .order_by_desc(Column::Id)
        } else {
            s.order_by_asc(Column::OccurredAt).order_by_asc(Column::Id)
        };
        s.limit(q.limit).into_model().all(self.connection).await
    }

    pub(crate) async fn unread_count(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<(Option<Uuid>, String, Option<String>, i64)>, DbErr> {
        with_read_state(account_id)
            .select_only()
            .columns([Column::SpaceId, Column::TypeKey, Column::Kind])
            .column_as(
                Expr::from(Func::count(Expr::col((Entity, Column::Id)))),
                "unread",
            )
            .filter(namespace(tenant_id))
            .filter(ReadColumn::NotificationId.is_null())
            .group_by(Column::SpaceId)
            .group_by(Column::TypeKey)
            .group_by(Column::Kind)
            .into_tuple::<(Option<Uuid>, String, Option<String>, i64)>()
            .all(self.connection)
            .await
    }
}

// Seventeen values per row fit below 999 SQL parameters.
const INSERT_BATCH: usize = 58;

fn namespace(tenant_id: Uuid) -> Condition {
    Condition::any()
        .add(Column::TenantId.eq(tenant_id))
        .add(Column::TenantId.is_null())
}

fn with_read_state(account_id: Uuid) -> Select<Entity> {
    Entity::find()
        .column_as(ReadColumn::NotificationId.is_not_null(), "read")
        .join(
            JoinType::LeftJoin,
            Entity::belongs_to(ReadEntity)
                .from((Column::Id, Column::AccountId))
                .to((ReadColumn::NotificationId, ReadColumn::AccountId))
                .into(),
        )
        .filter(Column::AccountId.eq(account_id))
        .filter(Column::Generation.in_subquery(active_generation()))
}

fn after_position((at, id): (DateTimeWithTimeZone, Uuid), newest_first: bool) -> Condition {
    let (past_at, past_id) = if newest_first {
        (Column::OccurredAt.lt(at), Column::Id.lt(id))
    } else {
        (Column::OccurredAt.gt(at), Column::Id.gt(id))
    };
    Condition::any()
        .add(past_at)
        .add(Condition::all().add(Column::OccurredAt.eq(at)).add(past_id))
}

// Bounds query bind parameters independently of the event read batch.
const QUERY_PART: usize = 100;
