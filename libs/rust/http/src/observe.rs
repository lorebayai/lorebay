use std::borrow::Cow;
use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::HeaderName;
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use ipnet::IpNet;
use opentelemetry::metrics::{Histogram, UpDownCounter};
use opentelemetry::trace::TraceContextExt;
use opentelemetry::{KeyValue, global};
use tracing::{Instrument, Level, Span, event, field, info_span};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::ListenerKind;
use crate::contract::problem_code;
use crate::error_slot::scope_server_error;

/// Header name carrying the request correlation ID.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// A matched route template or a bounded fallback label, carried with a response.
#[derive(Clone, Debug)]
pub struct HttpRoute(Cow<'static, str>);

impl HttpRoute {
    pub const WEB: Self = Self(Cow::Borrowed("_web"));
}

/// Request correlation ID kept from a trusted peer or generated as a UUIDv7.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestId(HeaderValue);

impl RequestId {
    /// Returns the header value as sent or generated.
    pub fn as_header_value(&self) -> &HeaderValue {
        &self.0
    }

    /// Returns the request ID as a string slice.
    pub fn as_str(&self) -> &str {
        self.0.to_str().unwrap_or_default()
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Preserves matched templates on responses, including requests refused before dispatch.
pub fn mark_route<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router.layer(from_fn(|request: Request, next: Next| async move {
        let route = request.extensions().get::<MatchedPath>().cloned();
        let mut response = next.run(request).await;
        if let Some(route) = route {
            response
                .extensions_mut()
                .insert(HttpRoute(route.as_str().to_owned().into()));
        }
        response
    }))
}

/// Logs one summary, propagates `RequestId`, and measures time to the response head; merge health probes outside it.
pub fn observe_requests(
    router: Router,
    kind: ListenerKind,
    trusted_proxies: Arc<[IpNet]>,
) -> Router {
    let meter = global::meter("lorebay-http");
    let duration = meter
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .build();
    let active = meter
        .i64_up_down_counter("http.server.active_requests")
        .with_unit("{request}")
        .build();
    let state = ObserveState {
        kind,
        duration,
        active,
        trusted: trusted_proxies,
    };
    router.layer(from_fn_with_state(state, observe))
}

#[derive(Clone, Debug)]
struct ObserveState {
    kind: ListenerKind,
    duration: Histogram<f64>,
    active: UpDownCounter<i64>,
    trusted: Arc<[IpNet]>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SlowAfter(pub(crate) Duration);

#[derive(Debug)]
pub(crate) struct ActiveCount {
    counter: UpDownCounter<i64>,
    attributes: Vec<KeyValue>,
}

impl ActiveCount {
    pub(crate) fn new(counter: UpDownCounter<i64>, attributes: Vec<KeyValue>) -> Self {
        counter.add(1, &attributes);
        Self {
            counter,
            attributes,
        }
    }
}

impl Drop for ActiveCount {
    fn drop(&mut self) {
        self.counter.add(-1, &self.attributes);
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RequestLog {
    http_request_id: RequestId,
    trace_ids: Option<(String, String)>,
    method: &'static str,
    route: HttpRoute,
    status: StatusCode,
    duration: Duration,
    slow_after: Option<Duration>,
    listener: &'static str,
    error_code: Option<&'static str>,
    error: Option<String>,
}

impl RequestLog {
    fn finish(self, histogram: &Histogram<f64>, request_method: &Method, kind: ListenerKind) {
        histogram.record(
            self.duration.as_secs_f64(),
            &request_attributes(
                request_method,
                Some(&self.route),
                self.status,
                self.error_code,
                kind,
            ),
        );
        self.emit();
    }

    fn emit(self) {
        let slow = self
            .slow_after
            .is_some_and(|threshold| self.duration > threshold);
        let is_error = self.status.is_server_error()
            && self.status != StatusCode::SERVICE_UNAVAILABLE
            && self.status != StatusCode::NOT_IMPLEMENTED;
        let request_error = is_error.then_some(self.error.as_deref()).flatten();
        macro_rules! finished {
            ($level:expr) => {{
                event!(
                    $level,
                    http_request_id = %self.http_request_id,
                    trace_id = self.trace_ids.as_ref().map(|ids| ids.0.as_str()),
                    span_id = self.trace_ids.as_ref().map(|ids| ids.1.as_str()),
                    method = self.method,
                    "http.route" = self.route.0.as_ref(),
                    status = self.status.as_u16(),
                    duration_ms = self.duration.as_secs_f64() * 1000.0,
                    listener = self.listener,
                    error_code = self.error_code,
                    error = request_error,
                    "request finished"
                );
            }};
        }
        match self.status {
            StatusCode::SERVICE_UNAVAILABLE => finished!(Level::WARN),
            _ if is_error => finished!(Level::ERROR),
            _ if slow => finished!(Level::WARN),
            _ => finished!(Level::INFO),
        }
        if !is_error && let Some(error) = self.error.as_deref() {
            event!(
                Level::ERROR,
                http_request_id = %self.http_request_id,
                trace_id = self.trace_ids.as_ref().map(|ids| ids.0.as_str()),
                span_id = self.trace_ids.as_ref().map(|ids| ids.1.as_str()),
                error,
                "server error"
            );
        }
    }
}

async fn observe(State(state): State<ObserveState>, mut request: Request, next: Next) -> Response {
    let started = Instant::now();
    let request_method = request.method().clone();
    let method = bounded_method(&request_method);
    let captured = request
        .extensions()
        .get::<MatchedPath>()
        .map(|route| HttpRoute(route.as_str().to_owned().into()));
    let http_request_id = resolve_request_id(&request, state.kind, &state.trusted);
    request.extensions_mut().insert(http_request_id.clone());
    let span = info_span!(
        "http.request",
        %http_request_id,
        method,
        "http.route" = field::Empty,
        listener = state.kind.label()
    );
    let active = ActiveCount::new(
        state.active,
        vec![
            KeyValue::new("http.request.method", method),
            KeyValue::new("listener", state.kind.label()),
        ],
    );
    let (mut response, error) =
        scope_server_error(next.run(request).instrument(span.clone())).await;
    let elapsed = started.elapsed();
    drop(active);
    let route = response
        .extensions()
        .get::<HttpRoute>()
        .cloned()
        .or(captured)
        .unwrap_or(HttpRoute(Cow::Borrowed("_unmatched")));
    let slow_after = response.extensions().get::<SlowAfter>().map(|slow| slow.0);
    span.record("http.route", route.0.as_ref());
    let trace_ids = trace_ids(&span);
    drop(span);
    let error_code = problem_code(&response);
    response.headers_mut().insert(
        HeaderName::from_static(REQUEST_ID_HEADER),
        http_request_id.0.clone(),
    );
    RequestLog {
        http_request_id,
        trace_ids,
        method,
        route,
        status: response.status(),
        duration: elapsed,
        slow_after,
        listener: state.kind.label(),
        error_code,
        error,
    }
    .finish(&state.duration, &request_method, state.kind);
    response
}

fn resolve_request_id(request: &Request, kind: ListenerKind, trusted: &[IpNet]) -> RequestId {
    let trusted_peer = request
        .extensions()
        .get::<SocketAddr>()
        .is_some_and(|peer| trusted.iter().any(|network| network.contains(&peer.ip())));
    let mut inbound_ids = request.headers().get_all(REQUEST_ID_HEADER).iter();
    let inbound = inbound_ids.next().filter(|_| inbound_ids.next().is_none());
    request_id(kind, trusted_peer, inbound)
}

fn request_id(kind: ListenerKind, trusted_peer: bool, inbound: Option<&HeaderValue>) -> RequestId {
    let trusted = match kind {
        ListenerKind::Internal => true,
        ListenerKind::Public => trusted_peer,
        ListenerKind::Render => false,
    };
    if trusted
        && let Some(value) = inbound
        && value
            .to_str()
            .ok()
            .is_some_and(|text| Uuid::parse_str(text).is_ok())
    {
        return RequestId(value.clone());
    }
    let mut buffer = Uuid::encode_buffer();
    let text = Uuid::now_v7().hyphenated().encode_lower(&mut buffer);
    let value = HeaderValue::from_bytes(text.as_bytes())
        .unwrap_or_else(|_| HeaderValue::from_static("00000000-0000-0000-0000-000000000000"));
    RequestId(value)
}

fn bounded_method(method: &Method) -> &'static str {
    match method.as_str() {
        "CONNECT" => "CONNECT",
        "DELETE" => "DELETE",
        "GET" => "GET",
        "HEAD" => "HEAD",
        "OPTIONS" => "OPTIONS",
        "PATCH" => "PATCH",
        "POST" => "POST",
        "PUT" => "PUT",
        "TRACE" => "TRACE",
        _ => "_OTHER",
    }
}

fn request_attributes(
    method: &Method,
    route: Option<&HttpRoute>,
    status: StatusCode,
    problem_code: Option<&'static str>,
    kind: ListenerKind,
) -> Vec<KeyValue> {
    let mut attributes = vec![
        KeyValue::new("http.request.method", bounded_method(method)),
        KeyValue::new(
            "http.route",
            route
                .map_or("_unmatched", |route| route.0.as_ref())
                .to_owned(),
        ),
        KeyValue::new("http.response.status_code", i64::from(status.as_u16())),
        KeyValue::new("listener", kind.label()),
    ];
    if status.is_server_error() {
        attributes.push(KeyValue::new(
            "error.type",
            problem_code.map_or_else(|| status.as_u16().to_string(), str::to_owned),
        ));
    }
    attributes
}

fn trace_ids(span: &Span) -> Option<(String, String)> {
    let context = span.context();
    let context_span = context.span();
    let context = context_span.span_context();
    (context.is_valid() && context.is_sampled()).then(|| {
        (
            context.trace_id().to_string(),
            context.span_id().to_string(),
        )
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderValue, Request, StatusCode};
    use opentelemetry::KeyValue;
    use uuid::{Uuid, Version};

    use super::{HttpRoute, request_attributes, request_id};
    use crate::ListenerKind;

    #[test]
    fn request_id_keeps_only_trusted_uuid_values() {
        let hyphenated = "0193a5a5-0000-7000-8000-000000000001";
        let hex_32 = "0193a5a5000070008000000000000001";
        for (kind, trusted_peer, inbound, keep_as_sent) in [
            (ListenerKind::Internal, false, Some(hyphenated), true),
            (ListenerKind::Public, true, Some(hex_32), true),
            (ListenerKind::Public, false, Some(hyphenated), false),
            (ListenerKind::Public, true, Some("not-a-uuid"), false),
            (ListenerKind::Public, true, None, false),
            (ListenerKind::Render, true, Some(hyphenated), false),
        ] {
            let header = inbound.map(|value| HeaderValue::from_str(value).unwrap());
            let actual = request_id(kind, trusted_peer, header.as_ref());
            if keep_as_sent {
                assert_eq!(actual.as_str(), inbound.unwrap());
            } else {
                if let Some(sent) = inbound {
                    assert_ne!(actual.as_str(), sent);
                }
                let parsed = Uuid::parse_str(actual.as_str()).unwrap();
                assert_eq!(parsed.get_version(), Some(Version::SortRand));
            }
        }
    }

    #[test]
    fn request_attributes_bound_caller_values() {
        let template = HttpRoute("/v1/namespaces/{namespace}/tasks".into());
        let random_path = format!("/{}", Uuid::now_v7());
        for (method, route, status, code, expected_method, expected_route, error) in [
            (
                "GET",
                Some(&template),
                200,
                None,
                "GET",
                template.0.as_ref(),
                None,
            ),
            ("BREW", None, 404, None, "_OTHER", "_unmatched", None),
            ("GET", Some(&HttpRoute::WEB), 200, None, "GET", "_web", None),
            (
                "POST",
                Some(&template),
                500,
                Some("server.internal"),
                "POST",
                template.0.as_ref(),
                Some("server.internal"),
            ),
            ("GET", None, 502, None, "GET", "_unmatched", Some("502")),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(&random_path)
                .body(())
                .unwrap();
            let attributes = request_attributes(
                request.method(),
                route,
                StatusCode::from_u16(status).unwrap(),
                code,
                ListenerKind::Public,
            );
            let mut expected = vec![
                KeyValue::new("http.request.method", expected_method),
                KeyValue::new("http.route", expected_route.to_owned()),
                KeyValue::new("http.response.status_code", i64::from(status)),
                KeyValue::new("listener", "public"),
            ];
            if let Some(error) = error {
                expected.push(KeyValue::new("error.type", error));
            }
            assert_eq!(attributes, expected);
            assert!(
                attributes
                    .iter()
                    .all(|attribute| attribute.value.as_str() != random_path)
            );
        }
    }
}
