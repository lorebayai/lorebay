use std::borrow::Cow;
use std::time::Instant;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use opentelemetry::metrics::{Histogram, UpDownCounter};
use opentelemetry::trace::TraceContextExt;
use opentelemetry::{KeyValue, global};
use tracing::{Instrument, Level, Span, event, field, info_span};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::ListenerKind;
use crate::contract::problem_code;

/// A matched route template or a bounded fallback label, carried with a response.
#[derive(Clone, Debug)]
pub struct HttpRoute(Cow<'static, str>);

impl HttpRoute {
    pub const WEB: Self = Self(Cow::Borrowed("_web"));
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

/// Logs one summary and measures time to the response head; merge health probes outside it.
pub fn observe_requests(router: Router, kind: ListenerKind) -> Router {
    let meter = global::meter("lorebay-http");
    let duration = meter
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .build();
    let active = meter
        .i64_up_down_counter("http.server.active_requests")
        .with_unit("{request}")
        .build();
    router.layer(from_fn_with_state((kind, duration, active), observe))
}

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
    http_request_id: Uuid,
    trace_ids: Option<(String, String)>,
    method: &'static str,
    route: HttpRoute,
    status: StatusCode,
    duration_ms: f64,
    listener: &'static str,
    error_code: Option<&'static str>,
}

impl RequestLog {
    fn emit(self) {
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
                    duration_ms = self.duration_ms,
                    listener = self.listener,
                    error_code = self.error_code,
                    "request finished"
                );
            }};
        }
        match self.status {
            StatusCode::SERVICE_UNAVAILABLE => finished!(Level::WARN),
            status if status.is_server_error() && status != StatusCode::NOT_IMPLEMENTED => {
                finished!(Level::ERROR)
            }
            _ => finished!(Level::INFO),
        }
    }
}

async fn observe(
    State((kind, duration, active)): State<(ListenerKind, Histogram<f64>, UpDownCounter<i64>)>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let request_method = request.method().clone();
    let method = bounded_method(&request_method);
    let captured = request
        .extensions()
        .get::<MatchedPath>()
        .map(|route| HttpRoute(route.as_str().to_owned().into()));
    let http_request_id = Uuid::now_v7();
    let span = info_span!("http.request", %http_request_id, method, "http.route" = field::Empty, listener = kind.label());
    let active = ActiveCount::new(
        active,
        vec![
            KeyValue::new("http.request.method", method),
            KeyValue::new("listener", kind.label()),
        ],
    );
    let response = next.run(request).instrument(span.clone()).await;
    let elapsed = started.elapsed();
    drop(active);
    let route = response
        .extensions()
        .get::<HttpRoute>()
        .cloned()
        .or(captured)
        .unwrap_or(HttpRoute(Cow::Borrowed("_unmatched")));
    span.record("http.route", route.0.as_ref());
    let trace_ids = trace_ids(&span);
    drop(span);
    let error_code = problem_code(&response);
    duration.record(
        elapsed.as_secs_f64(),
        &request_attributes(
            &request_method,
            Some(&route),
            response.status(),
            error_code,
            kind,
        ),
    );
    RequestLog {
        http_request_id,
        trace_ids,
        method,
        route,
        status: response.status(),
        duration_ms: elapsed.as_secs_f64() * 1000.0,
        listener: kind.label(),
        error_code,
    }
    .emit();
    response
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
    use axum::http::{Request, StatusCode};
    use opentelemetry::KeyValue;
    use uuid::Uuid;

    use super::{HttpRoute, request_attributes};
    use crate::ListenerKind;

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
