use std::convert::Infallible;

use axum::extract::{OptionalFromRequestParts, Request};
use axum::middleware::{FromFnLayer, Next, from_fn};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use http::Method;
use http::header::{GetAll, HeaderValue};
use http::request::Parts;
use lorebay_problem::InvalidField;
use uuid::{Uuid, Variant, Version};

use crate::{ProblemResponse, validation_failed};

/// Header for the key of a write or bulk run.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
/// Header for the index of a write in a bulk run.
pub const IDEMPOTENCY_ITEM_HEADER: &str = "idempotency-item";

/// A UUID a caller sent to make a write safe to send again.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IdempotencyKey(Uuid);

/// The caller's item index in a bulk run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IdempotencyItem(u32);

impl IdempotencyKey {
    /// Accepts a UUID of version 7 with the RFC 4122 variant.
    pub fn parse(value: &str) -> Option<Self> {
        let key = Uuid::parse_str(value).ok()?;
        (key.get_version() == Some(Version::SortRand) && key.get_variant() == Variant::RFC4122)
            .then_some(Self(key))
    }

    /// Accepts any UUID, for a key sent as a tool's argument.
    pub fn parse_any(value: &str) -> Option<Self> {
        Uuid::parse_str(value).ok().map(Self)
    }

    /// Returns the validated UUID.
    pub fn get(self) -> Uuid {
        self.0
    }
}

impl IdempotencyItem {
    /// Returns the validated item index.
    pub fn get(self) -> u32 {
        self.0
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for IdempotencyKey {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Option<Self>, Infallible> {
        Ok(parts.extensions.get::<Self>().copied())
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for IdempotencyItem {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Option<Self>, Infallible> {
        Ok(parts.extensions.get::<Self>().copied())
    }
}

/// Checks `Idempotency-Key` (and `Idempotency-Item`) on writes and hands them to handlers.
#[expect(
    clippy::type_complexity,
    reason = "the Axum layer exposes its concrete handler and extractor types"
)]
pub fn idempotency_layer()
-> FromFnLayer<fn(Request, Next) -> BoxFuture<'static, Response>, (), (Request,)> {
    from_fn(check_keys as fn(Request, Next) -> BoxFuture<'static, Response>)
}

const ITEM_INDEX_LIMIT: u32 = 1 << 31;

fn check_keys(mut request: Request, next: Next) -> BoxFuture<'static, Response> {
    Box::pin(async move {
        if matches!(
            *request.method(),
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        ) && let Err(problem) = check_headers(&mut request)
        {
            return problem.into_response();
        }
        next.run(request).await
    })
}

fn check_headers(request: &mut Request) -> Result<(), ProblemResponse> {
    if let Some(key) = parse_header(
        request.headers().get_all(IDEMPOTENCY_KEY_HEADER),
        "Idempotency-Key",
        "Send a UUIDv7 as the Idempotency-Key.",
        IdempotencyKey::parse,
    )? {
        request.extensions_mut().insert(key);
    }
    if let Some(item) = parse_header(
        request.headers().get_all(IDEMPOTENCY_ITEM_HEADER),
        "Idempotency-Item",
        "Send the item's index as the Idempotency-Item.",
        |value| {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            value
                .parse::<u32>()
                .ok()
                .filter(|&item| item < ITEM_INDEX_LIMIT)
                .map(IdempotencyItem)
        },
    )? {
        request.extensions_mut().insert(item);
    }
    Ok(())
}

fn parse_header<T>(
    values: GetAll<'_, HeaderValue>,
    field: &'static str,
    detail: &'static str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, ProblemResponse> {
    let mut values = values.iter();
    match (values.next(), values.next()) {
        (None, _) => Ok(None),
        (Some(value), None) => value
            .to_str()
            .ok()
            .and_then(parse)
            .map(Some)
            .ok_or_else(|| invalid_header(field, detail)),
        (Some(_), Some(_)) => Err(invalid_header(field, detail)),
    }
}

fn invalid_header(field: &'static str, detail: &'static str) -> ProblemResponse {
    validation_failed(vec![
        InvalidField::builder()
            .field(field)
            .code("invalid_format")
            .detail(detail)
            .build(),
    ])
    .into()
}
