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
use http::{HeaderMap, HeaderName};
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
use crate::messages;

/// Maximum request body size, in bytes, unless a route sets its own limit.
pub const DEFAULT_BODY_LIMIT: usize = 1_048_576;
/// Longest wait for the next body frame by default.
pub const BODY_IDLE_LIMIT: Duration = Duration::from_secs(30);
/// Longest time to read the entire request body by default.
pub const BODY_WHOLE_LIMIT: Duration = Duration::from_secs(120);
/// Longest time to answer after the request body ends by default.
pub const ROUTE_TIMEOUT: Duration = Duration::from_secs(30);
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

/// The namespace a request's address names: a slug or ID, and for the MCP address check a slug.
#[derive(Clone, Debug)]
pub struct TargetNamespace(pub String);

/// The client's address, for logs and abuse limits, never for authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientIp(pub IpAddr);

/// A route group's limits, constants per router.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteLimits {
    #[builder(default = DEFAULT_BODY_LIMIT)]
    pub body_limit: usize,
    #[builder(default = BODY_IDLE_LIMIT)]
    pub body_idle: Duration,
    /// Time to finish reading the body from request start, or `None` for uploads.
    #[builder(default = Some(BODY_WHOLE_LIMIT))]
    pub body_whole: Option<Duration>,
    #[builder(default = ROUTE_TIMEOUT)]
    pub timeout: Duration,
    #[builder(default = vec![JSON_MEDIA_TYPE])]
    pub media_types: Vec<&'static str>,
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
    if let Some(peer) = request.extensions().get::<SocketAddr>() {
        let client = match kind {
            ListenerKind::Internal => request
                .headers()
                .get(CLIENT_ADDRESS_HEADER)
                .and_then(|value| parse_address(value.as_bytes()))
                .unwrap_or_else(|| peer.ip()),
            ListenerKind::Public => {
                public_client_address(request.headers(), peer.ip(), &trusted_proxies)
            }
            ListenerKind::Render => peer.ip(),
        };
        request.extensions_mut().insert(ClientIp(client));
    } else {
        request.extensions_mut().remove::<ClientIp>();
    }
    strip_headers(request.headers_mut());
    next.run(request).await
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
    if let Err(refusal) = check_body_headers(&request, limits) {
        return refusal.into_response();
    }
    if request.body().is_end_stream() {
        let remaining = limits.timeout.saturating_sub(started.elapsed());
        return match timeout(remaining, handle(request)).await {
            Ok(response) => response,
            Err(_) => refusal_response(server_timeout()),
        };
    }

    let (closed, observer) = watch::channel(None);
    let whole_by = limits
        .body_whole
        .and_then(|limit| started.checked_add(limit));
    let idle_timer = started
        .checked_add(limits.body_idle)
        .map_or_else(|| sleep(limits.body_idle), sleep_until);
    let (parts, inner) = request.into_parts();
    let body = Body::new(LimitedBody {
        inner,
        progress: BodyProgress {
            closed,
            whole_by,
            ended: false,
        },
        remaining: limits.body_limit,
        idle: limits.body_idle,
        idle_timer,
    });
    let response = tokio::select! {
        // A body reader gets its read failure before the whole-body deadline cancels the handler.
        biased;
        response = handle(Request::from_parts(parts, body)) => response,
        problem = deadline_problem(observer.clone(), whole_by, limits.timeout) => refusal_response(problem),
    };
    let refusal = observer.borrow().and_then(|end| end.refusal);
    refusal.map_or(response, |refusal| {
        refusal_response(refusal.problem(limits.body_limit))
    })
}

fn check_body_headers(request: &Request, limits: &RouteLimits) -> Result<(), ProblemResponse> {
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
        if !limits
            .media_types
            .iter()
            .any(|configured| configured.eq_ignore_ascii_case(&essence))
        {
            return Err(unsupported_media_type(&essence).into());
        }
    }
    if declared.is_some_and(|length| length.ok().is_none_or(|length| length > limits.body_limit)) {
        return Err(payload_too_large(limits.body_limit).into());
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

#[derive(Clone, Copy)]
enum BodyRefusal {
    TimedOut,
    TooLarge,
}

impl BodyRefusal {
    fn problem(self, limit: usize) -> Problem {
        match self {
            Self::TimedOut => request_timeout(),
            Self::TooLarge => payload_too_large(limit),
        }
    }
}

#[derive(Clone, Copy)]
struct BodyEnd {
    at: Instant,
    refusal: Option<BodyRefusal>,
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

    fn finish(&mut self, refusal: Option<BodyRefusal>) {
        if !self.ended {
            self.ended = true;
            let at = Instant::now();
            let refusal =
                refusal.or_else(|| self.whole_elapsed(at).then_some(BodyRefusal::TimedOut));
            self.closed.send_replace(Some(BodyEnd { at, refusal }));
        }
    }

    fn fail(&mut self, refusal: BodyRefusal) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        self.finish(Some(refusal));
        Poll::Ready(Some(Err(Error::new("request body exceeded a route limit"))))
    }
}

impl Drop for BodyProgress {
    fn drop(&mut self) {
        self.finish(None);
    }
}

pin_project! {
    struct LimitedBody {
        inner: Body,
        progress: BodyProgress,
        remaining: usize,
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
        let Some(Ok(frame)) = frame else {
            this.progress.finish(None);
            return Poll::Ready(frame);
        };
        let size = frame.data_ref().map_or(0, Bytes::len);
        let Some(remaining) = this.remaining.checked_sub(size) else {
            return this.progress.fail(BodyRefusal::TooLarge);
        };
        *this.remaining = remaining;
        if this.inner.is_end_stream() {
            this.progress.finish(None);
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
