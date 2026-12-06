use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_database::Database;
use lorebay_types::{Clock, Parts};
use sea_orm::Set;
use sea_orm::prelude::DateTimeUtc;
use serde_json::json;
use uuid::Uuid;

use crate::entity::server_setting::ActiveModel;
use crate::repository::ServerSettingRepository;

pub(crate) async fn initialize(database: &Database, parts: &Parts) -> Result<()> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let now = DateTimeUtc::from(clock.now()).fixed_offset();
    let model = ActiveModel {
        id: Set(Uuid::now_v7()),
        singleton: Set(true),
        max_spaces: Set(None),
        max_agents_per_person: Set(None),
        max_storage: Set(None),
        space_creators: Set(json!({"kind": "everyone"})),
        ownerless_takers: Set(json!({"kind": "server_admins"})),
        created_at: Set(now),
        updated_at: Set(now),
    };
    database
        .write(async |transaction| {
            ServerSettingRepository::builder()
                .connection(transaction)
                .build()
                .insert_if_absent(model)
                .await
        })
        .await
        .context("could not initialize server_setting")
}
