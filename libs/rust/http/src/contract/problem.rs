use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::OriginalUri;
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderValue, Method, StatusCode};
use lorebay_problem::{
    ErrorCode, ExitCodes, InvalidField, PROBLEM_JSON, Problem, ReservedProblemMember,
};
use lorebay_types::{
    CALLER_ACCOUNT_DELETED_CODE, CLI_SIGN_IN_ENDED_CODE, SESSION_ENDED_CODE,
    SESSION_FRESH_SIGN_IN_REQUIRED_CODE,
};
use typed_builder::TypedBuilder;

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
pub fn browser_only_detail(host: &str) -> String {
    format!("This runs only in a browser signed in to {host}.")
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

/// Selects whether documents carry CLI exit codes and which host server errors name.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProblemSettings {
    pub exit_codes: ExitCodes,
    pub host: String,
}

impl From<Problem> for ProblemResponse {
    fn from(problem: Problem) -> Self {
        Self(Box::new(problem))
    }
}

impl From<ReservedProblemMember> for ProblemResponse {
    fn from(error: ReservedProblemMember) -> Self {
        tracing::error!(%error, "reserved problem member rejected");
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
        .detail("Lorebay couldn't read this call.")
        .build()
}

/// Names the path and method of a call the route does not accept.
pub fn method_not_allowed(path: &str, method: &Method) -> Problem {
    Problem::builder()
        .code(VALIDATION_METHOD_NOT_ALLOWED)
        .detail(format!("{path} doesn't take {method}."))
        .build()
}

/// Reports the largest body the route accepts, given its limit in bytes.
pub fn payload_too_large(limit: usize) -> Problem {
    let size = byte_size(limit);
    Problem::builder()
        .code(VALIDATION_PAYLOAD_TOO_LARGE)
        .detail(format!(
            "This is larger than {size}, the most this call takes."
        ))
        .build()
}

/// Names the content type the route does not accept.
pub fn unsupported_media_type(content_type: &str) -> Problem {
    Problem::builder()
        .code(VALIDATION_UNSUPPORTED_MEDIA_TYPE)
        .detail(format!("This call doesn't take {content_type}."))
        .build()
}

/// Describes a call that took too long to arrive.
pub fn request_timeout() -> Problem {
    Problem::builder()
        .code(REQUEST_TIMEOUT)
        .detail("The call took too long to arrive. Try again.")
        .build()
}

/// Reports the open upload count and a one-second retry delay.
pub fn too_many_uploads(count: usize) -> Problem {
    Problem::builder()
        .code(REQUEST_TOO_MANY_UPLOADS)
        .detail(format!(
            "You have {count} uploads open. Try again once one ends."
        ))
        .retry_after(Some(SECOND))
        .build()
}

/// Carries the invalid values the caller can correct; a single one gives the problem its `detail`.
pub fn validation_failed(errors: Vec<InvalidField>) -> Problem {
    let detail = match errors.as_slice() {
        [error] => error.detail.clone(),
        _ => "Some values in this call aren't valid.".to_owned(),
    };
    Problem::builder()
        .code(VALIDATION_FAILED)
        .detail(detail)
        .errors(errors)
        .build()
}

/// Describes a server failure whose rendered detail names the host.
pub fn server_internal() -> Problem {
    Problem::builder().code(SERVER_INTERNAL).detail("").build()
}

/// Names the feature this server does not serve.
pub fn feature_unsupported(feature: &str) -> Problem {
    Problem::builder()
        .code(SERVER_FEATURE_UNSUPPORTED)
        .detail(format!(
            "This Lorebay server doesn't support {}.",
            feature.replace('_', "-")
        ))
        .build()
}

/// Describes a server timeout whose rendered detail names the host.
pub fn server_timeout() -> Problem {
    Problem::builder().code(SERVER_TIMEOUT).detail("").build()
}

/// Renders every `ProblemResponse` a route of `router` answers as a problem document.
pub fn apply_problems<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    settings: ProblemSettings,
) -> Router<S> {
    let settings = Arc::new(settings);
    router.layer(map_response(move |response| {
        ready(render_problem(response, &settings))
    }))
}

/// Optional trusted departure notice prepended once at final problem rendering.
#[derive(Clone, Debug)]
pub struct ProblemNotice(pub String);

/// Prepends `notice` once to `problem.detail` at final rendering.
pub fn prepend_problem_notice(problem: &mut Problem, notice: &str) {
    if !notice.is_empty() && problem.detail != notice && !problem.detail.starts_with(notice) {
        problem.detail = if problem.detail.is_empty() {
            notice.to_owned()
        } else {
            format!("{notice} {}", problem.detail)
        };
    }
}

/// Populates the host-specific detail sentence on server-failure problems.
pub fn fill_server_problem_detail(problem: &mut Problem, host: &str) {
    let code = problem.code.code;
    if code == SERVER_INTERNAL.code {
        problem.detail = format!("Something went wrong on {host}. Try again.");
    } else if code == SERVER_TIMEOUT.code {
        problem.detail = format!("{host} is busy. Try again in a moment.");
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

const KILOBYTE: usize = 1_000;
const MEGABYTE: usize = 1_000_000;
const MEBIBYTE: usize = 1_048_576;
const SECOND: Duration = Duration::from_secs(1);

fn problem_status(code: ErrorCode) -> Option<StatusCode> {
    StatusCode::from_u16(code.status)
        .ok()
        .filter(|status| status.is_client_error() || status.is_server_error())
}

fn render_problem(mut response: Response, settings: &ProblemSettings) -> Response {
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
    fill_server_problem_detail(&mut problem, &settings.host);
    if let Some(ProblemNotice(notice)) = notice {
        prepend_problem_notice(&mut problem, &notice);
    }

    *response.status_mut() = status;
    *response.body_mut() = Json(problem.document(exit_codes))
        .into_response()
        .into_body();
    let headers = response.headers_mut();
    headers.remove(CONTENT_LENGTH);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
    if let Some(delay) = problem
        .retry_after
        .or((status == StatusCode::SERVICE_UNAVAILABLE).then_some(SECOND))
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

fn byte_size(limit: usize) -> String {
    if limit > 0 && limit.is_multiple_of(MEBIBYTE) {
        return format!("{} MiB", limit / MEBIBYTE);
    }
    if limit > 0 && limit < MEGABYTE && limit.is_multiple_of(KILOBYTE) {
        return format!("{} KB", limit / KILOBYTE);
    }
    let digits = limit.to_string();
    let mut size = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            size.push(',');
        }
        size.push(digit);
    }
    size.push_str(" bytes");
    size
}
