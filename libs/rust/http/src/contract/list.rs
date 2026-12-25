use axum::extract::{FromRequestParts, Query};
use http::request::Parts;
use lorebay_messages::{Value, message};
use lorebay_problem::InvalidField;
use lorebay_types::{CursorBinding, KeysetPosition, decode_keyset_cursor, encode_keyset_cursor};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::{ProblemResponse, malformed, validation_failed};
use crate::{HttpLimits, PageSizes, messages};

/// `limit` and `cursor`, within the server's page sizes; refuses with 422 `validation.failed`.
#[derive(Clone, Debug, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    /// 25 unless the server sets another. The maximum is 100 unless the server sets another.
    #[param(minimum = 1, maximum = 100)]
    limit: Option<u16>,
    cursor: Option<String>,
    #[param(ignore)]
    pages: PageSizes,
}

/// Items in a list page and a cursor when the list has more items.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Page<T> {
    /// The items in list order.
    pub items: Vec<T>,
    /// The cursor to send for the next page, or null at the end of the list.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

impl PageQuery {
    /// Returns the validated limit, or the default if the caller omitted it.
    pub fn limit(&self) -> u16 {
        self.limit_or(self.pages.list)
    }

    /// The caller's limit, else this list's own default.
    pub fn limit_or(&self, default: u16) -> u16 {
        self.limit.unwrap_or(default)
    }

    /// Returns the cursor the caller sent, if any.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    /// Decodes a continuation for this binding, or refuses an invalid cursor with 422.
    pub fn position(
        &self,
        binding: &CursorBinding,
    ) -> Result<Option<KeysetPosition>, ProblemResponse> {
        self.cursor
            .as_deref()
            .map(|cursor| decode_keyset_cursor(binding, cursor).map_err(|_| invalid_cursor()))
            .transpose()
    }

    fn new(
        limit: Option<&str>,
        cursor: Option<String>,
        pages: PageSizes,
    ) -> Result<Self, ProblemResponse> {
        let limit = limit
            .map(str::parse)
            .transpose()
            .map_err(|_| invalid_limit(pages.largest))?;
        if limit.is_some_and(|limit| !(1..=pages.largest).contains(&limit)) {
            return Err(invalid_limit(pages.largest));
        }
        Ok(Self {
            limit,
            cursor,
            pages,
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for PageQuery {
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(values) = Query::<Vec<(String, String)>>::from_request_parts(parts, state)
            .await
            .map_err(|_| ProblemResponse::from(malformed()))?;
        let pages = HttpLimits::of(&parts.extensions).pages;
        let mut limit = None;
        let mut cursor = None;
        for (name, value) in values {
            match name.as_str() {
                "limit" if limit.is_some() => return Err(invalid_limit(pages.largest)),
                "limit" => limit = Some(value),
                "cursor" if cursor.is_some() => return Err(invalid_cursor()),
                "cursor" => cursor = Some(value),
                _ => {}
            }
        }
        Self::new(limit.as_deref(), cursor, pages)
    }
}

impl<T> Page<T> {
    /// Builds a page whose continuation, when present, is bound to the list and caller.
    pub fn new(items: Vec<T>, next: Option<&KeysetPosition>, binding: &CursorBinding) -> Self {
        Self {
            items,
            next_cursor: next.map(|position| encode_keyset_cursor(binding, position)),
        }
    }
}

/// Refuses a limit outside 1 to `largest` with 422 `validation.failed`.
pub fn invalid_limit(largest: u16) -> ProblemResponse {
    let largest = Value::Count(largest.into());
    validation_failed(vec![
        InvalidField::builder()
            .field("limit")
            .code("out_of_range")
            .detail(message!(
                messages,
                "validation-failed-limit",
                largest = largest
            ))
            .build(),
    ])
    .into()
}

/// Refuses a cursor the list didn't return with 422 `validation.failed`.
pub fn invalid_cursor() -> ProblemResponse {
    validation_failed(vec![
        InvalidField::builder()
            .field("cursor")
            .code("invalid")
            .detail(message!(messages, "validation-failed-cursor"))
            .build(),
    ])
    .into()
}
