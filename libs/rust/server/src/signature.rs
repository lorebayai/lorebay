use std::fmt::{self, Debug, Formatter};
use std::num::ParseIntError;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING};
use axum::http::{HeaderMap, HeaderValue, Version};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use futures_util::future::poll_fn;
use http_body::Body as HttpBody;
use lorebay_http::{
    ProblemResponse, RequestLimits, RouteLimits, malformed, missing_content_type,
    payload_too_large, request_timeout, server_timeout, unsupported_media_type,
};
use lorebay_problem::Problem;
use tokio::time::{Instant, timeout, timeout_at};

use crate::{AppState, fallback};

/// Checks headers and the whole body; a refusal is the Host's own 401 problem, returned unchanged.
#[derive(Clone)]
pub struct SignatureCheck(Arc<Verifier>);

impl SignatureCheck {
    pub fn new(
        check: impl Fn(&HeaderMap, &[u8]) -> Result<(), Problem> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(check))
    }
}

impl Debug for SignatureCheck {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("SignatureCheck(..)")
    }
}

pub(crate) fn apply_signature(
    router: Router<AppState>,
    signature: SignatureCheck,
    limits: RouteLimits,
) -> Router<AppState> {
    router.layer(from_fn_with_state((signature, limits), verify))
}

pub(crate) fn apply_signed_limits(
    router: Router<AppState>,
    limits: RouteLimits,
) -> Router<AppState> {
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(limits, run_handler))
}

type Verifier = dyn Fn(&HeaderMap, &[u8]) -> Result<(), Problem> + Send + Sync;

#[derive(Clone, Debug)]
struct BodyMediaRequired;

async fn verify(
    State((signature, limits)): State<(SignatureCheck, RouteLimits)>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let declared = declared_length(request.headers());
    let media_required = declared
        .as_ref()
        .is_some_and(|length| !matches!(length, Ok(0)))
        || request.headers().contains_key(TRANSFER_ENCODING)
        || !request.body().is_end_stream();
    let held = limits.resolve(request.extensions());
    let version = request.version();
    let (parts, body) = request.into_parts();
    let mut body_read = false;
    let checked = async {
        let bytes = read_body(body, &held, started, declared).await?;
        body_read = true;
        (signature.0)(&parts.headers, &bytes)?;
        let mut request = Request::from_parts(parts, Body::from(bytes));
        if media_required {
            request.extensions_mut().insert(BodyMediaRequired);
        }
        Ok::<_, ProblemResponse>(request)
    }
    .await;
    match checked {
        Ok(request) => next.run(request).await,
        Err(problem) => {
            let mut response = problem.into_response();
            if !body_read && version < Version::HTTP_2 {
                response
                    .headers_mut()
                    .insert(CONNECTION, HeaderValue::from_static("close"));
            }
            response
        }
    }
}

async fn read_body(
    mut body: Body,
    limits: &RequestLimits,
    started: Instant,
    declared: Option<Result<usize, ParseIntError>>,
) -> Result<Vec<u8>, ProblemResponse> {
    if declared.is_some_and(|length| length.ok().is_none_or(|length| length > limits.body_limit)) {
        return Err(payload_too_large(limits.body_limit).into());
    }
    let mut bytes = Vec::new();
    if body.is_end_stream() {
        return Ok(bytes);
    }
    let whole_by = limits
        .body_whole
        .and_then(|limit| started.checked_add(limit));
    let mut idle_by = started.checked_add(limits.body_idle);
    loop {
        let read = poll_fn(|context| {
            if whole_by.is_some_and(|deadline| Instant::now() >= deadline) {
                return Poll::Ready(Err(request_timeout().into()));
            }
            Pin::new(&mut body)
                .poll_frame(context)
                .map(|frame| frame.transpose().map_err(|_| malformed().into()))
        });
        let frame = match whole_by.into_iter().chain(idle_by).min() {
            Some(deadline) => timeout_at(deadline, read)
                .await
                .map_err(|_| request_timeout())?,
            None => read.await,
        };
        let frame = match frame {
            Ok(frame) => frame,
            Err(problem) => return complete(Err(problem), whole_by),
        };
        let Some(frame) = frame else {
            return complete(Ok(bytes), whole_by);
        };
        if let Ok(chunk) = frame.into_data() {
            if chunk.len() > limits.body_limit.saturating_sub(bytes.len()) {
                return Err(payload_too_large(limits.body_limit).into());
            }
            bytes.extend_from_slice(&chunk);
            if !chunk.is_empty() {
                idle_by = Instant::now().checked_add(limits.body_idle);
            }
        }
        if body.is_end_stream() {
            return complete(Ok(bytes), whole_by);
        }
    }
}

fn complete(
    result: Result<Vec<u8>, ProblemResponse>,
    whole_by: Option<Instant>,
) -> Result<Vec<u8>, ProblemResponse> {
    if whole_by.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(request_timeout().into());
    }
    result
}

fn declared_length(headers: &HeaderMap) -> Option<Result<usize, ParseIntError>> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .map(str::parse::<usize>)
}

async fn run_handler(
    State(limits): State<RouteLimits>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    if request
        .extensions_mut()
        .remove::<BodyMediaRequired>()
        .is_some()
        && let Err(problem) = check_media(request.headers(), &limits)
    {
        return problem.into_response();
    }
    let held = limits.resolve(request.extensions());
    timeout(
        held.timeout.saturating_sub(started.elapsed()),
        next.run(request),
    )
    .await
    .unwrap_or_else(|_| ProblemResponse::from(server_timeout()).into_response())
}

fn check_media(headers: &HeaderMap, limits: &RouteLimits) -> Result<(), ProblemResponse> {
    let essence = headers
        .get(CONTENT_TYPE)
        .map(|value| {
            String::from_utf8_lossy(value.as_bytes())
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|essence| !essence.is_empty())
        .ok_or_else(missing_content_type)?;
    if limits
        .media_types
        .iter()
        .any(|configured| configured.eq_ignore_ascii_case(&essence))
    {
        return Ok(());
    }
    Err(unsupported_media_type(&essence).into())
}
