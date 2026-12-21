use aws_lc_rs::aead::{AES_256_GCM, Aad, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use sea_orm::{EntityTrait, QuerySelect};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::feed::{FeedError, FeedFilters};
use super::feed_query::FeedAccess;
use super::grouping::LIVE_INSTANCE;
use super::seen_reads::SeenMutes;
use crate::entity::change_index_instance as instance;

pub(super) type CardSpan = (Uuid, DateTime<Utc>, DateTime<Utc>);

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReadKind {
    CardStates,
    LiveView,
    UnseenCards,
}

#[derive(Deserialize, Serialize)]
pub(super) struct AsOf {
    v: u8,
    read_kind: ReadKind,
    instance: i64,
    write_order: String,
    read_at: DateTime<Utc>,
    tenant_id: Uuid,
    person_id: Uuid,
    filters: FeedFilters,
    target: Option<Uuid>,
    mutes: SeenMutes,
    pub cards: Vec<CardSpan>,
}

impl AsOf {
    pub async fn read(
        access: &FeedAccess<'_>,
        (read_at, person_id): (DateTime<Utc>, Uuid),
        (read_kind, filters, target, mutes): (ReadKind, FeedFilters, Option<Uuid>, SeenMutes),
    ) -> Result<Self, FeedError> {
        let write_order = instance::Entity::find_by_id(LIVE_INSTANCE)
            .select_only()
            .column(instance::Column::NextWriteOrder)
            .into_tuple::<i64>()
            .one(access.tx)
            .await?
            .ok_or_else(|| anyhow::anyhow!("The live change index is missing"))?;
        Ok(Self {
            v: 1,
            read_kind,
            instance: LIVE_INSTANCE,
            // A fixed width keeps ciphertext length independent of activity in other spaces.
            write_order: format!("{write_order:016x}"),
            read_at,
            tenant_id: access.tenant,
            person_id,
            filters,
            target,
            mutes,
            cards: Vec::new(),
        })
    }

    pub fn seal(&self, access: &FeedAccess<'_>) -> anyhow::Result<String> {
        let cipher = RandomizedNonceKey::new(&AES_256_GCM, &access.state.as_of_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the seen-state position key"))?;
        let mut payload = serde_json::to_vec(self)?;
        let nonce = cipher
            .seal_in_place_append_tag(Aad::empty(), &mut payload)
            .map_err(|_| anyhow::anyhow!("Could not seal the seen-state position"))?;
        payload.extend_from_slice(nonce.as_ref());
        Ok(URL_SAFE_NO_PAD.encode(payload))
    }
}
