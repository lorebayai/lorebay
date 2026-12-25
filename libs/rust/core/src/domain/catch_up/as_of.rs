use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::coverage::invalid_position;
use super::feed::{FeedError, FeedFilters};
use super::feed_query::FeedAccess;
use super::grouping::LIVE_INSTANCE;
use super::seen_reads::SeenMutes;
use crate::LibraryState;

#[derive(Deserialize, Serialize)]
pub(super) struct CardSpan {
    pub id: Uuid,
    pub first: DateTime<Utc>,
    pub last: DateTime<Utc>,
    pub endpoint: Uuid,
    pub position: Option<Uuid>,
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
    pub read_at: DateTime<Utc>,
    tenant_id: Uuid,
    person_id: Uuid,
    pub filters: FeedFilters,
    pub target: Option<Uuid>,
    pub mutes: SeenMutes,
    pub cards: Vec<CardSpan>,
    pub position: Option<Uuid>,
}

impl AsOf {
    pub fn new(
        access: &FeedAccess<'_>,
        (read_at, person_id): (DateTime<Utc>, Uuid),
        (read_kind, filters, target, mutes): (ReadKind, FeedFilters, Option<Uuid>, SeenMutes),
    ) -> Self {
        Self {
            v: 4,
            read_kind,
            instance: LIVE_INSTANCE,
            read_at,
            tenant_id: access.tenant,
            person_id,
            filters,
            target,
            mutes,
            cards: Vec::new(),
            position: None,
        }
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
        if encoded.len() > lorebay_http::DEFAULT_BODY_LIMIT {
            return Err(invalid_position());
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
                token.v == 4 && token.tenant_id == access.tenant && token.person_id == person
            })
            .ok_or_else(invalid_position)
    }

    fn cipher(state: &LibraryState) -> anyhow::Result<RandomizedNonceKey> {
        RandomizedNonceKey::new(&AES_256_GCM, &state.as_of_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the seen-state position key"))
    }
}
