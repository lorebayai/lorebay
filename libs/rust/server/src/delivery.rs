use std::error::Error as StdError;
use std::sync::PoisonError;

use axum::body::{Body, to_bytes};
use axum::extract::{FromRequestParts, MatchedPath, Path, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use http_body::Body as _;
use lorebay_auth::{AGENT_HEADER, NamedAgentError, session_start_response, space_context_response};
use lorebay_core::{
    AgentMembershipError, CallTarget, Caller, CallerError, DeliveryAgentSource, DeliveryCaller,
    DeliveryError, DeliveryMode, DeliveryRequest, KnowledgeError, PersonRequestError,
    RequestAudience, SessionDelivery, SpaceAccessError, SpaceError, TargetKind, TaskAccessError,
    TaskError, TenantError, deliver_session,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse, server_internal, server_timeout,
};
use lorebay_messages::message;
use lorebay_problem::Problem;
use lorebay_web_api::WebApiState;
use serde_json::{Map, Value};
use url::form_urlencoded;

use crate::{AppState, messages};

/// Attaches authorized `session_start` or `space_context` delivery to eligible agent JSON replies.
pub(crate) async fn attach_delivery(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::HEAD {
        return next.run(request).await;
    }
    let Some(template) = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned())
    else {
        return next.run(request).await;
    };
    if is_skipped_delivery_path(&template) {
        return next.run(request).await;
    }
    let (mut parts, body) = request.into_parts();
    let params = Path::<Vec<(String, String)>>::from_request_parts(&mut parts, &())
        .await
        .map(|Path(values)| values)
        .unwrap_or_default();
    let meta = DeliveryMeta::from_request(&template, &params, &parts);
    let slot = DeliveryCaller::default();
    parts.extensions.insert(slot.clone());
    let response = next.run(Request::from_parts(parts, body)).await;
    let Some(caller) = take_caller(&slot) else {
        return response;
    };
    maybe_attach_delivery(&state, caller, meta, response).await
}

/// Returns whether a matched route template handles or skips delivery itself.
pub(crate) fn is_skipped_delivery_path(path: &str) -> bool {
    path.ends_with("/session-start")
        || path.ends_with("/spaces/{space}/join")
        || path.ends_with("/sign-ins/current/renewal-token")
        || path.ends_with("/sign-ins/current/claim-renewals")
        || path.ends_with("/me/cli-steps")
        || path.ends_with("/me/cli-steps/{id}")
}

struct DeliveryMeta {
    explicit_agent: Option<String>,
    is_arrivals: bool,
    is_feed: bool,
    names_agent: bool,
    session_id: Option<String>,
    target: OwnedCallTarget,
}

enum OwnedCallTarget {
    None,
    Request(String),
    Space(String),
}

impl DeliveryMeta {
    fn from_request(template: &str, params: &[(String, String)], parts: &Parts) -> Self {
        let is_arrivals = template.ends_with("/agents/{agent}/arrivals");
        let is_feed = template.ends_with("/feed");
        let explicit_agent = if is_arrivals {
            param(params, "agent")
        } else {
            None
        };
        let session_id = if is_arrivals {
            query_param(parts.uri.query(), "session_id")
        } else {
            None
        };
        let target = if let Some(space) = param(params, "space") {
            OwnedCallTarget::Space(space)
        } else if template.contains("/namespaces/")
            && let Some(request_id) = param(params, "request")
        {
            OwnedCallTarget::Request(request_id)
        } else {
            OwnedCallTarget::None
        };
        Self {
            explicit_agent,
            is_arrivals,
            is_feed,
            names_agent: parts.headers.contains_key(AGENT_HEADER),
            session_id,
            target,
        }
    }
}

impl OwnedCallTarget {
    fn as_ref(&self) -> CallTarget<'_> {
        match self {
            Self::None => CallTarget::None,
            Self::Request(id) => CallTarget::Object(TargetKind::Request, id),
            Self::Space(space) => CallTarget::Space(space),
        }
    }
}

fn param(params: &[(String, String)], name: &str) -> Option<String> {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let query = query?;
    form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .last()
}

fn take_caller(slot: &DeliveryCaller) -> Option<Caller> {
    slot.0.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn is_eligible_response(response: &Response) -> Option<u64> {
    let status = response.status();
    if !status.is_success() || status == StatusCode::NO_CONTENT {
        return None;
    }
    let headers = response.headers();
    if !is_exact_json(headers) || headers.contains_key(CONTENT_DISPOSITION) {
        return None;
    }
    response.body().size_hint().exact().filter(|&len| len > 0)
}

fn is_exact_json(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all(CONTENT_TYPE).iter();
    let Some(value) = values.next() else {
        return false;
    };
    values.next().is_none()
        && value
            .to_str()
            .is_ok_and(|value| value.eq_ignore_ascii_case("application/json"))
}

fn is_private_repeat(object: &Map<String, Value>) -> bool {
    object.len() == 2
        && object.get("outcome").and_then(Value::as_str) == Some("done")
        && object.get("replayed").and_then(Value::as_bool) == Some(true)
}

fn should_skip_object(object: &Map<String, Value>) -> bool {
    // A session start already in the answer is for the space it names, not the namespace's.
    if object.is_empty() || is_private_repeat(object) || object.contains_key("session_start") {
        return true;
    }
    object.get("outcome").and_then(Value::as_str) == Some("waiting")
        || object
            .get("join")
            .is_some_and(|join| join.as_str() != Some("joined"))
        || object
            .get("agent_join")
            .is_some_and(|join| join.get("state").and_then(Value::as_str) != Some("active"))
}

async fn maybe_attach_delivery(
    state: &AppState,
    caller: Caller,
    meta: DeliveryMeta,
    response: Response,
) -> Response {
    let Some(exact_len) = is_eligible_response(&response) else {
        return response;
    };
    let (mut parts, body) = response.into_parts();
    let limit = usize::try_from(exact_len).unwrap_or(usize::MAX);
    let Ok(bytes) = to_bytes(body, limit).await else {
        tracing::error!("session delivery response buffering failed");
        return problem_response(server_internal(), None);
    };
    if bytes.is_empty() {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let Ok(Value::Object(mut object)) = serde_json::from_slice::<Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if should_skip_object(&object) {
        if object.contains_key("session_start") {
            set_delivery_headers(&mut parts.headers, bytes.len());
        }
        return Response::from_parts(parts, Body::from(bytes));
    }
    let (caller, request) = match select_delivery_request(state, caller, &meta).await {
        Ok(Some(pair)) => pair,
        Ok(None) => return Response::from_parts(parts, Body::from(bytes)),
        Err(response) => return response,
    };
    if meta.is_feed
        && !matches!(
            state.library().read_request_audience(&caller).await,
            Ok(RequestAudience::Direct)
        )
    {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let delivered =
        match deliver_session(state.library(), &caller, meta.target.as_ref(), request).await {
            Ok(Some(delivered)) => delivered,
            Ok(None) => return Response::from_parts(parts, Body::from(bytes)),
            Err(error) => return problem_response(map_delivery_error(error), None),
        };
    let encoded = match merge_delivery(&mut object, delivered) {
        Ok(encoded) => encoded,
        Err(problem) => return problem_response(*problem, None),
    };
    set_delivery_headers(&mut parts.headers, encoded.len());
    Response::from_parts(parts, Body::from(encoded))
}

async fn select_delivery_request(
    state: &AppState,
    mut caller: Caller,
    meta: &DeliveryMeta,
) -> Result<Option<(Caller, DeliveryRequest)>, Response> {
    if meta.is_arrivals || caller.agent.is_none() {
        caller = state
            .library()
            .select_agent(
                &caller,
                meta.explicit_agent.as_deref(),
                meta.session_id.as_deref(),
            )
            .await
            .map_err(selection_error_response)?;
    }
    let Some(agent_id) = caller.agent.as_ref().map(|agent| agent.id.clone()) else {
        return Ok(None);
    };
    let request = DeliveryRequest::builder()
        .mode(DeliveryMode::Ordinary)
        // A shared sign-in with no bound Session cannot reselect the agent the call named.
        .selection(if meta.is_arrivals || meta.names_agent {
            DeliveryAgentSource::Explicit(agent_id)
        } else {
            DeliveryAgentSource::Implicit
        })
        .session(caller.agent_session_key.clone())
        .build();
    Ok(Some((caller, request)))
}

fn set_delivery_headers(headers: &mut HeaderMap, content_length: usize) {
    headers.remove(CONTENT_LENGTH);
    headers.remove(ETAG);
    headers.remove(header::LAST_MODIFIED);
    if let Ok(length) = HeaderValue::try_from(content_length.to_string()) {
        headers.insert(CONTENT_LENGTH, length);
    }
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
}

fn merge_delivery(
    object: &mut Map<String, Value>,
    delivery: SessionDelivery,
) -> Result<Vec<u8>, Box<Problem>> {
    let (field, value) = match delivery {
        SessionDelivery::Context(context) => {
            let dto =
                space_context_response(*context).map_err(|error| Box::new(error.into_problem()))?;
            (
                "space_context",
                serde_json::to_value(dto).map_err(|error| {
                    Box::new(map_internal_error(&error, "space context serialization"))
                })?,
            )
        }
        SessionDelivery::Start(start) => {
            let dto =
                session_start_response(*start).map_err(|error| Box::new(error.into_problem()))?;
            (
                "session_start",
                serde_json::to_value(dto).map_err(|error| {
                    Box::new(map_internal_error(&error, "session start serialization"))
                })?,
            )
        }
    };
    object.insert(field.to_owned(), value);
    serde_json::to_vec(object).map_err(|error| {
        Box::new(map_internal_error(
            &error,
            "session delivery response serialization",
        ))
    })
}

fn selection_error_response(error: anyhow::Error) -> Response {
    match error.downcast::<CallerError>() {
        Ok(error) => problem_response(error.problem(), None),
        Err(error) => match error.downcast::<NamedAgentError>() {
            Ok(NamedAgentError::Departure { sentence, source }) => {
                problem_response(Problem::from(*source), Some(sentence))
            }
            Ok(error) => problem_response(Problem::from(error), None),
            Err(error) => {
                problem_response(map_internal_error(error.as_ref(), "agent selection"), None)
            }
        },
    }
}

fn problem_response(problem: Problem, notice: Option<String>) -> Response {
    let mut response = ProblemResponse::from(problem).into_response();
    if response.status() == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    if let Some(notice) = notice {
        response
            .extensions_mut()
            .insert(ProblemNotice(notice.into()));
    }
    response
}

fn map_delivery_error(error: DeliveryError) -> Problem {
    match error {
        DeliveryError::Caller(error) => error.problem(),
        DeliveryError::Database(error) => map_internal_error(&error, "session delivery"),
        DeliveryError::Internal(error) => map_internal_error(error.as_ref(), "session delivery"),
        DeliveryError::Knowledge(error) => map_knowledge_error(error),
        DeliveryError::Membership(error) => error.problem().unwrap_or_else(|| match error {
            AgentMembershipError::Space(error) => map_space_access_error(error),
            other => map_internal_error(&other, "session delivery"),
        }),
        DeliveryError::NotFound => not_found_problem(),
        DeliveryError::PersonalContext(error) => error
            .problem()
            .unwrap_or_else(|| map_internal_error(&error, "session delivery")),
        DeliveryError::Request(error) => map_request_error(error),
        DeliveryError::Space(error) => map_space_error(error),
        DeliveryError::SpaceAccess(error) => map_space_access_error(error),
        DeliveryError::Task(error) => map_task_error(error),
        DeliveryError::Tenant(error) => map_tenant_error(error),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_tenant_error(error: TenantError) -> Problem {
    match error {
        TenantError::Caller(error) => error.problem(),
        TenantError::NotFound => not_found_problem(),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_space_access_error(error: SpaceAccessError) -> Problem {
    error.problem().unwrap_or_else(|| match error {
        SpaceAccessError::Tenant(error) => map_tenant_error(error),
        other => map_internal_error(&other, "session delivery"),
    })
}

fn map_space_error(error: SpaceError) -> Problem {
    match error {
        SpaceError::Access(error) => map_space_access_error(error),
        SpaceError::Caller(error) => error.problem(),
        SpaceError::Tenant(error) => map_tenant_error(error),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_knowledge_error(error: KnowledgeError) -> Problem {
    match error {
        KnowledgeError::Access(error) => map_space_access_error(error),
        KnowledgeError::Caller(error) => error.problem(),
        KnowledgeError::NotFound | KnowledgeError::VersionNotFound => not_found_problem(),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_request_error(error: PersonRequestError) -> Problem {
    match error {
        PersonRequestError::Access(error) => map_space_access_error(error),
        PersonRequestError::Caller(error) => error.problem(),
        PersonRequestError::Knowledge(error) => map_knowledge_error(error),
        PersonRequestError::NotFound => not_found_problem(),
        PersonRequestError::Task(error) => map_task_access_error(error),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_task_access_error(error: TaskAccessError) -> Problem {
    match error {
        TaskAccessError::Space(error) => map_space_access_error(error),
        TaskAccessError::NotFound => not_found_problem(),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_task_error(error: TaskError) -> Problem {
    match error {
        TaskError::Access(error) => map_task_access_error(error),
        TaskError::NotFound => not_found_problem(),
        TaskError::Caller(error) => error.problem(),
        other => map_internal_error(&other, "session delivery"),
    }
}

fn map_internal_error(error: &(dyn StdError + 'static), operation: &'static str) -> Problem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal()
    }
}

fn not_found_problem() -> Problem {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail(message!(messages, "server-not-found-generic"))
        .build()
}
