use std::error::Error as StdError;
use std::sync::PoisonError;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{FromRequestParts, MatchedPath, Path, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use axum::http::request::Parts;
use axum::http::response::Parts as ResponseParts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use http_body::Body as _;
use lorebay_auth::{AGENT_HEADER, NamedAgentError, session_start_response, space_context_response};
use lorebay_core::{
    AgentMembershipError, CallTarget, Caller, CallerError, DeliveryAgentSource, DeliveryCaller,
    DeliveryError, DeliveryMode, DeliveryRequest, KnowledgeError, PersonRequestError,
    SessionDelivery, SpaceAccessError, SpaceError, TargetKind, TaskAccessError, TaskError,
    TenantError, claim_words_removed_notices, deliver_session,
};
use lorebay_http::{
    NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse, internal_problem, record_server_error,
    server_internal,
};
use lorebay_messages::message;
use lorebay_problem::Problem;
use lorebay_web_api::WebApiState;
use serde_json::{Map, Value, json};
use url::form_urlencoded;

use crate::agent_tools::agent_only;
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
    if is_skipped_notice_path(&template) {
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

/// Returns whether a matched route template skips session and context delivery itself.
pub(crate) fn is_skipped_delivery_path(path: &str) -> bool {
    path.ends_with("/session-start")
        || path.ends_with("/spaces/{space}/join")
        || path == "/v1/namespaces/{namespace}/join"
        || path.ends_with("/feed")
        || is_skipped_notice_path(path)
}

/// Returns whether a matched route template never attaches HTTP delivery notices.
pub(crate) fn is_skipped_notice_path(path: &str) -> bool {
    path.ends_with("/sign-ins/current/renewal-token")
        || path.ends_with("/sign-ins/current/claim-renewals")
        || path.ends_with("/me/cli-steps")
        || path.ends_with("/me/cli-steps/{id}")
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum DeliveryRoute {
    Arrivals,
    CheckSessionStart,
    NoticeOnly,
    Ordinary,
    SessionStart,
}

struct DeliveryMeta {
    explicit_agent: Option<String>,
    names_agent: bool,
    route: DeliveryRoute,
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
        let is_session_start = template.ends_with("/session-start");
        let route = if is_arrivals {
            DeliveryRoute::Arrivals
        } else if is_session_start {
            if query_param(parts.uri.query(), "check").as_deref() == Some("true") {
                DeliveryRoute::CheckSessionStart
            } else {
                DeliveryRoute::SessionStart
            }
        } else if is_skipped_delivery_path(template) {
            DeliveryRoute::NoticeOnly
        } else {
            DeliveryRoute::Ordinary
        };
        let explicit_agent = if is_arrivals || is_session_start {
            param(params, "agent").or_else(|| query_param(parts.uri.query(), "agent_id"))
        } else {
            None
        };
        let session_id = if is_arrivals || is_session_start {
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
            names_agent: parts.headers.contains_key(AGENT_HEADER),
            route,
            session_id,
            target,
        }
    }

    fn is_arrivals(&self) -> bool {
        self.route == DeliveryRoute::Arrivals
    }

    fn is_session_start(&self) -> bool {
        matches!(
            self.route,
            DeliveryRoute::CheckSessionStart | DeliveryRoute::SessionStart
        )
    }

    fn skips_session_delivery(&self) -> bool {
        matches!(
            self.route,
            DeliveryRoute::CheckSessionStart
                | DeliveryRoute::NoticeOnly
                | DeliveryRoute::SessionStart
        )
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
    if response.extensions().get::<Box<Problem>>().is_some() {
        return attach_refusal_notice(state, &caller, &meta, response).await;
    }
    let Some(exact_len) = is_eligible_response(&response) else {
        return response;
    };
    let (parts, body) = response.into_parts();
    let limit = usize::try_from(exact_len).unwrap_or(usize::MAX);
    let bytes = match to_bytes(body, limit).await {
        Ok(bytes) => bytes,
        Err(error) => {
            record_server_error("session delivery response buffering", error);
            return problem_response(server_internal(), None);
        }
    };
    if bytes.is_empty() {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let Ok(Value::Object(mut object)) = serde_json::from_slice::<Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    let (resolved_caller, mut changed) =
        if meta.skips_session_delivery() || should_skip_object(&object) {
            (None, false)
        } else {
            match run_session_delivery(state, caller.clone(), &meta, &mut object).await {
                Ok(outcome) => outcome,
                Err(response) => return attach_refusal_notice(state, &caller, &meta, response).await,
            }
        };
    if !meta.is_session_start()
        && let Some(notice_caller) =
            resolve_notice_caller(state, resolved_caller.unwrap_or(caller), &meta).await
        && attach_object_notice(state, &notice_caller, &mut object).await
    {
        changed = true;
    }
    finalize_delivery_response(parts, bytes, object, changed)
}

async fn run_session_delivery(
    state: &AppState,
    caller: Caller,
    meta: &DeliveryMeta,
    object: &mut Map<String, Value>,
) -> Result<(Option<Caller>, bool), Response> {
    let (caller, request) = match select_delivery_request(state, caller, meta).await {
        Ok(Some(pair)) => pair,
        Ok(None) => return Ok((None, false)),
        Err(response) => return Err(response),
    };
    let delivered =
        match deliver_session(state.library(), &caller, meta.target.as_ref(), request).await {
            Ok(Some(delivered)) => delivered,
            Ok(None) => return Ok((Some(caller), false)),
            Err(error) => return Err(problem_response(map_delivery_error(error), None)),
        };
    insert_delivery_fields(object, delivered)
        .map_err(|problem| problem_response(*problem, None))?;
    Ok((Some(caller), true))
}

fn finalize_delivery_response(
    mut parts: ResponseParts,
    bytes: Bytes,
    object: Map<String, Value>,
    changed: bool,
) -> Response {
    if !changed {
        if object.contains_key("session_start") {
            set_delivery_headers(&mut parts.headers, bytes.len());
        }
        return Response::from_parts(parts, Body::from(bytes));
    }
    match serde_json::to_vec(&object) {
        Ok(encoded) => {
            set_delivery_headers(&mut parts.headers, encoded.len());
            Response::from_parts(parts, Body::from(encoded))
        }
        Err(error) => problem_response(
            map_internal_error(&error, "session delivery response serialization"),
            None,
        ),
    }
}

async fn attach_refusal_notice(
    state: &AppState,
    caller: &Caller,
    meta: &DeliveryMeta,
    mut response: Response,
) -> Response {
    if meta.route == DeliveryRoute::CheckSessionStart {
        return response;
    }
    let Some(problem) = response.extensions().get::<Box<Problem>>() else {
        return response;
    };
    if !is_eligible_refusal_problem(problem) {
        return response;
    }
    let Some(notice_caller) = resolve_notice_caller(state, caller.clone(), meta).await else {
        return response;
    };
    let claimed = match claim_words_removed_notices(state.library(), &notice_caller).await {
        Ok(Some(claimed)) if !claimed.is_empty() => claimed,
        Ok(_) => return response,
        Err(error) => {
            record_server_error("HTTP refusal notice claim", error);
            return response;
        }
    };
    let composed = match response.extensions_mut().remove::<ProblemNotice>() {
        Some(ProblemNotice(existing)) => {
            let existing = existing.english();
            if existing.is_empty() || existing == claimed || existing.contains(&claimed) {
                if existing.is_empty() {
                    claimed
                } else {
                    existing
                }
            } else {
                format!("{existing} {claimed}")
            }
        }
        None => claimed,
    };
    response
        .extensions_mut()
        .insert(ProblemNotice(agent_only(composed)));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    response
}

fn is_eligible_refusal_problem(problem: &Problem) -> bool {
    problem.code.status < 500
        && problem.code.status != StatusCode::UNAUTHORIZED.as_u16()
        && !matches!(problem.code.code, "request.timeout" | "server.timeout")
}

async fn resolve_notice_caller(
    state: &AppState,
    mut caller: Caller,
    meta: &DeliveryMeta,
) -> Option<Caller> {
    if meta.is_arrivals() || caller.agent.is_none() {
        caller = state
            .library()
            .select_agent(
                &caller,
                meta.explicit_agent.as_deref(),
                meta.session_id.as_deref(),
            )
            .await
            .ok()?;
    }
    caller.agent.as_ref()?;
    Some(caller)
}

async fn attach_object_notice(
    state: &AppState,
    caller: &Caller,
    object: &mut Map<String, Value>,
) -> bool {
    let claimed = match claim_words_removed_notices(state.library(), caller).await {
        Ok(Some(claimed)) if !claimed.is_empty() => claimed,
        Ok(_) => return false,
        Err(error) => {
            record_server_error("HTTP response notice claim", error);
            return false;
        }
    };
    let composed = match object.get("notice").and_then(Value::as_str) {
        Some(existing) if !existing.is_empty() => {
            if existing == claimed || existing.contains(&claimed) {
                existing.to_owned()
            } else {
                format!("{existing} {claimed}")
            }
        }
        _ => claimed,
    };
    object.insert("notice".to_owned(), json!(composed));
    true
}

async fn select_delivery_request(
    state: &AppState,
    mut caller: Caller,
    meta: &DeliveryMeta,
) -> Result<Option<(Caller, DeliveryRequest)>, Response> {
    if meta.is_arrivals() || caller.agent.is_none() {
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
        .selection(if meta.is_arrivals() || meta.names_agent {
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

fn insert_delivery_fields(
    object: &mut Map<String, Value>,
    delivery: SessionDelivery,
) -> Result<(), Box<Problem>> {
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
    Ok(())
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
            .insert(ProblemNotice(agent_only(notice)));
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
        KnowledgeError::NotFound => not_found_problem(),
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
    internal_problem(error, operation)
}

fn not_found_problem() -> Problem {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail(message!(messages, "server-not-found-generic"))
        .build()
}
