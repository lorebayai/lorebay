use std::collections::BTreeMap;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use sea_orm::{EntityTrait, QuerySelect};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use uuid::Uuid;

use super::feed::{FeedError, FeedFilters};
use super::feed_query::FeedAccess;
use super::grouping::LIVE_INSTANCE;
use super::seen_reads::SeenMutes;
use crate::LibraryState;
use crate::entity::change_index_instance as instance;

#[derive(Deserialize, Serialize)]
pub(super) struct CardSpan {
    pub id: Uuid,
    pub first: DateTime<Utc>,
    pub last: DateTime<Utc>,
    pub endpoint: Uuid,
    pub coverage: Coverage,
}

/// Exact unseen write positions, coalesced when adjacent. Orders are unique within an instance.
#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Coverage {
    pub newest: Option<DateTime<Utc>>,
    #[serde(serialize_with = "seal_spans", deserialize_with = "open_spans")]
    pub spans: BTreeMap<i64, i64>,
}

impl Coverage {
    pub fn add(&mut self, order: i64, at: DateTime<Utc>) {
        self.newest = self.newest.max(Some(at));
        let next = self.spans.remove(&order.saturating_add(1)).unwrap_or(order);
        if let Some((_, last)) = self.spans.range_mut(..order).next_back()
            && last.checked_add(1) == Some(order)
        {
            *last = next;
        } else {
            self.spans.insert(order, next);
        }
    }
}

// Fixed-width endpoints keep token length independent of the global write-order counter.
fn seal_spans<S: Serializer>(spans: &BTreeMap<i64, i64>, serializer: S) -> Result<S::Ok, S::Error> {
    let mut bytes = Vec::with_capacity(spans.len() * 16);
    for (&first, &last) in spans {
        bytes.extend(first.to_be_bytes());
        bytes.extend(last.to_be_bytes());
    }
    serializer.serialize_str(&URL_SAFE_NO_PAD.encode(bytes))
}

fn open_spans<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<i64, i64>, D::Error> {
    let bytes = URL_SAFE_NO_PAD
        .decode(<&str>::deserialize(deserializer)?)
        .map_err(D::Error::custom)?;
    let (orders, trailing_bytes) = bytes.as_chunks::<8>();
    let (spans, trailing_orders) = orders.as_chunks::<2>();
    if !trailing_bytes.is_empty() || !trailing_orders.is_empty() {
        return Err(D::Error::custom("Incomplete write-order span"));
    }
    Ok(spans
        .iter()
        .map(|&[first, last]| (i64::from_be_bytes(first), i64::from_be_bytes(last)))
        .collect())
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
    pub coverage: Coverage,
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
            v: 3,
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
            coverage: Coverage::default(),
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
        if encoded.len() > lorebay_http::DEFAULT_BODY_LIMIT {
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
                token.v == 3 && token.tenant_id == access.tenant && token.person_id == person
            })
            .ok_or(invalid)
    }

    fn cipher(state: &LibraryState) -> anyhow::Result<RandomizedNonceKey> {
        RandomizedNonceKey::new(&AES_256_GCM, &state.as_of_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the seen-state position key"))
    }
}
