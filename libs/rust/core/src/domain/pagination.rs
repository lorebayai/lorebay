use lorebay_types::{
    CursorBinding, KeysetPosition, SortKey, decode_keyset_cursor, encode_keyset_cursor,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Caller;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PageOptions {
    pub page_size: u64,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

pub const DEFAULT_PAGE_SIZE: u64 = 20;
pub const MAX_PAGE_SIZE: u64 = 100;

#[derive(Debug, thiserror::Error)]
#[error("Invalid pagination parameter.")]
pub struct PageSizeError;

impl PageSizeError {
    pub const FIELD: &str = "page_size";
    pub const FIELD_CODE: &str = "invalid";
}

impl PageOptions {
    pub fn new(page_size: Option<u64>, cursor: Option<String>) -> Result<Self, PageSizeError> {
        let options = Self {
            page_size: page_size.unwrap_or(DEFAULT_PAGE_SIZE),
            cursor,
        };
        options.validate()?;
        Ok(options)
    }

    pub fn from_text(
        page_size: Option<&str>,
        cursor: Option<String>,
    ) -> Result<Self, PageSizeError> {
        let page_size = page_size
            .map(str::parse::<u64>)
            .transpose()
            .map_err(|_| PageSizeError)?;
        Self::new(page_size, cursor)
    }

    pub fn validate(&self) -> Result<(), PageSizeError> {
        if (1..=MAX_PAGE_SIZE).contains(&self.page_size) {
            Ok(())
        } else {
            Err(PageSizeError)
        }
    }
}

pub(crate) fn cursor_caller_binding(caller: &Caller) -> String {
    if let Some(agent) = caller.agent.as_ref() {
        format!("agent:{}", agent.id)
    } else if let Some(sign_in_id) = caller.agent_sign_in_id.as_deref() {
        format!("agent_sign_in:{sign_in_id}")
    } else {
        format!("person:{}", caller.person_id)
    }
}

pub(crate) fn cursor_binding(
    list: impl Into<String>,
    version: u16,
    caller: &Caller,
) -> CursorBinding {
    CursorBinding::builder()
        .list(list)
        .caller(cursor_caller_binding(caller))
        .version(version)
        .build()
}

pub(crate) fn decode_keyset<E>(
    binding: &CursorBinding,
    cursor: Option<&str>,
    invalid: E,
) -> Result<Option<KeysetPosition>, E> {
    cursor
        .map(|cursor| decode_keyset_cursor(binding, cursor).map_err(|_| invalid))
        .transpose()
}

pub(crate) fn encode_keyset(binding: &CursorBinding, sort_key: SortKey, id: Uuid) -> String {
    encode_keyset_cursor(
        binding,
        &KeysetPosition::builder().sort_key(sort_key).id(id).build(),
    )
}
