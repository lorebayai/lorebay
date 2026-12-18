use std::collections::HashSet;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, TryInsertResult,
};
use uuid::Uuid;

use crate::DigestFrequency;
use crate::entity::digest_setting::{ActiveModel, Column, Entity, Model};

pub(crate) struct DigestSettingRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> DigestSettingRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn due_page(
        &self,
        now: DateTimeWithTimeZone,
        after: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::NextSlotAt.lte(now))
            .filter(Column::Frequency.ne(DigestFrequency::Off.to_value()))
            .filter(Column::Fanout.is_null());
        if let Some((at, account)) = after {
            query = query.filter(
                Condition::any().add(Column::NextSlotAt.gt(at)).add(
                    Condition::all()
                        .add(Column::NextSlotAt.eq(at))
                        .add(Column::AccountId.gt(account)),
                ),
            );
        }
        query
            .order_by_asc(Column::NextSlotAt)
            .order_by_asc(Column::AccountId)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub(crate) async fn enabled_accounts(&self, accounts: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        let mut enabled = Vec::new();
        for batch in accounts.chunks(ACCOUNT_BATCH) {
            enabled.extend(
                Entity::find()
                    .select_only()
                    .column(Column::AccountId)
                    .filter(Column::AccountId.is_in(batch.iter().copied()))
                    .filter(Column::Frequency.ne(DigestFrequency::Off.to_value()))
                    .into_tuple::<Uuid>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(enabled)
    }

    pub(crate) async fn existing_accounts(
        &self,
        accounts: &[Uuid],
    ) -> Result<HashSet<Uuid>, DbErr> {
        let mut existing = HashSet::new();
        for batch in accounts.chunks(ACCOUNT_BATCH) {
            existing.extend(
                Entity::find()
                    .select_only()
                    .column(Column::AccountId)
                    .filter(Column::AccountId.is_in(batch.iter().copied()))
                    .into_tuple::<Uuid>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(existing)
    }

    pub(crate) async fn skip_quiet(&self, account_id: Uuid) -> Result<Option<bool>, DbErr> {
        Entity::find_by_id(account_id)
            .select_only()
            .column(Column::SkipQuiet)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub(crate) async fn find(&self, account_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(account_id).one(self.connection).await
    }

    pub(crate) async fn lock(&self, account_id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(account_id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub(crate) async fn lock_many(&self, accounts: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.is_in(accounts.iter().copied()))
            .order_by_asc(Column::AccountId);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    pub(crate) async fn recovering_page(
        &self,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::Fanout.is_not_null());
        if let Some(account) = after {
            query = query.filter(Column::AccountId.gt(account));
        }
        query
            .order_by_asc(Column::AccountId)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub(crate) async fn update(&self, row: ActiveModel) -> Result<(), DbErr> {
        if row.is_changed() {
            Entity::update(row).exec(self.connection).await?;
        }
        Ok(())
    }

    pub(crate) async fn insert_missing(&self, row: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(row)
            .on_conflict_do_nothing()
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn insert_missing_many(&self, rows: &[ActiveModel]) -> Result<u64, DbErr> {
        let mut inserted = 0_u64;
        // Eight bound columns per setting keep SQLite inserts below its parameter limit.
        for batch in rows.chunks(INSERT_BATCH) {
            if let TryInsertResult::Inserted(inserted_rows) =
                Entity::insert_many(batch.iter().cloned())
                    .on_conflict(
                        OnConflict::column(Column::AccountId)
                            .do_nothing()
                            .to_owned(),
                    )
                    .try_insert()
                    .exec_with_returning_many(self.connection)
                    .await?
            {
                inserted += u64::try_from(inserted_rows.len()).unwrap_or(u64::MAX);
            }
        }
        Ok(inserted)
    }
}

const ACCOUNT_BATCH: usize = 900;
const INSERT_BATCH: usize = 100;
