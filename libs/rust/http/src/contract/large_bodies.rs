use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Error, Router};
use http::header::CONTENT_LENGTH;
use http::request::Parts;
use http_body::{Body as HttpBody, Frame};
use typed_builder::TypedBuilder;

use crate::{HttpLimits, ProblemResponse, payload_too_large, server_timeout};

/// Shared bytes above the server's free body allowance: one share per account, four in all.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LargeBodies {
    share: usize,
    accounts: Arc<Mutex<HashMap<Option<String>, usize>>>,
}

/// Holds one request's bytes until its response and any detached work have ended.
#[derive(Clone, Debug)]
pub struct BodyRoom(Arc<Mutex<Room>>);

impl LargeBodies {
    pub fn new(share: usize) -> Self {
        Self {
            share,
            accounts: Arc::default(),
        }
    }
}

impl BodyRoom {
    /// Sets the verified person's account before taking any room; later changes are ignored.
    pub fn for_account(&self, account: Option<&str>) {
        let mut room = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if room.held == 0 {
            room.account = account.map(str::to_owned);
        }
    }

    fn take(&self, bytes: usize) -> bool {
        let mut room = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut accounts = room
            .large
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let held = accounts.get(&room.account).copied().unwrap_or_default();
        let total: usize = accounts.values().sum();
        if held.saturating_add(bytes) > room.large.share
            || total.saturating_add(bytes) > room.large.share.saturating_mul(4)
        {
            drop(accounts);
            room.refusal = Some(Refusal::Busy);
            return false;
        }
        accounts.insert(room.account.clone(), held + bytes);
        drop(accounts);
        room.held += bytes;
        true
    }

    fn refusal(&self) -> Option<Refusal> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refusal
    }
}

/// Sets the route's body size and accounts for bytes above the server's body allowance.
/// Apply inside deadline layers and outside caller extraction, and wrap with `apply_problems`.
pub fn apply_body_limit<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    bytes: usize,
) -> Router<S> {
    apply_body_limit_by(router, bytes, move |_| bytes)
}

/// [`apply_body_limit`] for a route whose size depends on the request. `bytes` returns at most
/// `largest`.
pub fn apply_body_limit_by<S, F>(router: Router<S>, largest: usize, bytes: F) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    F: Fn(&Parts) -> usize + Clone + Send + Sync + 'static,
{
    router.layer(from_fn_with_state(
        (bytes, LargeBodies::new(largest)),
        limit_body::<F>,
    ))
}

#[derive(Clone, Copy, Debug)]
enum Refusal {
    Busy,
    TooLarge(usize),
}

#[derive(Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Room {
    large: LargeBodies,
    account: Option<String>,
    held: usize,
    refusal: Option<Refusal>,
}

impl Drop for Room {
    fn drop(&mut self) {
        if self.held == 0 {
            return;
        }
        let mut accounts = self
            .large
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = accounts.get_mut(&self.account) {
            *held -= self.held;
            if *held == 0 {
                accounts.remove(&self.account);
            }
        }
    }
}

#[derive(Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CountedBody {
    body: Body,
    room: BodyRoom,
    free: usize,
    limit: usize,
    received: usize,
    declared: Option<usize>,
}

impl HttpBody for CountedBody {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        if self.room.refusal().is_some() {
            return Poll::Ready(None);
        }
        if self.declared.take().is_some_and(|bytes| bytes > self.limit) {
            return self.too_large();
        }
        let frame = match Pin::new(&mut self.body).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => frame,
            other => return other,
        };
        let before = self.received.saturating_sub(self.free);
        self.received = self
            .received
            .saturating_add(frame.data_ref().map_or(0, Bytes::len));
        if self.received > self.limit {
            return self.too_large();
        }
        let bytes = self.received.saturating_sub(self.free) - before;
        if bytes > 0 && !self.room.take(bytes) {
            return Poll::Ready(Some(Err(Error::new(io::Error::other(
                "body room unavailable",
            )))));
        }
        Poll::Ready(Some(Ok(frame)))
    }
}

impl CountedBody {
    fn too_large(&self) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        self.room
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refusal = Some(Refusal::TooLarge(self.limit));
        Poll::Ready(Some(Err(Error::new(io::Error::other(
            "body exceeds route limit",
        )))))
    }
}

async fn limit_body<F: Fn(&Parts) -> usize>(
    State((bytes, fallback)): State<(F, LargeBodies)>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let bytes = bytes(&parts);
    let mut limits = HttpLimits::of(&parts.extensions);
    let room = BodyRoom(Arc::new(Mutex::new(Room {
        large: parts
            .extensions
            .get::<LargeBodies>()
            .cloned()
            .unwrap_or(fallback),
        account: None,
        held: 0,
        refusal: None,
    })));
    let body = CountedBody {
        body,
        room: room.clone(),
        free: limits.body_limit,
        limit: bytes,
        received: 0,
        declared: parts
            .headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()?.parse().ok()),
    };
    limits.body_limit = bytes;
    parts.extensions.insert(limits);
    parts.extensions.insert(room.clone());
    let response = next.run(Request::from_parts(parts, Body::new(body))).await;
    match room.refusal() {
        Some(Refusal::Busy) => ProblemResponse::from(server_timeout()).into_response(),
        Some(Refusal::TooLarge(limit)) => {
            ProblemResponse::from(payload_too_large(limit)).into_response()
        }
        None => response,
    }
}
