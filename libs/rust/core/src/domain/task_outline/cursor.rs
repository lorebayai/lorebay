use std::cmp::Ordering;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lorebay_http::PageSizes;
use lorebay_messages::{Value, message};
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::changes::{Guard, reset};
use super::{PageArgument, Position, TaskError, TaskOutlineInput};
use crate::entity::{space_goal, space_task};
use crate::events::{
    Position as EventPosition, backfill_position, head_position, outline_event_id,
};
use crate::{Caller, LibraryState, OperationHandle, messages};
use typed_builder::TypedBuilder;

const CURSOR_VERSION: u16 = 2;
const REVISION_VERSION: u8 = 2;
const REVISION_PURPOSE: &[u8] = b"revision";
const CONTINUATION_PURPOSE: &[u8] = b"continuation";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct CursorRead<'a> {
    pub handle: OperationHandle<'a>,
    pub state: &'a LibraryState,
    pub caller: &'a Caller,
    pub subject: Subject<'a>,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::domain) enum Subject<'a> {
    Goal(&'a space_goal::Model),
    Task(&'a space_task::Model),
}
impl Subject<'_> {
    pub fn scope(self) -> (&'static str, Uuid, Uuid, Uuid) {
        match self {
            Self::Goal(row) => ("goal", row.tenant_id, row.space_id, row.id),
            Self::Task(row) => ("task", row.tenant_id, row.space_id, row.id),
        }
    }
    fn parent(self) -> Option<Uuid> {
        match self {
            Self::Goal(_) => None,
            Self::Task(row) => row.parent_id,
        }
    }
    pub fn reads(self) -> &'static [&'static str] {
        match self {
            Self::Goal(_) => &["get_task", "get_request", "get_file", "get_knowledge"],
            Self::Task(_) => &["get_file", "get_request", "get_knowledge"],
        }
    }
}

pub(in crate::domain) struct Query<'a> {
    pub chapter: Option<i64>,
    pub limit: usize,
    since: Option<&'a str>,
    newest: bool,
    cursor: Option<&'a str>,
}

impl<'a> Query<'a> {
    pub fn parse(input: &'a TaskOutlineInput, pages: PageSizes) -> Result<Self, TaskError> {
        let since = text(&input.since, "since").map_err(|_| reset())?;
        if since.is_some() && input.chapter.is_some() {
            return Err(reset());
        }
        let chapter = number(input.chapter.as_ref(), "chapter", i64::MAX as u64)?.map(|n| n as i64);
        let limit = number(input.limit.as_ref(), "limit", pages.largest.into())?
            .unwrap_or(pages.list.into()) as usize;
        let newest = match text(&input.order, "order")? {
            None | Some("oldest") => false,
            Some("newest") => true,
            _ => return Err(invalid("order")),
        };
        Ok(Self {
            chapter,
            limit,
            newest,
            since,
            cursor: text(&input.cursor, "cursor")?,
        })
    }

    pub fn compare(&self, a: &Position, b: &Position) -> Ordering {
        if self.newest {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| (b.2, b.3).cmp(&(a.2, a.3)))
        } else {
            a.cmp(b)
        }
    }
}

pub(in crate::domain) struct Walk {
    pub revision: String,
    pub after: Option<Position>,
    pub base: Option<Revision>,
    pub through: EventPosition,
    binding: CursorBinding,
    cipher: RandomizedNonceKey,
}

#[derive(Deserialize, Serialize)]
pub(in crate::domain) struct Revision {
    version: u8,
    pub position: EventPosition,
    pub anchor: Option<Uuid>,
    pub issued_at: i64,
    pub parent_id: Option<Uuid>,
    pub guard: Guard,
}

impl Walk {
    pub async fn new(read: &CursorRead<'_>, query: &Query<'_>) -> Result<Self, TaskError> {
        let (kind, tenant, space, id) = read.subject.scope();
        let scope = format!("{kind}-outline:{tenant}:{space}:{id}");
        let revision_binding = cursor_binding(scope.clone(), CURSOR_VERSION, read.caller);
        let binding = cursor_binding(
            format!(
                "{scope}:{:?}:{}:{:?}",
                query.chapter, query.newest, query.since
            ),
            CURSOR_VERSION,
            read.caller,
        );
        let cipher = RandomizedNonceKey::new(&AES_256_GCM, &read.state.task_outline_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the outline position key"))?;
        let open_revision = |encoded| Revision::open(&cipher, &revision_binding, encoded);
        let tx = read.handle.transaction();
        let floor = lorebay_storage::tombstone_window_start(tx)
            .await
            .map_err(anyhow::Error::from)?;
        let base = query.since.map(open_revision).transpose()?;
        if let Some(base) = &base {
            base.guard.check(read, floor).await?;
        }
        let (revision, after, through) = if let Some(cursor) = query.cursor {
            let (revision, after) = open_cursor(&cipher, &binding, cursor)?;
            let issued = open_revision(&revision).map_err(|_| invalid("cursor"))?;
            issued.guard.check(read, floor).await?;
            if base.is_some() && outline_event_id(tx, issued.position).await? != issued.anchor {
                return Err(reset());
            }
            (revision, after, issued.position)
        } else {
            let revision = Revision::issue(read, floor).await?;
            let head = revision.position;
            let payload = (&revision_binding.caller, &revision_binding.list, revision);
            (seal(&cipher, REVISION_PURPOSE, &payload)?, None, head)
        };
        Ok(Self {
            revision,
            after,
            base,
            through,
            binding,
            cipher,
        })
    }

    pub fn page(
        &self,
        query: &Query<'_>,
        keys: impl Iterator<Item = Position>,
    ) -> Result<(Vec<Position>, Option<String>), TaskError> {
        let mut keys = keys
            .filter(|key| {
                self.after
                    .is_none_or(|after| query.compare(key, &after).is_gt())
            })
            .collect::<Vec<_>>();
        keys.sort_unstable_by(|a, b| query.compare(a, b));
        let more = keys.len() > query.limit;
        keys.truncate(query.limit);
        let next = keys
            .last()
            .filter(|_| more)
            .map(|key| self.next(*key))
            .transpose()?;
        Ok((keys, next))
    }

    fn next(&self, (chapter, kind, at, id): Position) -> Result<String, TaskError> {
        let sort = serde_json::to_string(&(chapter, kind, at)).map_err(anyhow::Error::from)?;
        let key = encode_keyset(&self.binding, SortKey::Text(sort), id);
        seal(&self.cipher, CONTINUATION_PURPOSE, &(&self.revision, key))
    }
}

impl Revision {
    pub async fn validate(
        &self,
        read: &CursorRead<'_>,
        through: EventPosition,
    ) -> Result<(), TaskError> {
        let tx = read.handle.transaction();
        let age = read.state.now_millis()?.saturating_sub(self.issued_at);
        if age < 0
            || age as u128 >= read.state.settings().core.changes_kept.as_millis()
            || self.position > through
            || (self.position != EventPosition::START
                && (self.anchor.is_none()
                    || self.position < backfill_position(tx).await.map_err(anyhow::Error::from)?
                    || outline_event_id(tx, self.position).await? != self.anchor))
        {
            return Err(reset());
        }
        Ok(())
    }

    async fn issue(
        read: &CursorRead<'_>,
        floor: Option<DateTimeWithTimeZone>,
    ) -> Result<Self, TaskError> {
        let tx = read.handle.transaction();
        let position = head_position(tx).await.map_err(anyhow::Error::from)?;
        Ok(Self {
            version: REVISION_VERSION,
            position,
            anchor: outline_event_id(tx, position).await?,
            issued_at: read.state.now_millis()?,
            parent_id: read.subject.parent(),
            guard: Guard::read(read, floor).await?,
        })
    }

    fn open(
        cipher: &RandomizedNonceKey,
        binding: &CursorBinding,
        encoded: &str,
    ) -> Result<Self, TaskError> {
        let (caller, scope, revision): (String, String, Self) =
            open(cipher, REVISION_PURPOSE, encoded).ok_or_else(reset)?;
        if caller != binding.caller || scope != binding.list || revision.version != REVISION_VERSION
        {
            return Err(reset());
        }
        Ok(revision)
    }
}

fn open_cursor(
    cipher: &RandomizedNonceKey,
    binding: &CursorBinding,
    encoded: &str,
) -> Result<(String, Option<Position>), TaskError> {
    let bad = || invalid("cursor");
    let (revision, key): (String, String) =
        open(cipher, CONTINUATION_PURPOSE, encoded).ok_or_else(bad)?;
    let key = decode_keyset(binding, Some(&key), bad())?.ok_or_else(bad)?;
    let SortKey::Text(sort) = key.sort_key else {
        return Err(bad());
    };
    let (chapter, kind, at) = serde_json::from_str(&sort).map_err(|_| bad())?;
    Ok((revision, Some((chapter, kind, at, key.id))))
}

fn open<T: DeserializeOwned>(
    cipher: &RandomizedNonceKey,
    purpose: &[u8],
    encoded: &str,
) -> Option<T> {
    let mut bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let at = bytes.len().checked_sub(NONCE_LEN)?;
    let (body, nonce) = bytes.split_at_mut(at);
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let body = cipher.open_in_place(nonce, Aad::from(purpose), body).ok()?;
    serde_json::from_slice(body).ok()
}

fn seal(
    cipher: &RandomizedNonceKey,
    purpose: &[u8],
    value: &impl Serialize,
) -> Result<String, TaskError> {
    let mut bytes = serde_json::to_vec(value).map_err(anyhow::Error::from)?;
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(purpose), &mut bytes)
        .map_err(|_| anyhow::anyhow!("Could not seal the outline position"))?;
    bytes.extend_from_slice(nonce.as_ref());
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(in crate::domain) fn text<'a>(
    argument: &'a Option<PageArgument>,
    field: &'static str,
) -> Result<Option<&'a str>, TaskError> {
    let value = match argument {
        None => return Ok(None),
        Some(PageArgument::Text(value)) => Some(value.as_str()),
        Some(PageArgument::Json(value)) => value.as_str(),
    };
    value
        .filter(|value| !value.trim().is_empty())
        .map(Some)
        .ok_or_else(|| invalid(field))
}

pub(in crate::domain) fn number(
    argument: Option<&PageArgument>,
    field: &'static str,
    max: u64,
) -> Result<Option<u64>, TaskError> {
    let value = match argument {
        None => return Ok(None),
        Some(PageArgument::Text(value)) => value.parse().ok(),
        Some(PageArgument::Json(value)) => value.as_u64(),
    };
    value
        .filter(|value| (1..=max).contains(value))
        .map(Some)
        .ok_or_else(|| invalid(field))
}

pub(in crate::domain) fn invalid(field: &'static str) -> TaskError {
    TaskError::Validation {
        field,
        code: "invalid",
        detail: message!(
            messages,
            "core-validation-failed-outline-field",
            field = Value::Text(field.to_owned())
        ),
    }
}
