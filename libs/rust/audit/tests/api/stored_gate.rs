use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_audit::AuditGate;
use lorebay_database::Database;
use sea_orm::entity::prelude::*;
use sea_orm::{DatabaseExecutor, Schema, Set};

pub struct StoredGate;

impl StoredGate {
    pub async fn new(database: &Database, tenants: &[Uuid]) -> Result<Self> {
        database
            .write(async |tx| {
                let schema = Schema::new(tx.get_database_backend());
                tx.execute(&schema.create_table_from_entity(Entity)).await?;
                let rows = tenants.iter().map(|&tenant_id| ActiveModel {
                    tenant_id: Set(tenant_id),
                });
                Entity::insert_many(rows).exec_without_returning(tx).await?;
                Ok::<_, DbErr>(())
            })
            .await?;
        Ok(Self)
    }
}

impl AuditGate for StoredGate {
    fn records<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            Ok(Entity::find_by_id(tenant_id)
                .one(connection)
                .await?
                .is_some())
        })
    }
}

#[derive(Clone, Debug, DeriveEntityModel, PartialEq)]
#[sea_orm(table_name = "test_audit_tenant")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub tenant_id: Uuid,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
