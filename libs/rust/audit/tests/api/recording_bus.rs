use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use futures_util::StreamExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::{self, BoxStream};
use lorebay_core::{Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence};
use lorebay_database::Database;
use sea_orm::entity::prelude::*;
use sea_orm::{DatabaseTransaction, QueryOrder, Schema, Set};

pub struct RecordingBus {
    delivered: Mutex<Vec<Vec<Hint>>>,
    failed_drain_peer: Mutex<Option<Database>>,
    publish_error: Mutex<Option<anyhow::Error>>,
}

impl RecordingBus {
    pub async fn new(database: &Database) -> Result<Self> {
        database
            .write(async |tx| {
                let schema = Schema::new(tx.get_database_backend());
                tx.execute(&schema.create_table_from_entity(Entity)).await?;
                Ok::<_, DbErr>(())
            })
            .await?;
        Ok(Self {
            delivered: Mutex::default(),
            failed_drain_peer: Mutex::default(),
            publish_error: Mutex::default(),
        })
    }

    pub fn delivered(&self) -> Result<Vec<Vec<Hint>>> {
        let delivered = self.delivered.lock().map_err(|error| anyhow!("{error}"))?;
        Ok(delivered.clone())
    }

    pub fn fail_next_drain(&self, peer_database: Database) -> Result<()> {
        *self
            .failed_drain_peer
            .lock()
            .map_err(|error| anyhow!("{error}"))? = Some(peer_database);
        Ok(())
    }

    pub fn fail_next_publish(&self, error: anyhow::Error) -> Result<()> {
        *self
            .publish_error
            .lock()
            .map_err(|lock| anyhow!("{lock}"))? = Some(error);
        Ok(())
    }

    pub async fn pending(&self, database: &Database) -> Result<Vec<Hint>> {
        to_hints(pending(database.connection()).await?)
    }

    async fn drain_committed(&self, database: &Database) -> Result<()> {
        let rows = database
            .write(async |tx| {
                let rows = pending(tx).await?;
                Entity::delete_many()
                    .filter(Column::Id.is_in(rows.iter().map(|row| row.id)))
                    .exec(tx)
                    .await?;
                Ok::<_, DbErr>(rows)
            })
            .await?;
        let hints = to_hints(rows)?;
        self.delivered
            .lock()
            .map_err(|error| anyhow!("{error}"))?
            .push(hints);
        Ok(())
    }
}

impl LiveBus for RecordingBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
    }

    fn publish<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let rows = hints
                .iter()
                .map(|hint| {
                    Ok(ActiveModel {
                        hint: Set(serde_json::to_value(hint)?),
                        id: Set(Uuid::now_v7()),
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            if !rows.is_empty() {
                Entity::insert_many(rows).exec_without_returning(tx).await?;
            }
            if let Some(error) = self
                .publish_error
                .lock()
                .map_err(|error| anyhow!("{error}"))?
                .take()
            {
                return Err(error);
            }
            Ok(())
        })
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            assert_eq!(
                age,
                Duration::ZERO,
                "committed audit activity is due for immediate fanout"
            );
            let peer = self
                .failed_drain_peer
                .lock()
                .map_err(|error| anyhow!("{error}"))?
                .take();
            if let Some(peer) = peer {
                self.drain_committed(&peer).await?;
                bail!("the holder's publication failed after a peer drained");
            }
            self.drain_committed(database).await
        })
    }

    fn announce(&self, _presence: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(ready(Ok(stream::empty().boxed())))
    }
}

#[derive(Clone, Debug, DeriveEntityModel, PartialEq)]
#[sea_orm(table_name = "test_audit_hint")]
pub struct Model {
    pub hint: Json,
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

async fn pending(connection: &impl ConnectionTrait) -> Result<Vec<Model>, DbErr> {
    Entity::find()
        .order_by_asc(Column::Id)
        .all(connection)
        .await
}

fn to_hints(rows: Vec<Model>) -> Result<Vec<Hint>> {
    rows.into_iter()
        .map(|row| Ok(serde_json::from_value(row.hint)?))
        .collect()
}
