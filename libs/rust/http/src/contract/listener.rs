use std::future::{Future, pending};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Error, Router};
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING};
use http_body::{Body as HttpBody, Frame};
use lorebay_problem::Problem;
use pin_project_lite::pin_project;
use tokio::sync::watch;
use tokio::time::{Instant, Sleep, sleep, sleep_until, timeout};
use typed_builder::TypedBuilder;

use super::{
    ProblemResponse, payload_too_large, request_timeout, server_timeout, unsupported_media_type,
};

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

/// Bounds the bodies, media types and run time of `router`'s routes. Apply before `apply_problems` to render refusals.
pub fn apply_limits<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    limits: RouteLimits,
) -> Router<S> {
    router
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(Arc::new(limits), limit_request))
}

async fn limit_request(
    State(limits): State<Arc<RouteLimits>>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    if let Err(problem) = check_body_headers(&request, &limits) {
        return refusal_response(problem);
    }
    if request.body().is_end_stream() {
        let remaining = limits.timeout.saturating_sub(started.elapsed());
        return match timeout(remaining, next.run(request)).await {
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
        response = next.run(Request::from_parts(parts, body)) => response,
        problem = deadline_problem(observer.clone(), whole_by, limits.timeout) => refusal_response(problem),
    };
    let refusal = observer.borrow().and_then(|end| end.refusal);
    refusal.map_or(response, |refusal| {
        refusal_response(refusal.problem(limits.body_limit))
    })
}

fn check_body_headers(request: &Request, limits: &RouteLimits) -> Result<(), Problem> {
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
            .ok_or_else(|| unsupported_media_type("a body without a Content-Type"))?;
        let essence = String::from_utf8_lossy(content_type.as_bytes());
        let essence = essence
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !limits.media_types.contains(&essence.as_str()) {
            return Err(unsupported_media_type(&essence));
        }
    }
    if declared.is_some_and(|length| length.ok().is_none_or(|length| length > limits.body_limit)) {
        return Err(payload_too_large(limits.body_limit));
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
        if this.progress.whole_elapsed(Instant::now())
            || this.idle_timer.as_mut().poll(context).is_ready()
        {
            return this.progress.fail(BodyRefusal::TimedOut);
        }

        let frame = ready!(Pin::new(&mut *this.inner).poll_frame(context));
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
        } else if let Some(deadline) = Instant::now().checked_add(*this.idle) {
            this.idle_timer.reset(deadline);
        }
        Poll::Ready(Some(Ok(frame)))
    }

    fn is_end_stream(&self) -> bool {
        self.progress.ended
    }
}
