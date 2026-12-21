use std::cmp::Ordering;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lorebay_types::{CursorBinding, SortKey};
use serde::Serialize;

use super::super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::{OutlineRead, PageArgument, Position, TaskError, TaskOutlineInput};
use crate::events::{head_position, outline_event_id};

pub(super) struct Query<'a> {
    pub chapter: Option<i64>,
    pub limit: usize,
    newest: bool,
    cursor: Option<&'a str>,
}

impl<'a> Query<'a> {
    pub fn parse(input: &'a TaskOutlineInput) -> Result<Self, TaskError> {
        let chapter = text(&input.chapter, "chapter")?
            .map(|s| {
                s.parse::<i64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| invalid("chapter"))
            })
            .transpose()?;
        let limit = text(&input.limit, "limit")?
            .map(|s| {
                s.parse::<usize>()
                    .ok()
                    .filter(|n| (1..=100).contains(n))
                    .ok_or_else(|| invalid("limit"))
            })
            .transpose()?
            .unwrap_or(lorebay_http::DEFAULT_PAGE_LIMIT as usize);
        let newest = match text(&input.order, "order")? {
            None | Some("oldest") => false,
            Some("newest") => true,
            _ => return Err(invalid("order")),
        };
        Ok(Self {
            chapter,
            limit,
            newest,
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

pub(super) struct Walk {
    pub revision: String,
    pub after: Option<Position>,
    binding: CursorBinding,
    cipher: RandomizedNonceKey,
}

impl Walk {
    pub async fn new(read: &OutlineRead<'_>, query: &Query<'_>) -> Result<Self, TaskError> {
        let binding = cursor_binding(
            format!(
                "task-outline:{}:{}:{}:{:?}:{}",
                read.task.tenant_id, read.task.space_id, read.task.id, query.chapter, query.newest
            ),
            1,
            read.caller,
        );
        let cipher = RandomizedNonceKey::new(&AES_256_GCM, &read.state.task_outline_key())
            .map_err(|_| anyhow::anyhow!("Could not initialize the outline position key"))?;
        let (revision, after) = if let Some(cursor) = query.cursor {
            open_cursor(&cipher, &binding, cursor)?
        } else {
            let tx = read.handle.transaction();
            let position = head_position(tx).await.map_err(anyhow::Error::from)?;
            let event_id = outline_event_id(tx, position).await?;
            let payload = (
                1_u8,
                position,
                event_id,
                read.state.now_millis()?,
                &binding.caller,
                read.task.tenant_id,
                read.task.space_id,
                read.task.id,
            );
            (seal(&cipher, b"revision", &payload)?, None)
        };
        Ok(Self {
            revision,
            after,
            binding,
            cipher,
        })
    }

    pub fn next(&self, (chapter, kind, at, id): Position) -> Result<String, TaskError> {
        let sort = serde_json::to_string(&(chapter, kind, at)).map_err(anyhow::Error::from)?;
        let key = encode_keyset(&self.binding, SortKey::Text(sort), id);
        seal(&self.cipher, b"continuation", &(&self.revision, key))
    }
}

fn open_cursor(
    cipher: &RandomizedNonceKey,
    binding: &CursorBinding,
    encoded: &str,
) -> Result<(String, Option<Position>), TaskError> {
    let bad = || invalid("cursor");
    if encoded.len() > lorebay_http::DEFAULT_BODY_LIMIT {
        return Err(bad());
    }
    let mut bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| bad())?;
    let at = bytes.len().checked_sub(NONCE_LEN).ok_or_else(bad)?;
    let (body, nonce) = bytes.split_at_mut(at);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| bad())?;
    let body = cipher
        .open_in_place(nonce, Aad::from(b"continuation"), body)
        .map_err(|_| bad())?;
    let (revision, key): (String, String) = serde_json::from_slice(body).map_err(|_| bad())?;
    let key = decode_keyset(binding, Some(&key), bad())?.ok_or_else(bad)?;
    let SortKey::Text(sort) = key.sort_key else {
        return Err(bad());
    };
    let (chapter, kind, at) = serde_json::from_str(&sort).map_err(|_| bad())?;
    Ok((revision, Some((chapter, kind, at, key.id))))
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

fn text<'a>(
    argument: &'a Option<PageArgument>,
    field: &'static str,
) -> Result<Option<&'a str>, TaskError> {
    match argument {
        None => Ok(None),
        Some(PageArgument::Text(value)) if !value.trim().is_empty() => Ok(Some(value.as_str())),
        _ => Err(invalid(field)),
    }
}

pub(super) fn invalid(field: &'static str) -> TaskError {
    TaskError::Validation {
        field,
        code: "invalid",
        detail: format!("Send a valid outline {field}."),
    }
}
