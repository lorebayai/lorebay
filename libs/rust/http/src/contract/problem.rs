use std::mem;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{OriginalUri, Request, State};
use axum::middleware::{Next, from_fn_with_state, map_response};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use http::header::{ACCEPT_LANGUAGE, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use lorebay_messages::{Catalogs, Message, Value, message};
use lorebay_problem::{
    ErrorCode, ExitCodes, InvalidField, PROBLEM_JSON, Problem, ReservedProblemMember,
};
use lorebay_types::{
    CALLER_ACCOUNT_DELETED_CODE, CALLER_ACCOUNT_STOPPED_CODE, CLI_SIGN_IN_ENDED_CODE,
    SESSION_ENDED_CODE, SESSION_FRESH_SIGN_IN_REQUIRED_CODE,
};
use typed_builder::TypedBuilder;

use crate::{Config, HttpLimits, LargeBodies, RequestLanguage, messages, record_server_error};

/// The caller did not present a valid credential.
pub const AUTH_UNAUTHORIZED: ErrorCode = ErrorCode {
    code: "auth.unauthorized",
    status: 401,
    title: "Unauthorized",
    exit_code: 3,
};
/// The caller's account was deleted.
pub const CALLER_ACCOUNT_DELETED: ErrorCode = ErrorCode {
    code: CALLER_ACCOUNT_DELETED_CODE,
    status: 401,
    title: "Account deleted",
    exit_code: 3,
};
/// The caller's account was stopped.
pub const CALLER_ACCOUNT_STOPPED: ErrorCode = ErrorCode {
    code: CALLER_ACCOUNT_STOPPED_CODE,
    status: 401,
    title: "Account stopped",
    exit_code: 3,
};
/// The CLI sign-in ended.
pub const CLI_SIGN_IN_ENDED: ErrorCode = ErrorCode {
    code: CLI_SIGN_IN_ENDED_CODE,
    status: 401,
    title: "Sign-in ended",
    exit_code: 3,
};
/// The browser session ended.
pub const SESSION_ENDED: ErrorCode = ErrorCode {
    code: SESSION_ENDED_CODE,
    status: 401,
    title: "Sign-in ended",
    exit_code: 3,
};
/// The operation requires a qualifying fresh browser sign-in.
pub const SESSION_FRESH_SIGN_IN_REQUIRED: ErrorCode = ErrorCode {
    code: SESSION_FRESH_SIGN_IN_REQUIRED_CODE,
    status: 403,
    title: "Fresh sign-in required",
    exit_code: 5,
};
/// The request could not be read as a valid call.
pub const VALIDATION_MALFORMED: ErrorCode = ErrorCode {
    code: "validation.malformed",
    status: 400,
    title: "Malformed call",
    exit_code: 2,
};
/// The route does not accept the request method.
pub const VALIDATION_METHOD_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "validation.method_not_allowed",
    status: 405,
    title: "Method not allowed",
    exit_code: 2,
};
/// The body exceeds the route's limit.
pub const VALIDATION_PAYLOAD_TOO_LARGE: ErrorCode = ErrorCode {
    code: "validation.payload_too_large",
    status: 413,
    title: "Payload too large",
    exit_code: 2,
};
/// The route does not accept the request media type.
pub const VALIDATION_UNSUPPORTED_MEDIA_TYPE: ErrorCode = ErrorCode {
    code: "validation.unsupported_media_type",
    status: 415,
    title: "Unsupported media type",
    exit_code: 2,
};
/// The call was read but contains invalid values.
pub const VALIDATION_FAILED: ErrorCode = ErrorCode {
    code: "validation.failed",
    status: 422,
    title: "Validation failed",
    exit_code: 2,
};
/// This decision requires the browser channel.
pub const CALLER_BROWSER_ONLY: ErrorCode = ErrorCode {
    code: "caller.browser_only",
    status: 403,
    title: "Browser only",
    exit_code: 1,
};
/// Detail for a browser-only refusal on the host's public address.
pub fn browser_only_detail(host: &str) -> Message {
    let host = Value::Text(host.to_owned());
    message!(messages, "caller-browser-only", host = host)
}

/// The requested resource has no more specific not-found code.
pub const NOT_FOUND_GENERIC: ErrorCode = ErrorCode {
    code: "not_found.generic",
    status: 404,
    title: "Not found",
    exit_code: 4,
};
/// The server did not receive the call in time.
pub const REQUEST_TIMEOUT: ErrorCode = ErrorCode {
    code: "request.timeout",
    status: 408,
    title: "Request timeout",
    exit_code: 8,
};
/// The caller has too many uploads in progress.
pub const REQUEST_TOO_MANY_UPLOADS: ErrorCode = ErrorCode {
    code: "request.too_many_uploads",
    status: 429,
    title: "Too many uploads",
    exit_code: 8,
};
/// The server failed to answer the call.
pub const SERVER_INTERNAL: ErrorCode = ErrorCode {
    code: "server.internal",
    status: 500,
    title: "Internal error",
    exit_code: 8,
};
/// The server does not serve the requested surface.
pub const SERVER_FEATURE_UNSUPPORTED: ErrorCode = ErrorCode {
    code: "server.feature_unsupported",
    status: 501,
    title: "Feature unsupported",
    exit_code: 7,
};
/// The server could not finish the call in time.
pub const SERVER_TIMEOUT: ErrorCode = ErrorCode {
    code: "server.timeout",
    status: 503,
    title: "Server busy",
    exit_code: 8,
};

/// A handler's refusal; `apply_problems` renders its body.
#[derive(Debug)]
pub struct ProblemResponse(Box<Problem>);

impl ProblemResponse {
    /// Unwraps the inner problem document.
    pub fn into_problem(self) -> Problem {
        *self.0
    }

    /// Borrows the inner problem document.
    pub fn problem(&self) -> &Problem {
        &self.0
    }
}

/// Selects whether documents carry CLI exit codes, which host server errors name and the
/// languages that word them.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProblemSettings {
    pub exit_codes: ExitCodes,
    pub host: String,
    #[builder(default = Arc::new(Catalogs::new(&[&lorebay_problem::MESSAGES, &crate::MESSAGES])))]
    pub catalogs: Arc<Catalogs>,
    /// The `Accept-Language` entries read from a request.
    #[builder(default = Config::default().accept_language_entries())]
    pub accept_language_entries: usize,
    /// The numbers each request is answered under.
    #[builder(default = HttpLimits::default())]
    pub limits: HttpLimits,
    /// Shared accounting for request bodies across listeners.
    #[builder(default = None)]
    pub large_bodies: Option<LargeBodies>,
}

impl ProblemSettings {
    fn language(&self, headers: &HeaderMap) -> RequestLanguage {
        let accepted = headers
            .get_all(ACCEPT_LANGUAGE)
            .iter()
            .filter_map(|value| value.to_str().ok());
        let asked = self
            .catalogs
            .negotiate(accepted, self.accept_language_entries);
        RequestLanguage::builder().asked(asked).build()
    }
}

impl From<Problem> for ProblemResponse {
    fn from(problem: Problem) -> Self {
        Self(Box::new(problem))
    }
}

impl From<ReservedProblemMember> for ProblemResponse {
    fn from(error: ReservedProblemMember) -> Self {
        record_server_error("reserved problem member rejected", error);
        server_internal().into()
    }
}

impl IntoResponse for ProblemResponse {
    fn into_response(self) -> Response {
        let status = problem_status(self.0.code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = status.into_response();
        response.extensions_mut().insert(self.0);
        response
    }
}

/// Describes a call the server could not read.
pub fn malformed() -> Problem {
    Problem::builder()
        .code(VALIDATION_MALFORMED)
        .detail(message!(messages, "validation-malformed"))
        .build()
}

/// Names the path and method of a call the route does not accept.
pub fn method_not_allowed(path: &str, method: &Method) -> Problem {
    let path = Value::Text(path.to_owned());
    let method = Value::Text(method.to_string());
    Problem::builder()
        .code(VALIDATION_METHOD_NOT_ALLOWED)
        .detail(message!(
            messages,
            "validation-method-not-allowed",
            path = path,
            method = method
        ))
        .build()
}

/// Reports the largest body the route accepts, given its limit in bytes.
pub fn payload_too_large(limit: usize) -> Problem {
    let size = Value::Size(u64::try_from(limit).unwrap_or(u64::MAX));
    Problem::builder()
        .code(VALIDATION_PAYLOAD_TOO_LARGE)
        .detail(message!(
            messages,
            "validation-payload-too-large",
            size = size
        ))
        .build()
}

/// Names the content type the route does not accept.
pub fn unsupported_media_type(content_type: &str) -> Problem {
    let content_type = Value::Text(content_type.to_owned());
    media_type_refusal(message!(
        messages,
        "validation-unsupported-media-type",
        content_type = content_type
    ))
}

/// Refuses a body sent without a `Content-Type`.
pub fn missing_content_type() -> Problem {
    media_type_refusal(message!(
        messages,
        "validation-unsupported-media-type-missing"
    ))
}

/// Refuses a `Content-Type` that can't be named back.
pub fn unnamed_content_type() -> Problem {
    media_type_refusal(message!(
        messages,
        "validation-unsupported-media-type-unnamed"
    ))
}

/// Describes a call that took too long to arrive.
pub fn request_timeout() -> Problem {
    Problem::builder()
        .code(REQUEST_TIMEOUT)
        .detail(message!(messages, "request-timeout"))
        .build()
}

/// Reports the open upload count and the delay before another try.
pub fn too_many_uploads(count: usize, retry_after: Duration) -> Problem {
    let count = Value::Count(i64::try_from(count).unwrap_or(i64::MAX));
    Problem::builder()
        .code(REQUEST_TOO_MANY_UPLOADS)
        .detail(message!(
            messages,
            "request-too-many-uploads",
            count = count
        ))
        .retry_after(Some(retry_after))
        .build()
}

/// Carries the invalid values the caller can correct; a single one gives the problem its `detail`.
pub fn validation_failed(errors: Vec<InvalidField>) -> Problem {
    let detail = match errors.as_slice() {
        [error] => error.detail.clone(),
        _ => message!(messages, "validation-failed"),
    };
    Problem::builder()
        .code(VALIDATION_FAILED)
        .detail(detail)
        .errors(errors)
        .build()
}

/// Describes a server failure whose rendered detail names the host.
pub fn server_internal() -> Problem {
    Problem::builder()
        .code(SERVER_INTERNAL)
        .detail(Message::default())
        .build()
}

/// Names the feature this server does not serve.
pub fn feature_unsupported(feature: &str) -> Problem {
    let feature = Value::Text(feature.replace('_', "-"));
    Problem::builder()
        .code(SERVER_FEATURE_UNSUPPORTED)
        .detail(message!(
            messages,
            "server-feature-unsupported",
            feature = feature
        ))
        .build()
}

/// Describes a server timeout whose rendered detail names the host.
pub fn server_timeout() -> Problem {
    Problem::builder()
        .code(SERVER_TIMEOUT)
        .detail(Message::default())
        .build()
}

/// Renders every `ProblemResponse` a route of `router` answers as a problem document.
pub fn apply_problems<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    settings: ProblemSettings,
) -> Router<S> {
    router.layer(from_fn_with_state(Arc::new(settings), answer_problems))
}

/// Optional trusted departure notice prepended once at final problem rendering.
#[derive(Clone, Debug)]
pub struct ProblemNotice(pub Message);

/// Prepends `notice` once to `problem.detail` at final rendering.
pub fn prepend_problem_notice(problem: &mut Problem, notice: &Message) {
    let words = notice.english();
    let refused = problem.detail.english();
    if words.is_empty() || refused.starts_with(&words) {
        return;
    }
    problem.detail = if refused.is_empty() {
        notice.clone()
    } else {
        let notice = Value::Message(notice.clone());
        let detail = Value::Message(mem::take(&mut problem.detail));
        message!(
            messages,
            "notice-then-refusal",
            notice = notice,
            detail = detail
        )
    };
}

/// Populates the host-specific detail sentence on server-failure problems.
pub fn fill_server_problem_detail(problem: &mut Problem, host: &str) {
    let code = problem.code.code;
    let host = Value::Text(host.to_owned());
    if code == SERVER_INTERNAL.code {
        problem.detail = message!(messages, "server-internal", host = host);
    } else if code == SERVER_TIMEOUT.code {
        problem.detail = message!(messages, "server-timeout", host = host);
    }
}

/// Leaves `exit_code` out of every problem `router` answers, its 405s included; wrap it in `apply_problems`.
pub fn without_exit_codes<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router
        .method_not_allowed_fallback(method_not_allowed_problem)
        .layer(map_response(omit_exit_codes))
}

/// Marks `response` so `apply_problems` renders its problem without `exit_code`; use it with `map_response`.
pub async fn omit_exit_codes(mut response: Response) -> Response {
    response.extensions_mut().insert(ExitCodes::Omit);
    response
}

const SECOND: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
struct RenderedProblemCode(&'static str);

/// Returns the problem code attached to a rendered or unrendered problem response.
pub fn problem_code(response: &Response) -> Option<&'static str> {
    if let Some(problem) = response.extensions().get::<Box<Problem>>() {
        return Some(if problem_status(problem.code).is_some() {
            problem.code.code
        } else {
            server_internal().code.code
        });
    }
    response
        .extensions()
        .get::<RenderedProblemCode>()
        .map(|code| code.0)
}

fn problem_status(code: ErrorCode) -> Option<StatusCode> {
    StatusCode::from_u16(code.status)
        .ok()
        .filter(|status| status.is_client_error() || status.is_server_error())
}

fn media_type_refusal(detail: Message) -> Problem {
    Problem::builder()
        .code(VALIDATION_UNSUPPORTED_MEDIA_TYPE)
        .detail(detail)
        .build()
}

async fn answer_problems(
    State(settings): State<Arc<ProblemSettings>>,
    mut request: Request,
    next: Next,
) -> Response {
    // An outer layer may have chosen the language already.
    let language = request
        .extensions()
        .get::<RequestLanguage>()
        .copied()
        .unwrap_or_else(|| settings.language(request.headers()));
    request.extensions_mut().insert(language);
    request
        .extensions_mut()
        .get_or_insert_with(|| settings.limits);
    if let Some(large) = &settings.large_bodies {
        request.extensions_mut().insert(large.clone());
    }
    render_problem(next.run(request).await, &settings, language)
}

fn log_refusal(problem: &Problem) {
    let field_message_ids: Vec<&str> = problem
        .errors
        .iter()
        .filter_map(|error| error.detail.id())
        .collect();
    tracing::debug!(
        code = problem.code.code,
        message_id = problem.detail.id(),
        ?field_message_ids,
        "request refused"
    );
}

fn render_problem(
    mut response: Response,
    settings: &ProblemSettings,
    language: RequestLanguage,
) -> Response {
    let Some(problem) = response.extensions_mut().remove::<Box<Problem>>() else {
        return response;
    };
    let notice = response.extensions_mut().remove::<ProblemNotice>();
    let exit_codes = response
        .extensions_mut()
        .remove::<ExitCodes>()
        .unwrap_or(settings.exit_codes);
    let (status, mut problem) = match problem_status(problem.code) {
        Some(status) => (status, *problem),
        None => (StatusCode::INTERNAL_SERVER_ERROR, server_internal()),
    };
    response
        .extensions_mut()
        .insert(RenderedProblemCode(problem.code.code));
    fill_server_problem_detail(&mut problem, &settings.host);
    if let Some(ProblemNotice(notice)) = notice {
        prepend_problem_notice(&mut problem, &notice);
    }

    log_refusal(&problem);

    let document = problem.document_in(exit_codes, &settings.catalogs, &language.locale());
    *response.status_mut() = status;
    *response.body_mut() = Json(document).into_response().into_body();
    let headers = response.headers_mut();
    headers.remove(CONTENT_LENGTH);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
    language.apply(headers);
    let busy = settings.limits.retry_busy;
    if let Some(delay) = problem
        .retry_after
        .or((status == StatusCode::SERVICE_UNAVAILABLE).then_some(busy))
    {
        let seconds = delay.as_nanos().div_ceil(SECOND.as_nanos()).max(1);
        if let Ok(value) = HeaderValue::try_from(seconds.to_string()) {
            headers.insert(RETRY_AFTER, value);
        }
    }
    response
}

async fn method_not_allowed_problem(
    OriginalUri(uri): OriginalUri,
    method: Method,
) -> ProblemResponse {
    method_not_allowed(uri.path(), &method).into()
}
