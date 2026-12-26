use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{OptionalFromRequestParts, Request};
use axum::middleware::{FromFnLayer, Next, from_fn};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use http::header::{GetAll, HeaderValue};
use http::request::Parts;
use http::{HeaderMap, Method};
use lorebay_messages::{Message, message};
use lorebay_problem::{InvalidField, Problem};
use uuid::{Uuid, Variant, Version};

use crate::{HttpLimits, ProblemResponse, messages, validation_failed};

/// Header for the key of a write or bulk run.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
/// Header for the index of a write in a bulk run.
pub const IDEMPOTENCY_ITEM_HEADER: &str = "idempotency-item";

/// A UUID that identifies an idempotent write, and how long its outcome is kept.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IdempotencyKey {
    id: Uuid,
    kept: Duration,
}

/// The caller's item index in a bulk run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IdempotencyItem(u32);

impl IdempotencyKey {
    /// Creates a fresh UUIDv7 key.
    pub fn mint(kept: Duration) -> Self {
        Self {
            id: Uuid::now_v7(),
            kept,
        }
    }

    /// Accepts a UUID of version 7 with the RFC 4122 variant.
    pub fn parse(value: &str, kept: Duration) -> Option<Self> {
        let id = Uuid::parse_str(value).ok()?;
        (id.get_version() == Some(Version::SortRand) && id.get_variant() == Variant::RFC4122)
            .then_some(Self { id, kept })
    }

    /// Accepts any UUID, for a key sent as a tool's argument.
    pub fn parse_any(value: &str, kept: Duration) -> Option<Self> {
        Uuid::parse_str(value).ok().map(|id| Self { id, kept })
    }

    /// Returns the validated UUID.
    pub fn get(self) -> Uuid {
        self.id
    }

    /// Returns how long a first write under this key stays replayable.
    pub fn kept(self) -> Duration {
        self.kept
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
    let kept = HttpLimits::of(request.extensions()).write_replay;
    let (key, item) =
        check_idempotency_headers(request.headers(), kept).map_err(ProblemResponse::from)?;
    if let Some(key) = key {
        request.extensions_mut().insert(key);
    }
    if let Some(item) = item {
        request.extensions_mut().insert(item);
    }
    Ok(())
}

/// Checks the format of the idempotency headers without claiming or recording a write;
/// `kept` is how long the key's outcome is kept.
#[expect(
    clippy::result_large_err,
    reason = "callers turn the shared problem into their listener's response type"
)]
pub fn check_idempotency_headers(
    headers: &HeaderMap,
    kept: Duration,
) -> Result<(Option<IdempotencyKey>, Option<IdempotencyItem>), Problem> {
    let key = parse_header(
        headers.get_all(IDEMPOTENCY_KEY_HEADER),
        "Idempotency-Key",
        message!(messages, "validation-failed-idempotency-key"),
        |value| IdempotencyKey::parse(value, kept),
    )
    .map_err(|field| validation_failed(vec![field]))?;
    let item = parse_header(
        headers.get_all(IDEMPOTENCY_ITEM_HEADER),
        "Idempotency-Item",
        message!(messages, "validation-failed-idempotency-item"),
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
    )
    .map_err(|field| validation_failed(vec![field]))?;
    Ok((key, item))
}

fn parse_header<T>(
    values: GetAll<'_, HeaderValue>,
    field: &'static str,
    detail: Message,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, InvalidField> {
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

fn invalid_header(field: &'static str, detail: Message) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid_format")
        .detail(detail)
        .build()
}
