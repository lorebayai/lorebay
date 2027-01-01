use std::borrow::Cow;
use std::future::{Future, pending};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::str;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{
    DefaultBodyLimit, FromRequestParts, MatchedPath, OriginalUri, RawPathParams, Request, State,
};
use axum::http::request::Parts;
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Error, Router};
use http::header::{
    CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, FORWARDED, PROXY_AUTHORIZATION, TE, TRAILER,
    TRANSFER_ENCODING, UPGRADE,
};
use http::{Extensions, HeaderMap, HeaderName, HeaderValue, Version};
use http_body::{Body as HttpBody, Frame};
use ipnet::IpNet;
use lorebay_messages::message;
use lorebay_problem::Problem;
use percent_encoding::percent_decode_str;
use pin_project_lite::pin_project;
use tokio::sync::watch;
use tokio::time::{Instant, Sleep, sleep, sleep_until, timeout};
use typed_builder::TypedBuilder;

use super::{
    NOT_FOUND_GENERIC, ProblemResponse, method_not_allowed, missing_content_type,
    payload_too_large, request_timeout, server_internal, server_timeout, unsupported_media_type,
};
use crate::observe::SlowAfter;
use crate::{HttpLimits, messages};

/// Media type accepted by default for requests with bodies.
pub const JSON_MEDIA_TYPE: &str = "application/json";
/// Internal listeners accept the client address from this header.
pub const CLIENT_ADDRESS_HEADER: &str = "lorebay-client-address";

/// Selects which forwarding data can supply the client address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListenerKind {
    /// Uses the client address header when present and valid.
    Internal,
    /// Resolves forwarded addresses through configured trusted proxies.
    Public,
    /// Accepts render-source calls without trusting forwarded client headers.
    Render,
}

impl ListenerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Public => "public",
            Self::Render => "render",
        }
    }
}

/// The namespace a request's address names: a slug or ID.
#[derive(Clone, Debug)]
pub struct TargetNamespace(pub String);

/// The client's address, for logs and abuse limits, never for authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientIp(pub IpAddr);

/// A route group's limits; a number left unset is the server's.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteLimits {
    #[builder(default = None)]
    pub body_limit: Option<usize>,
    #[builder(default = None)]
    pub body_idle: Option<Duration>,
    /// Time to finish reading the body from request start.
    #[builder(default = BodyWhole::Server)]
    pub body_whole: BodyWhole,
    /// Time to answer after the request body ends.
    #[builder(default = None)]
    pub timeout: Option<Duration>,
    #[builder(default = vec![JSON_MEDIA_TYPE])]
    pub media_types: Vec<&'static str>,
}

/// How long a route group's whole body may take to arrive.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BodyWhole {
    /// The server's `body.time`.
    #[default]
    Server,
    Set(Duration),
    /// No bound, as for uploads; the idle time still applies.
    Unbounded,
}

/// The numbers one request to a route group is held to.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct RequestLimits {
    pub body_limit: usize,
    pub body_idle: Duration,
    pub body_whole: Option<Duration>,
    pub timeout: Duration,
}

impl From<Duration> for BodyWhole {
    fn from(limit: Duration) -> Self {
        Self::Set(limit)
    }
}

impl RouteLimits {
    /// Fills each unset number with the server's, from the request's extensions.
    pub fn resolve(&self, extensions: &Extensions) -> RequestLimits {
        let server = HttpLimits::of(extensions);
        RequestLimits::builder()
            .body_limit(self.body_limit.unwrap_or(server.body_limit))
            .body_idle(self.body_idle.unwrap_or(server.body_idle))
            .body_whole(match self.body_whole {
                BodyWhole::Server => Some(server.body_time),
                BodyWhole::Set(limit) => Some(limit),
                BodyWhole::Unbounded => None,
            })
            .timeout(self.timeout.unwrap_or(server.request_timeout))
            .build()
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .copied()
            .ok_or_else(|| server_internal().into())
    }
}

/// Stores the matched route's `{namespace}` segment, when it has one, as a [`TargetNamespace`] extension.
pub async fn mark_target_namespace(parts: &mut Parts) {
    let slug = match RawPathParams::from_request_parts(parts, &()).await {
        Ok(params) => params
            .iter()
            .find_map(|(name, slug)| (name == "namespace").then(|| slug.to_owned())),
        Err(RawPathParamsRejection::InvalidUtf8InPathParam(_)) => {
            // Axum discards all captures when any capture contains invalid UTF-8.
            let (Some(route), Some(uri)) = (
                parts.extensions.get::<MatchedPath>(),
                parts.extensions.get::<OriginalUri>(),
            ) else {
                return;
            };
            let mut path_segments = uri.0.path().split('/');
            let mut namespace = None;
            for segment in route.as_str().split('/') {
                let Some(value) = path_segments.next() else {
                    return;
                };
                // Escaped braces prevent a direct comparison with the URI path.
                if segment.contains("{{") || segment.contains("}}") {
                    return;
                }
                if segment == "{namespace}" {
                    namespace = Some(value);
                } else if segment != value && !(segment.starts_with('{') && segment.ends_with('}'))
                {
                    return;
                }
            }
            if path_segments.next().is_some() {
                return;
            }
            namespace
                .and_then(|value| percent_decode_str(value).decode_utf8().ok())
                .map(Cow::into_owned)
        }
        Err(_) => None,
    };
    if let Some(slug) = slug {
        parts.extensions.insert(TargetNamespace(slug));
    }
}

/// Sets `ClientIp`, then strips `Cookie`, `Forwarded`, `X-Forwarded-*`, `X-Real-IP`, the client address header and hop-by-hop headers.
pub fn apply_listener<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    kind: ListenerKind,
    trusted_proxies: Vec<IpNet>,
) -> Router<S> {
    router.layer(from_fn_with_state(
        (kind, Arc::<[IpNet]>::from(trusted_proxies)),
        prepare_request,
    ))
}

/// Refuses requests outside Internal, including missing classes; wrap in `apply_problems` to render refusals.
/// Do not use inside a `HostRoute` with a surface; select its Internal listener instead.
pub fn internal_only<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router
        .method_not_allowed_fallback(|request: Request| async move {
            ProblemResponse::from(method_not_allowed(request.uri().path(), request.method()))
        })
        .layer(from_fn(|request: Request, next: Next| async move {
            if request.extensions().get::<ListenerKind>() == Some(&ListenerKind::Internal) {
                next.run(request).await
            } else {
                ProblemResponse::from(
                    Problem::builder()
                        .code(NOT_FOUND_GENERIC)
                        .detail(message!(messages, "not-found-generic"))
                        .build(),
                )
                .into_response()
            }
        }))
}

/// Bounds the bodies, media types and run time of `router`'s routes. Apply before `apply_problems` to render refusals.
pub fn apply_limits<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    limits: RouteLimits,
) -> Router<S> {
    router
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(Arc::new(limits), limit_request))
}

const X_FORWARDED_FOR: &str = "x-forwarded-for";
const X_FORWARDED_PREFIX: &str = "x-forwarded-";

async fn prepare_request(
    State((kind, trusted_proxies)): State<(ListenerKind, Arc<[IpNet]>)>,
    mut request: Request,
    next: Next,
) -> Response {
    request.extensions_mut().insert(kind);
    if let Some((client, _)) = resolve_client(&request, kind, &trusted_proxies) {
        request.extensions_mut().insert(ClientIp(client));
    } else {
        request.extensions_mut().remove::<ClientIp>();
    }
    strip_headers(request.headers_mut());
    next.run(request).await
}

pub(crate) fn resolve_client(
    request: &Request,
    kind: ListenerKind,
    trusted: &[IpNet],
) -> Option<(IpAddr, bool)> {
    let peer = request.extensions().get::<SocketAddr>()?.ip();
    let forwarded = request
        .headers()
        .get(CLIENT_ADDRESS_HEADER)
        .and_then(|value| parse_address(value.as_bytes()));
    let client = match kind {
        ListenerKind::Internal => forwarded.unwrap_or(peer),
        ListenerKind::Public => public_client_address(request.headers(), peer, trusted),
        ListenerKind::Render => peer,
    };
    let shared = trusted.iter().any(|network| network.contains(&client))
        || (kind == ListenerKind::Internal && forwarded.is_none());
    Some((client, shared))
}

/// Resolves the client for a Public request by walking back through trusted proxies.
pub fn public_client_address(
    headers: &HeaderMap,
    peer: IpAddr,
    trusted_proxies: &[IpNet],
) -> IpAddr {
    let forwarded = headers.get_all(X_FORWARDED_FOR);
    let hops = forwarded
        .iter()
        .rev()
        .flat_map(|value| value.as_bytes().rsplit(|byte| *byte == b','));
    let mut client = peer;
    for hop in hops {
        if !trusted_proxies
            .iter()
            .any(|network| network.contains(&client))
        {
            break;
        }
        let Some(address) = parse_address(hop) else {
            break;
        };
        client = address;
    }
    client
}

fn parse_address(bytes: &[u8]) -> Option<IpAddr> {
    str::from_utf8(bytes.trim_ascii()).ok()?.parse().ok()
}

fn strip_headers(headers: &mut HeaderMap) {
    let named_by_connection = headers
        .get_all(CONNECTION)
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .filter_map(|name| HeaderName::from_bytes(name.trim_ascii()).ok());
    let forwarded = headers
        .keys()
        .filter(|name| name.as_str().starts_with(X_FORWARDED_PREFIX))
        .cloned();
    let names: Vec<_> = named_by_connection.chain(forwarded).collect();
    for name in names {
        headers.remove(name);
    }
    for name in [
        CLIENT_ADDRESS_HEADER,
        CONNECTION.as_str(),
        COOKIE.as_str(),
        FORWARDED.as_str(),
        "keep-alive",
        PROXY_AUTHORIZATION.as_str(),
        "proxy-connection",
        TE.as_str(),
        TRAILER.as_str(),
        TRANSFER_ENCODING.as_str(),
        UPGRADE.as_str(),
        "x-real-ip",
    ] {
        headers.remove(name);
    }
}

async fn limit_request(
    State(limits): State<Arc<RouteLimits>>,
    request: Request,
    next: Next,
) -> Response {
    with_request_limits(&limits, request, |request| next.run(request)).await
}

/// Applies the route limits after route-specific credential and argument checks.
pub async fn with_request_limits(
    limits: &RouteLimits,
    request: Request,
    handle: impl AsyncFnOnce(Request) -> Response,
) -> Response {
    let started = Instant::now();
    let held = limits.resolve(request.extensions());
    if let Err(refusal) = check_body_headers(&request, held.body_limit, &limits.media_types) {
        return close_connection(refusal.into_response(), request.version());
    }
    within(held, Some(held.body_limit), started, request, handle).await
}

/// Bounds the body times and answer time of `router`'s routes by the server's numbers. Size and
/// media type are each route's own; one that sets no body limit takes the server's `body.limit`.
/// Apply before `apply_problems` to render refusals.
pub fn apply_deadlines<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router.layer(from_fn(bound_request))
}

/// Runs `handle` within the server's body times and answer time.
pub async fn with_deadlines(
    request: Request,
    handle: impl AsyncFnOnce(Request) -> Response,
) -> Response {
    let held = RouteLimits::builder().build().resolve(request.extensions());
    within(held, None, Instant::now(), request, handle).await
}

async fn bound_request(mut request: Request, next: Next) -> Response {
    let server = HttpLimits::of(request.extensions());
    DefaultBodyLimit::max(server.body_limit).apply(&mut request);
    with_deadlines(request, |request| next.run(request)).await
}

/// Time left for a handler's response once the request body has been read.
#[derive(Clone, Debug)]
pub struct ResponseDeadline {
    budget: Duration,
    start: ResponseStart,
}

#[derive(Clone, Debug)]
enum ResponseStart {
    AfterBody(watch::Receiver<Option<BodyEnd>>),
    Started(Instant),
}

impl ResponseDeadline {
    /// Returns no budget until the body is read successfully.
    pub fn remaining(&self) -> Option<Duration> {
        let at = match &self.start {
            ResponseStart::Started(at) => *at,
            ResponseStart::AfterBody(end) => end.borrow().filter(|end| end.completed)?.at,
        };
        Some(self.budget.saturating_sub(at.elapsed()))
    }

    /// Duration past which an answer is logged as slow.
    pub fn slow_after(&self) -> Duration {
        self.budget / 2
    }
}

/// `allowed` is the most bytes the body may hold, `None` where the route reads under its own limit.
async fn within(
    limits: RequestLimits,
    allowed: Option<usize>,
    started: Instant,
    mut request: Request,
    handle: impl AsyncFnOnce(Request) -> Response,
) -> Response {
    if request.body().is_end_stream() {
        let deadline = ResponseDeadline {
            budget: limits.timeout,
            start: ResponseStart::Started(started),
        };
        let slow_after = deadline.slow_after();
        request.extensions_mut().insert(deadline);
        let remaining = limits.timeout.saturating_sub(started.elapsed());
        let mut response = match timeout(remaining, handle(request)).await {
            Ok(response) => response,
            Err(_) => refusal_response(server_timeout()),
        };
        response.extensions_mut().insert(SlowAfter(slow_after));
        return response;
    }

    let version = request.version();
    let (closed, observer) = watch::channel(None);
    let whole_by = limits
        .body_whole
        .and_then(|limit| started.checked_add(limit));
    let idle_timer = started
        .checked_add(limits.body_idle)
        .map_or_else(|| sleep(limits.body_idle), sleep_until);
    let (mut parts, inner) = request.into_parts();
    let deadline = ResponseDeadline {
        budget: limits.timeout,
        start: ResponseStart::AfterBody(observer.clone()),
    };
    let slow_after = deadline.slow_after();
    parts.extensions.insert(deadline);
    let body = Body::new(LimitedBody {
        inner,
        progress: BodyProgress {
            closed,
            whole_by,
            ended: false,
        },
        allowed,
        received: 0,
        idle: limits.body_idle,
        idle_timer,
    });
    let response = tokio::select! {
        // A body reader gets its read failure before the whole-body deadline cancels the handler.
        biased;
        response = handle(Request::from_parts(parts, body)) => response,
        problem = deadline_problem(observer.clone(), whole_by, limits.timeout) => refusal_response(problem),
    };
    let end = *observer.borrow();
    let refusal = end.and_then(|end| end.refusal);
    let mut response = refusal.map_or(response, |refusal| refusal_response(refusal.problem()));
    response.extensions_mut().insert(SlowAfter(slow_after));
    if end.is_some_and(|end| end.completed) {
        response
    } else {
        close_connection(response, version)
    }
}

pub(crate) fn close_connection(mut response: Response, version: Version) -> Response {
    if version < Version::HTTP_2 {
        response
            .headers_mut()
            .insert(CONNECTION, HeaderValue::from_static("close"));
    }
    response
}

fn check_body_headers(
    request: &Request,
    body_limit: usize,
    media_types: &[&str],
) -> Result<(), ProblemResponse> {
    let headers = request.headers();
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .map(str::parse::<usize>);
    if declared
        .as_ref()
        .is_some_and(|length| !matches!(length, Ok(0)))
        || headers.contains_key(TRANSFER_ENCODING)
        || !request.body().is_end_stream()
    {
        let content_type = headers
            .get(CONTENT_TYPE)
            .ok_or_else(|| ProblemResponse::from(missing_content_type()))?;
        let essence = String::from_utf8_lossy(content_type.as_bytes());
        let essence = essence
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !media_types
            .iter()
            .any(|configured| configured.eq_ignore_ascii_case(&essence))
        {
            return Err(unsupported_media_type(&essence).into());
        }
    }
    if declared.is_some_and(|length| length.ok().is_none_or(|length| length > body_limit)) {
        return Err(payload_too_large(body_limit).into());
    }
    Ok(())
}

async fn deadline_problem(
    mut observer: watch::Receiver<Option<BodyEnd>>,
    whole_by: Option<Instant>,
    route_budget: Duration,
) -> Problem {
    let ended = tokio::select! {
        biased;
        ended = observer.wait_for(Option::is_some) => ended.ok().and_then(|end| *end),
        () = wait_until(whole_by) => return request_timeout(),
    };
    let at = ended.map_or_else(Instant::now, |end| end.at);
    sleep(route_budget.saturating_sub(at.elapsed())).await;
    server_timeout()
}

async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline).await,
        None => pending().await,
    }
}

fn refusal_response(problem: Problem) -> Response {
    ProblemResponse::from(problem).into_response()
}

#[derive(Clone, Copy, Debug)]
enum BodyRefusal {
    TimedOut,
    TooLarge(usize),
}

impl BodyRefusal {
    fn problem(self) -> Problem {
        match self {
            Self::TimedOut => request_timeout(),
            Self::TooLarge(limit) => payload_too_large(limit),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BodyEnd {
    at: Instant,
    refusal: Option<BodyRefusal>,
    completed: bool,
}

struct BodyProgress {
    closed: watch::Sender<Option<BodyEnd>>,
    whole_by: Option<Instant>,
    ended: bool,
}

impl BodyProgress {
    fn whole_elapsed(&self, now: Instant) -> bool {
        self.whole_by.is_some_and(|deadline| now >= deadline)
    }

    fn finish(&mut self, refusal: Option<BodyRefusal>, completed: bool) {
        if !self.ended {
            self.ended = true;
            let at = Instant::now();
            let refusal =
                refusal.or_else(|| self.whole_elapsed(at).then_some(BodyRefusal::TimedOut));
            let completed = completed && refusal.is_none();
            self.closed.send_replace(Some(BodyEnd {
                at,
                refusal,
                completed,
            }));
        }
    }

    fn fail(&mut self, refusal: BodyRefusal) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        self.finish(Some(refusal), false);
        Poll::Ready(Some(Err(Error::new("request body exceeded a route limit"))))
    }
}

impl Drop for BodyProgress {
    fn drop(&mut self) {
        self.finish(None, false);
    }
}

pin_project! {
    struct LimitedBody {
        inner: Body,
        progress: BodyProgress,
        allowed: Option<usize>,
        received: usize,
        idle: Duration,
        #[pin]
        idle_timer: Sleep,
    }
}

impl HttpBody for LimitedBody {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let mut this = self.project();
        if this.progress.ended {
            return Poll::Ready(None);
        }
        if this.progress.whole_elapsed(Instant::now()) {
            return this.progress.fail(BodyRefusal::TimedOut);
        }

        let frame = match Pin::new(&mut *this.inner).poll_frame(context) {
            Poll::Ready(frame) => frame,
            Poll::Pending if this.idle_timer.as_mut().poll(context).is_ready() => {
                return this.progress.fail(BodyRefusal::TimedOut);
            }
            Poll::Pending => return Poll::Pending,
        };
        let frame = match frame {
            Some(Ok(frame)) => frame,
            Some(Err(error)) => {
                this.progress.finish(None, false);
                return Poll::Ready(Some(Err(error)));
            }
            None => {
                this.progress.finish(None, true);
                return Poll::Ready(None);
            }
        };
        let size = frame.data_ref().map_or(0, Bytes::len);
        *this.received = this.received.saturating_add(size);
        if let Some(limit) = *this.allowed
            && *this.received > limit
        {
            return this.progress.fail(BodyRefusal::TooLarge(limit));
        }
        if this.inner.is_end_stream() {
            this.progress.finish(None, true);
        } else if size > 0
            && let Some(deadline) = Instant::now().checked_add(*this.idle)
        {
            this.idle_timer.reset(deadline);
        }
        Poll::Ready(Some(Ok(frame)))
    }

    fn is_end_stream(&self) -> bool {
        self.progress.ended
    }
}
