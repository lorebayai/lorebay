use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Error, Router};
use http_body::{Body as HttpBody, Frame, SizeHint};
use ipnet::IpNet;
use tokio::time::Instant;
use typed_builder::TypedBuilder;

use crate::serve::ConnectionMode;
use crate::{
    ListenerKind, ProblemResponse, address_key, close_connection, resolve_client, server_timeout,
};

// A client must leave three equal shares available to other addresses.
const CLIENT_SHARE: usize = 4;
const WARNING_INTERVAL: Duration = Duration::from_secs(60);
static WARNED: LazyLock<Mutex<HashMap<&'static str, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Shared admission count for one process's requests or one listener's open answers.
#[derive(Clone, Debug)]
pub struct AdmissionCount {
    limit: usize,
    key: &'static str,
    counts: Arc<Mutex<Counts>>,
}

impl AdmissionCount {
    pub fn new(limit: usize, key: &'static str) -> Self {
        Self {
            limit,
            key,
            counts: Arc::new(Mutex::new(Counts::default())),
        }
    }

    fn take(&self, client: Option<String>) -> Option<Place> {
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if counts.total >= self.limit
            || client.as_ref().is_some_and(|key| {
                counts.clients.get(key).copied().unwrap_or_default() >= self.limit / CLIENT_SHARE
            })
        {
            capacity_warning(self.key);
            return None;
        }
        counts.total += 1;
        if let Some(key) = &client {
            *counts.clients.entry(key.clone()).or_default() += 1;
        }
        Some(Place {
            counter: self.clone(),
            client,
        })
    }
}

/// Counts through the response head; place this inside page forwarding and outside listener preparation.
pub fn admit_requests(
    router: Router,
    count: AdmissionCount,
    kind: ListenerKind,
    trusted: Arc<[IpNet]>,
    ipv6: u8,
) -> Router {
    router.layer(from_fn_with_state(
        Admission::builder()
            .count(count)
            .kind(kind)
            .trusted(trusted)
            .ipv6(ipv6)
            .build(),
        admit,
    ))
}

/// Counts through the last response byte; merge health routes outside this layer.
pub fn count_open_answers(
    router: Router,
    count: AdmissionCount,
    kind: ListenerKind,
    trusted: Arc<[IpNet]>,
    ipv6: u8,
) -> Router {
    router.layer(from_fn_with_state(
        Admission::builder()
            .count(count)
            .kind(kind)
            .trusted(trusted)
            .ipv6(ipv6)
            .build(),
        count_answer,
    ))
}

#[derive(Debug, Default)]
struct Counts {
    total: usize,
    clients: HashMap<String, usize>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Admission {
    count: AdmissionCount,
    kind: ListenerKind,
    trusted: Arc<[IpNet]>,
    ipv6: u8,
}

impl Admission {
    fn take(&self, request: &Request) -> Option<Place> {
        let client = resolve_client(request, self.kind, &self.trusted)
            .filter(|(_, shared)| !shared)
            .map(|(address, _)| address_key(address, self.ipv6));
        self.count.take(client)
    }
}

struct Place {
    counter: AdmissionCount,
    client: Option<String>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut counts = self
            .counter
            .counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        counts.total -= 1;
        if let Some(key) = &self.client
            && let Some(count) = counts.clients.get_mut(key)
        {
            *count -= 1;
            if *count == 0 {
                counts.clients.remove(key);
            }
        }
    }
}

async fn admit(State(state): State<Admission>, request: Request, next: Next) -> Response {
    let Some(_place) = state.take(&request) else {
        return busy(&request);
    };
    next.run(request).await
}

async fn count_answer(State(state): State<Admission>, request: Request, next: Next) -> Response {
    if request
        .extensions()
        .get::<ConnectionMode>()
        .is_some_and(|mode| *mode == ConnectionMode::HealthOnly)
    {
        return busy(&request);
    }
    let Some(place) = state.take(&request) else {
        return busy(&request);
    };
    let response = next.run(request).await;
    let (parts, inner) = response.into_parts();
    Response::from_parts(
        parts,
        Body::new(OpenAnswer {
            inner,
            place: Some(place),
        }),
    )
}

fn busy(request: &Request) -> Response {
    let response = ProblemResponse::from(server_timeout()).into_response();
    if request.body().is_end_stream() {
        response
    } else {
        close_connection(response, request.version())
    }
}

pub(crate) fn capacity_warning(key: &'static str) {
    let now = Instant::now();
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    if warned
        .get(key)
        .is_none_or(|last| now.duration_since(*last) >= WARNING_INTERVAL)
    {
        tracing::warn!(key, "capacity number or client share reached");
        warned.insert(key, now);
    }
}

struct OpenAnswer {
    inner: Body,
    place: Option<Place>,
}

impl HttpBody for OpenAnswer {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        let frame = Pin::new(&mut self.inner).poll_frame(cx);
        if matches!(&frame, Poll::Ready(None | Some(Err(_)))) || self.inner.is_end_stream() {
            self.place.take();
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}
