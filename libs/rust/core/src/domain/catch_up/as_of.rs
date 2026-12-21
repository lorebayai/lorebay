use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use aws_lc_rs::digest::{Context, SHA256};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use sea_orm::{EntityTrait, QuerySelect};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::feed::{FeedError, FeedFilters};
use super::feed_query::FeedAccess;
use super::grouping::LIVE_INSTANCE;
use super::seen_reads::SeenMutes;
use crate::LibraryState;
use crate::entity::change_index_instance as instance;

pub(super) type CardSpan = (Uuid, DateTime<Utc>, DateTime<Utc>, String);

/// The readable row IDs in query order, independent of which have since been marked.
pub(super) struct Coverage(Context);

impl Default for Coverage {
    fn default() -> Self {
        Self(Context::new(&SHA256))
    }
}

impl Coverage {
    pub fn add(&mut self, id: Uuid) {
        self.0.update(id.as_bytes());
    }

    pub fn finish(self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.finish().as_ref())
    }
}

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
    pub read_kind: ReadKind,
    pub instance: i64,
    pub write_order: String,
    pub read_at: DateTime<Utc>,
    tenant_id: Uuid,
    person_id: Uuid,
    pub filters: FeedFilters,
    pub target: Option<Uuid>,
    pub mutes: SeenMutes,
    pub cards: Vec<CardSpan>,
    pub coverage: Option<String>,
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
            v: 2,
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
            coverage: None,
        })
    }

    pub fn seal(&self, access: &FeedAccess<'_>) -> anyhow::Result<String> {
        let cipher = Self::cipher(access.state)?;
        let mut payload = serde_json::to_vec(self)?;
        let nonce = cipher
            .seal_in_place_append_tag(Aad::empty(), &mut payload)
            .map_err(|_| anyhow::anyhow!("Could not seal the seen-state position"))?;
        payload.extend_from_slice(nonce.as_ref());
        Ok(URL_SAFE_NO_PAD.encode(payload))
    }

    pub fn open(access: &FeedAccess<'_>, person: Uuid, encoded: &str) -> Result<Self, FeedError> {
        let invalid = FeedError::Invalid("as_of", "Give the position from the seen-state read.");
        if encoded.len() > 32_768 {
            return Err(invalid);
        }
        let decoded = URL_SAFE_NO_PAD.decode(encoded).ok();
        let token = decoded.and_then(|mut data| {
            let at = data.len().checked_sub(NONCE_LEN)?;
            let (body, nonce) = data.split_at_mut(at);
            let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
            let cipher = Self::cipher(access.state).ok()?;
            let plaintext = cipher.open_in_place(nonce, Aad::empty(), body).ok()?;
            serde_json::from_slice::<Self>(plaintext).ok()
        });
        token
            .filter(|token| {
                token.v == 2 && token.tenant_id == access.tenant && token.person_id == person
            })
            .ok_or(invalid)
    }

    fn cipher(state: &LibraryState) -> anyhow::Result<RandomizedNonceKey> {
        RandomizedNonceKey::new(&AES_256_GCM, &state.as_of_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the seen-state position key"))
    }
}
