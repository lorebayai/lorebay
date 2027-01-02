use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use lorebay_core as core_messages;
use lorebay_core::{
    ActorChannel, ApprovalValue, ApproveRequestOutcome, AskApproval, AskControlOperation,
    AskQuestion, AskQuestionOption, AskedRequest, CallTarget, Caller, DecidedRequest, HandOff,
    IfNoAnswer, NotMeRequestInput, OfferTask, PersonRequest, PersonRequestError,
    PersonRequestStatus, PersonRequestTarget, RequestAnswer, RequestApproval, RequestDecline,
    RequestRead, StoredReason, TargetKind, Write, WriteCall, WriteOperation, Written,
    YieldedSecret, answer_request, answer_request_in_namespace, approve_request,
    approve_request_in_namespace, ask_control_operation, ask_goal_sponsor, ask_question,
    ask_task_sponsor, check_archive_asker, control_wait, decline_request,
    decline_request_in_namespace, hand_off_request, offer_task, prepare_control_approval,
    present_person_request, read_person_request, read_person_request_by_id,
    read_person_request_in_namespace, read_space, reassign_request, record_step_up_opener,
    resent_approval_words, write_once_or_refuse,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome, present};
use lorebay_messages::{Message, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    WebApiState,
    extract::{ApiJson, ApiPath, NamespaceCaller},
    goals::{GoalPath, keyed_goal_path},
    idempotency::{keep_refusal, keyed_write, recorded_refusal_status, resolve_write_space},
    person_requests::{
        ApproveExit, ControlWaitingResponse, PersonRequestResponse, WaitingApprovalResponse,
        append_say, is_step_up_channel,
    },
    problems::ApiProblem,
    tasks::{TaskPath, resolve_task_write},
};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ActionPath {
    space: String,
    #[serde(default)]
    request: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceActionPath {
    request: String,
}

#[derive(Clone, Copy, Debug)]
enum ActionTarget<'a> {
    Namespace { request: &'a str },
    NamespaceAsk,
    Space { space: &'a str, request: &'a str },
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum ActionResponse {
    Full {
        outcome: WriteOutcome,
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        #[serde(skip_serializing_if = "Option::is_none")]
        say: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum ApproveActionResponse {
    Full {
        outcome: WriteOutcome,
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        #[serde(skip_serializing_if = "Option::is_none")]
        say: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
        /// Created token secret, returned once when approving a personal token creation.
        #[schema(value_type = Option<String>)]
        #[serde(skip_serializing_if = "Option::is_none")]
        secret: Option<Secret<String>>,
        /// Created personal token record, returned once alongside `secret`.
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<Value>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct QuestionBody {
    /// The person to ask. An agent may leave it out to ask its own person; a person must name one.
    #[schema(nullable = false)]
    to: Option<String>,
    question: String,
    #[schema(nullable = false)]
    options: Option<Vec<AskQuestionOption>>,
    why: Option<String>,
    meanwhile: Option<String>,
    if_no_answer: Option<IfNoAnswer>,
    task_id: Option<String>,
    #[schema(nullable = false)]
    wait: Option<bool>,
    check: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct HandOffRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    to: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AskSponsorBody {
    words: String,
    /// The sponsor and agent shown when the person started writing the question.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<SponsorSnapshot>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GoalSponsorBody {
    /// The ID of an agent pursuing the goal or holding a Working or Waiting task under it.
    agent: String,
    words: String,
}

impl GoalSponsorBody {
    async fn ask(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        space: &str,
        goal: &str,
    ) -> Result<AskedRequest, PersonRequestError> {
        ask_goal_sponsor(write, caller, space, goal, (&self.agent, self.words)).await
    }
}

impl AskSponsorBody {
    async fn ask(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        space: &str,
        task: &Secret<String>,
    ) -> Result<AskedRequest, PersonRequestError> {
        let expected = self.expected.map(|ids| (ids.person_id, ids.agent_id));
        ask_task_sponsor(write, caller, space, task, (self.words, expected)).await
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct SponsorSnapshot {
    #[schema(value_type = String, format = "uuid")]
    person_id: Uuid,
    #[schema(value_type = String, format = "uuid")]
    agent_id: Uuid,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ApprovalBody {
    /// The goal's ID or key; required when naming a gate.
    goal: Option<String>,
    /// The gate's stable ID or 1-based position in the goal's current terms.
    gate: Option<String>,
    /// Omit to ask the gate's person, or the agent's own person without a gate.
    #[schema(nullable = false)]
    to: Option<String>,
    action: String,
    #[schema(nullable = false)]
    values: Option<Vec<ApprovalValue>>,
    /// Optional space file (and version) the approval is about.
    #[schema(nullable = false)]
    file: Option<lorebay_core::AskApprovalFile>,
    meanwhile: Option<String>,
    task_id: Option<String>,
    check: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OperationBody {
    operation: String,
    #[schema(nullable = false)]
    arguments: Option<Map<String, Value>>,
}

/// The two forms `ask_approval` takes: a body with `operation` is the second.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
#[expect(dead_code, reason = "only names the request body's schema")]
enum AskApprovalBody {
    Action(ApprovalBody),
    Operation(OperationBody),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AnswerBody {
    option: Option<String>,
    text: Option<String>,
    version: Option<i64>,
    hold: Option<bool>,
    undo: Option<bool>,
    /// The person's own words, from their agent relaying their decision.
    quote: Option<String>,
    /// The ID of the caller's held pick this call was made against; absent for none.
    held: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ApproveBody {
    version: Option<i64>,
    /// The confirmation value of the preview that was read; a change is approved only with one.
    preview: Option<String>,
    /// The person's own words, from their agent relaying their decision.
    quote: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeclineBody {
    reason: Option<String>,
    version: Option<i64>,
    /// The person's own words, from their agent relaying their decision.
    quote: Option<String>,
    /// The ID of the caller's held pick this call was made against; absent for none.
    held: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct OfferBody {
    to: String,
    note: Option<String>,
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer", operation_id = "offer_task",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "The space's slug or ID"), ("task" = String, Path, description = "The task's key or ID")), request_body = OfferBody, responses(
        (status = 201, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; agent.declined; agent.disconnected; agent.join_waiting; agent.no_space; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.not_holder; task.claim_lapsed; task.state_invalid; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "agent.not_named; validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn offer<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<OfferBody>,
) -> Result<Response, ApiProblem> {
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let input = OfferTask::builder()
        .task_id(Secret::from(task_id))
        .to(body.to.clone())
        .note(body.note.clone())
        .build();
    let hash_body = serde_json::to_value(&body).map_err(anyhow::Error::from)?;
    let prepared = (Some(space), String::new(), Action::Offer(input));
    let route = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer";
    perform_prepared(
        state.library(),
        &caller,
        (prepared, ids),
        (WriteOperation::AskQuestion, "POST", route, key),
        &hash_body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor", operation_id = "ask_sponsor",
    params(("namespace" = String, Path), ("space" = String, Path), ("task" = String, Path, description = "Task key or ID")),
    request_body = AskSponsorBody, responses(
        (status = 201, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    ))]
pub(crate) async fn ask_sponsor<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<AskSponsorBody>,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let (space, task, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let hash_body = serde_json::to_value(&body).map_err(anyhow::Error::from)?;
    let action = Action::AskSponsor(Secret::from(task), body);
    let route = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor";
    perform_prepared(
        state.library(),
        &caller,
        ((Some(space), String::new(), action), ids),
        (WriteOperation::AskSponsor, "POST", route, key),
        &hash_body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor", operation_id = "ask_goal_sponsor",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path, description = "Goal key or ID")),
    request_body = GoalSponsorBody, responses(
        (status = 201, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    ))]
pub(crate) async fn goal_ask_sponsor<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<GoalSponsorBody>,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let (path, ids) = keyed_goal_path(&state, &caller, &path.space, &path.goal).await?;
    let hash_body = serde_json::to_value(&body).map_err(anyhow::Error::from)?;
    let action = Action::AskGoalSponsor(path.goal, body);
    let route = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor";
    perform_prepared(
        state.library(),
        &caller,
        ((Some(path.space), String::new(), action), ids),
        (WriteOperation::AskSponsor, "POST", route, key),
        &hash_body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/ask", operation_id = "ask_question",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path)), request_body = QuestionBody, responses(
        (status = 409, description = "space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 201, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn ask<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: "",
            },
            key,
        ),
        (
            WriteOperation::AskQuestion,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/ask",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval", operation_id = "ask_approval",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path)), request_body = AskApprovalBody, responses(
        (status = 202, description = "Waiting: the control operation asked for happens only when the agent's person approves", body = ControlWaitingResponse),
        (status = 409, description = "space.archived; space.held; space.last_owner; goal.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 201, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "task.agent_only; caller.person_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn ask_approval<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: "",
            },
            key,
        ),
        (
            WriteOperation::AskApproval,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/ask-approval", operation_id = "ask_approval_in_namespace",
    params(("namespace" = String, Path)), request_body = Value,
    responses((status = 202, description = "The change waits for the person's approval")))]
pub(crate) async fn ask_approval_in_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (ActionTarget::NamespaceAsk, key),
        (
            WriteOperation::AskApproval,
            "/v1/namespaces/{namespace}/requests/ask-approval",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer", operation_id = "answer_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = AnswerBody, responses(
        (status = 200, body = ActionResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; caller.browser_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.held_changed; request.version_changed; request.words_removed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn answer<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::AnswerRequest,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/{request}/answer", operation_id = "answer_namespace_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("request" = String, Path)), request_body = AnswerBody, responses(
        (status = 200, body = ActionResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; caller.browser_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.held_changed; request.version_changed; request.words_removed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn answer_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Namespace {
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::AnswerRequest,
            "/v1/namespaces/{namespace}/requests/{request}/answer",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve", operation_id = "approve_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = ApproveBody, responses(
        (status = 200, description = "Decided; includes `secret` and `token` once when approving a personal token creation", body = ApproveActionResponse),
        (status = 202, description = "Waiting, with nothing recorded: only a click in the person's browser approves an Approval", body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed; session.fresh_sign_in_required", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.preview_changed; request.version_changed; space.held; space.last_owner", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn approve<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    (headers, key): (HeaderMap, Option<IdempotencyKey>),
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform_approve(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            &headers,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/{request}/approve", operation_id = "approve_namespace_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("request" = String, Path)), request_body = ApproveBody, responses(
        (status = 200, description = "Decided; includes `secret` and `token` once when approving a personal token creation", body = ApproveActionResponse),
        (status = 202, description = "Waiting, with nothing recorded: only a click in the person's browser approves an Approval", body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed; session.fresh_sign_in_required", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.preview_changed; request.version_changed; space.held; space.last_owner", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn approve_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceActionPath>,
    (headers, key): (HeaderMap, Option<IdempotencyKey>),
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform_approve(
        &state,
        &caller,
        (
            ActionTarget::Namespace {
                request: &path.request,
            },
            key,
        ),
        (
            &headers,
            "/v1/namespaces/{namespace}/requests/{request}/approve",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline", operation_id = "decline_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = DeclineBody, responses(
        (status = 200, body = ActionResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.held_changed; request.version_changed; request.words_removed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn decline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::DeclineRequest,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me", operation_id = "not_me_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = NotMeRequestInput, responses(
        (status = 200, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.browser_only; request.relay_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.held_changed; request.preview_changed; request.version_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn not_me<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::NotMeRequest,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/{request}/decline", operation_id = "decline_namespace_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("request" = String, Path)), request_body = DeclineBody, responses(
        (status = 200, body = ActionResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider; request.relay_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.already_stale; request.already_withdrawn; request.held_changed; request.version_changed; request.words_removed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn decline_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Namespace {
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::DeclineRequest,
            "/v1/namespaces/{namespace}/requests/{request}/decline",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off", operation_id = "hand_off_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = HandOffRequest, responses(
        (status = 200, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided; request.already_stale; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn hand_off<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::HandOffRequest,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/{request}/hand-off", operation_id = "hand_off_namespace_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("request" = String, Path)), request_body = HandOffRequest, responses(
        (status = 200, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.not_decider", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided; request.already_stale; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn hand_off_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Namespace {
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::HandOffRequest,
            "/v1/namespaces/{namespace}/requests/{request}/hand-off",
        ),
        body,
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign", operation_id = "reassign_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = HandOffRequest, responses(
        (status = 200, body = ActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided; request.already_stale; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn reassign<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ActionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<Value>,
) -> Result<Response, ApiProblem> {
    perform(
        &state,
        &caller,
        (
            ActionTarget::Space {
                space: &path.space,
                request: &path.request,
            },
            key,
        ),
        (
            WriteOperation::ReassignRequest,
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign",
        ),
        body,
    )
    .await
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer",
            post(offer::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor",
            post(ask_sponsor::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor",
            post(goal_ask_sponsor::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/ask",
            post(ask::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/ask-approval",
            post(ask_approval::<S>),
        )
        .route(
            "/namespaces/{namespace}/requests/ask-approval",
            post(ask_approval_in_namespace::<S>),
        )
        .merge(request_action_routes())
}

fn request_action_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/answer",
            post(answer::<S>),
        )
        .route(
            "/namespaces/{namespace}/requests/{request}/answer",
            post(answer_namespace::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/approve",
            post(approve::<S>),
        )
        .route(
            "/namespaces/{namespace}/requests/{request}/approve",
            post(approve_namespace::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/decline",
            post(decline::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me",
            post(not_me::<S>),
        )
        .route(
            "/namespaces/{namespace}/requests/{request}/decline",
            post(decline_namespace::<S>),
        )
        .merge(hand_off_routes::<S>())
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign",
            post(reassign::<S>),
        )
}

#[derive(Clone, Debug)]
enum Action {
    Answer(RequestAnswer),
    Approve(RequestApproval),
    Ask(AskQuestion),
    AskApproval(AskApproval),
    AskControl(AskControlOperation),
    AskGoalSponsor(String, GoalSponsorBody),
    AskSponsor(Secret<String>, AskSponsorBody),
    Decline(RequestDecline),
    HandOff(HandOff),
    NotMe(NotMeRequestInput),
    Offer(OfferTask),
    Reassign(HandOff),
}

impl Action {
    fn parse(operation: WriteOperation, body: Value) -> Result<Self, ApiProblem> {
        #[expect(
            clippy::disallowed_methods,
            reason = "JSON field and Rust type names are for client authors"
        )]
        let error = |error: serde_json::Error| {
            ApiProblem::invalid("body", "invalid", Message::verbatim(error.to_string()))
        };
        Ok(match operation {
            WriteOperation::NotMeRequest => {
                Self::NotMe(serde_json::from_value(body).map_err(error)?)
            }
            WriteOperation::AskQuestion => Self::Ask(serde_json::from_value(body).map_err(error)?),
            WriteOperation::AskApproval if body.get("operation").is_some_and(|v| !v.is_null()) => {
                Self::AskControl(serde_json::from_value(body).map_err(error)?)
            }
            WriteOperation::AskApproval => {
                Self::AskApproval(serde_json::from_value(body).map_err(error)?)
            }
            WriteOperation::AnswerRequest => {
                Self::Answer(serde_json::from_value(body).map_err(error)?)
            }
            WriteOperation::ApproveRequest => {
                Self::Approve(serde_json::from_value(body).map_err(error)?)
            }
            WriteOperation::HandOffRequest | WriteOperation::ReassignRequest => {
                let body: HandOffRequest = serde_json::from_value(body).map_err(error)?;
                let input = HandOff {
                    to: body.to.unwrap_or_default(),
                    reason: body.reason.unwrap_or_default(),
                };
                if operation == WriteOperation::HandOffRequest {
                    Self::HandOff(input)
                } else {
                    Self::Reassign(input)
                }
            }
            _ => Self::Decline(serde_json::from_value(body).map_err(error)?),
        })
    }

    fn validate(&self, caller: &Caller) -> Result<(), ApiProblem> {
        let version = match self {
            Self::Answer(input) => {
                input.validate(caller)?;
                return Ok(());
            }
            Self::Approve(input) => input.version,
            Self::Decline(input) => input.version,
            Self::Ask(_)
            | Self::AskApproval(_)
            | Self::AskControl(_)
            | Self::AskGoalSponsor(..)
            | Self::AskSponsor(..)
            | Self::HandOff(_)
            | Self::NotMe(_)
            | Self::Offer(_)
            | Self::Reassign(_) => None,
        };
        if version.is_some_and(|version| version < 1) {
            return Err(ApiProblem::invalid(
                "version",
                "invalid",
                message!(core_messages, "core-validation-failed-positive-version"),
            ));
        }
        Ok(())
    }

    async fn write(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        space: Option<&str>,
        request: &str,
    ) -> Result<(ActionResult, Option<Uuid>), ApproveExit> {
        let decided = match (self, space) {
            (Self::NotMe(input), Some(space)) => lorebay_core::not_me_request(
                write,
                caller,
                PersonRequestTarget::Space { space, request },
                input,
            )
            .await
            .map_err(ApiProblem::from)
            .map_err(ApproveExit::Problem)?,
            (Self::Ask(input), Some(space)) => {
                return asked(ask_question(write, caller, space, input).await);
            }
            (Self::AskSponsor(task, body), Some(space)) => {
                return asked(body.ask(write, caller, space, &task).await);
            }
            (Self::AskGoalSponsor(goal, body), Some(space)) => {
                return asked(body.ask(write, caller, space, &goal).await);
            }
            (Self::AskApproval(input), Some(space)) => {
                return asked(lorebay_core::ask_approval(write, caller, space, input).await);
            }
            (Self::AskControl(input), space) => {
                return asked(ask_control_operation(write, caller, space, input).await);
            }
            (Self::Answer(input), Some(space)) => {
                decided_exit(answer_request(write, caller, space, request, input).await)?
            }
            (Self::Answer(input), None) => {
                decided_exit(answer_request_in_namespace(write, caller, request, input).await)?
            }
            (Self::Approve(input), space) => {
                approve_outcome(write, caller, space, request, input).await?
            }
            (Self::Decline(input), Some(space)) => {
                decided_exit(decline_request(write, caller, space, request, input).await)?
            }
            (Self::Decline(input), None) => {
                decided_exit(decline_request_in_namespace(write, caller, request, input).await)?
            }
            (Self::HandOff(input), space) => decided_exit(
                hand_off_request(write, caller, request_target(space, request), input).await,
            )?,
            (Self::Reassign(input), Some(space)) => {
                decided_exit(reassign_request(write, caller, space, request, input).await)?
            }
            (Self::Offer(input), Some(space)) => {
                return asked(offer_task(write, caller, space, input).await);
            }
            (_, None) => return Err(ApproveExit::Problem(ApiProblem::not_found())),
        };
        Ok(decided_action(decided))
    }
}

fn hand_off_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off",
            post(hand_off::<S>),
        )
        .route(
            "/namespaces/{namespace}/requests/{request}/hand-off",
            post(hand_off_namespace::<S>),
        )
}

fn request_target<'a>(space: Option<&'a str>, request: &'a str) -> PersonRequestTarget<'a> {
    match space {
        Some(space) => PersonRequestTarget::Space { space, request },
        None => PersonRequestTarget::Id(request),
    }
}

fn decided_action(decided: DecidedRequest) -> (ActionResult, Option<Uuid>) {
    let DecidedRequest {
        request,
        removed,
        erasure_entry_id,
        yielded,
    } = decided;
    ((request, (None, None), removed, yielded), erasure_entry_id)
}

fn decided_exit(
    result: Result<DecidedRequest, PersonRequestError>,
) -> Result<DecidedRequest, ApproveExit> {
    result.map_err(|error| match error {
        // The refusal leaves with nothing recorded, and reads as waiting for the browser click.
        PersonRequestError::NeedsClick(wait) => ApproveExit::Waiting(wait),
        error => ApproveExit::Problem(error.into()),
    })
}

fn asked(
    result: Result<AskedRequest, PersonRequestError>,
) -> Result<(ActionResult, Option<Uuid>), ApproveExit> {
    let asked = result
        .map_err(ApiProblem::from)
        .map_err(ApproveExit::Problem)?;
    Ok((
        (
            asked.request,
            (asked.say, asked.address),
            asked.removed,
            None,
        ),
        None,
    ))
}

async fn approve_outcome(
    write: &mut Write<'_>,
    caller: &Caller,
    space: Option<&str>,
    request: &str,
    input: RequestApproval,
) -> Result<DecidedRequest, ApproveExit> {
    let outcome = match space {
        Some(space) => approve_request(write, caller, space, request, input).await,
        None => approve_request_in_namespace(write, caller, request, input).await,
    }
    .map_err(|error| match error {
        // The refusal leaves with nothing recorded, and reads as the caller's approval waiting.
        PersonRequestError::NeedsClick(wait) => ApproveExit::Waiting(wait),
        error => ApproveExit::Problem(error.into()),
    })?;
    match outcome {
        // The write commits; `finish_action` answers the refusal after it.
        ApproveRequestOutcome::Done(decided) | ApproveRequestOutcome::Withdrawn(decided) => {
            Ok(*decided)
        }
        ApproveRequestOutcome::Waiting(wait) => Err(ApproveExit::Waiting(Box::new(wait))),
    }
}

/// An agent's call of a person's own route asks for that change in place of making it.
pub async fn ask_for_change(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    (method, space, key, route): (&str, Option<&str>, Option<IdempotencyKey>, &str),
    extra_ids: Vec<Uuid>,
    (operation, arguments): (&str, Value),
) -> Result<Response, lorebay_http::ProblemResponse> {
    let target = space.map_or(ActionTarget::NamespaceAsk, |space| ActionTarget::Space {
        space,
        request: "",
    });
    perform_with_route(
        library,
        caller,
        (target, key),
        (WriteOperation::AskApproval, method, route, extra_ids),
        json!({"operation": operation, "arguments": arguments}),
    )
    .await
    .map_err(ApiProblem::into_response_inner)
}

/// An ask's sentence and the request's web address.
type AskWords = (Option<String>, Option<String>);

type ActionResult = (PersonRequest, AskWords, Vec<String>, Option<YieldedSecret>);
type ActionWriteResult = Result<lorebay_core::Written<ActionResult>, ApproveExit>;

async fn perform_approve<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (ActionTarget<'_>, Option<IdempotencyKey>),
    (headers, route): (&HeaderMap, &str),
    body: Value,
) -> Result<Response, ApiProblem> {
    let library = state.library();
    let (space, request, mut action) =
        prepare_action(library, caller, path, WriteOperation::ApproveRequest, &body).await?;
    if let Action::Approve(input) = &mut action {
        input.from_step_up_page =
            caller.channel == Some(ActorChannel::Web) && is_step_up_channel(headers);
    }
    let ids = action_ids(space.as_deref(), &request, Vec::new())?;
    perform_prepared(
        library,
        caller,
        ((space, request, action), ids),
        (WriteOperation::ApproveRequest, "POST", route, key),
        &body,
    )
    .await
}

async fn perform<S: WebApiState>(
    state: &S,
    caller: &Caller,
    target: (ActionTarget<'_>, Option<IdempotencyKey>),
    (operation, route): (WriteOperation, &str),
    body: Value,
) -> Result<Response, ApiProblem> {
    perform_with_route(
        state.library(),
        caller,
        target,
        (operation, "POST", route, Vec::new()),
        body,
    )
    .await
}

async fn perform_with_route(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    (path, key): (ActionTarget<'_>, Option<IdempotencyKey>),
    (operation, method, route, extra_ids): (WriteOperation, &str, &str, Vec<Uuid>),
    body: Value,
) -> Result<Response, ApiProblem> {
    let (space, request, action) = prepare_action(state, caller, path, operation, &body).await?;
    let ids = action_ids(space.as_deref(), &request, extra_ids)?;
    perform_prepared(
        state,
        caller,
        ((space, request, action), ids),
        (operation, method, route, key),
        &body,
    )
    .await
}

fn action_ids(
    space: Option<&str>,
    request: &str,
    extra_ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, ApiProblem> {
    let mut ids = Vec::new();
    if let Some(space) = space {
        ids.push(Uuid::parse_str(space).map_err(anyhow::Error::from)?);
    }
    if !request.is_empty() {
        ids.push(Uuid::parse_str(request).map_err(anyhow::Error::from)?);
    }
    ids.extend(extra_ids);
    Ok(ids)
}

async fn perform_prepared(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    ((space, request, action), ids): ((Option<String>, String, Action), Vec<Uuid>),
    (operation, method, route, key): (WriteOperation, &str, &str, Option<IdempotencyKey>),
    body: &Value,
) -> Result<Response, ApiProblem> {
    let asking = request.is_empty();
    let keyed = keyed_write(caller, key, (method, route, ids), Some(body))?;
    let call_target = match space.as_deref() {
        Some(space) => CallTarget::Space(space),
        None if asking => CallTarget::None,
        None => CallTarget::Object(TargetKind::Request, &request),
    };
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: call_target,
    };
    let status = action_status(&action, asking);
    if let Action::Approve(input) = &action {
        let target = match space.as_deref() {
            Some(space) => PersonRequestTarget::Space {
                space,
                request: &request,
            },
            None => PersonRequestTarget::Id(&request),
        };
        prepare_decision_approval(state, caller, target, keyed.as_ref(), input).await?;
    }
    let records_refusal = is_request_decision(operation) && !caller.is_agent();
    let written = Box::pin(write_once_or_refuse(
        state,
        call,
        |exit: &ApproveExit| match exit {
            ApproveExit::Problem(problem) if records_refusal => recorded_refusal_status(problem),
            _ => None,
        },
        async |write| {
            let (result, erasure_entry_id) = action
                .write(write, caller, space.as_deref(), &request)
                .await?;
            let outcome = action_outcome(operation, status, &result.0, erasure_entry_id)?;
            Ok::<_, ApproveExit>((result, outcome))
        },
    ))
    .await;
    if records_refusal && let Err(ApproveExit::Problem(problem)) = &written {
        keep_refusal(state, caller, keyed.as_ref(), problem).await;
    }
    finish_action(state, caller, (status, operation), written).await
}

fn action_status(action: &Action, asking: bool) -> StatusCode {
    match action {
        // A control operation changes nothing until its Approval, so the ask only waits.
        Action::AskControl(_) => StatusCode::ACCEPTED,
        _ if asking => StatusCode::CREATED,
        _ => StatusCode::OK,
    }
}

fn action_outcome(
    operation: WriteOperation,
    status: StatusCode,
    request: &PersonRequest,
    erasure_entry_id: Option<Uuid>,
) -> Result<RecordedOutcome, ApproveExit> {
    // An approval that only withdrew its request commits, and answers a conflict.
    let answered = if withdrawn_by(operation, request) {
        StatusCode::CONFLICT
    } else {
        status
    };
    let id = Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?;
    Ok(RecordedOutcome {
        status: answered.as_u16(),
        result_ids: vec![id],
        erasure_entry_id,
    })
}

async fn prepare_decision_approval(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    keyed: Option<&lorebay_http::KeyedWrite>,
    input: &RequestApproval,
) -> Result<(), ApiProblem> {
    if let Err(error) = prepare_control_approval(state, caller, target, keyed, input).await {
        let problem: ApiProblem = error.into();
        keep_refusal(state, caller, keyed, &problem).await;
        return Err(problem);
    }
    Ok(())
}

fn is_request_decision(operation: WriteOperation) -> bool {
    matches!(
        operation,
        WriteOperation::AnswerRequest
            | WriteOperation::ApproveRequest
            | WriteOperation::DeclineRequest
            | WriteOperation::NotMeRequest
    )
}

/// A withdrawn request refuses an approval, so only this one can have withdrawn it.
fn withdrawn_by(operation: WriteOperation, request: &PersonRequest) -> bool {
    operation == WriteOperation::ApproveRequest
        && request.details.status == PersonRequestStatus::Withdrawn
}

async fn finish_action(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    (status, operation): (StatusCode, WriteOperation),
    written: ActionWriteResult,
) -> Result<Response, ApiProblem> {
    let (request, (say, address), removed, yielded) = match written {
        Ok(Written::First((request, words, removed, yielded))) => {
            (RequestRead::Full(request), words, removed, yielded)
        }
        Ok(Written::Repeated(outcome)) => {
            let (request, say) =
                repeated_action(state, caller, (status, operation), outcome).await?;
            (request, (say, None), Vec::new(), None)
        }
        Err(ApproveExit::Waiting(wait)) => {
            return waiting_exit_response(state, caller, *wait).await;
        }
        Err(ApproveExit::Problem(problem)) => return Err(problem),
    };
    let request = match request {
        RequestRead::Full(request) => request,
        RequestRead::Waiting { say, address } => {
            let notice = if status == StatusCode::ACCEPTED {
                Json(ControlWaitingResponse::Notice {
                    outcome: WriteOutcome::Waiting,
                    say,
                    address,
                })
                .into_response()
            } else if operation == WriteOperation::ApproveRequest {
                Json(ApproveActionResponse::Notice {
                    outcome: WriteOutcome::Done,
                    say,
                    address,
                })
                .into_response()
            } else {
                Json(ActionResponse::Notice {
                    outcome: WriteOutcome::Done,
                    say,
                    address,
                })
                .into_response()
            };
            return Ok((status, notice).into_response());
        }
    };
    finish_full_action(
        state,
        caller,
        (status, operation),
        (request, (say, address), removed, yielded),
    )
    .await
}

async fn waiting_exit_response(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    wait: lorebay_core::StepUpWait,
) -> Result<Response, ApiProblem> {
    if wait.step_up_page
        && caller.channel == Some(ActorChannel::Cli)
        && wait.destination.is_some()
        && let Some(reference) = &wait.request_id
        && let Ok(request_id) = Uuid::parse_str(reference)
    {
        record_step_up_opener(state, caller, request_id, None, None).await?;
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(ControlWaitingResponse::Full(WaitingApprovalResponse::from(
            wait,
        ))),
    )
        .into_response())
}

async fn repeated_action(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    (status, operation): (StatusCode, WriteOperation),
    outcome: RecordedOutcome,
) -> Result<(RequestRead<PersonRequest>, Option<String>), ApiProblem> {
    let (request, _) =
        read_person_request_by_id(state, caller, &outcome.result_ids[0].to_string()).await?;
    if withdrawn_by(operation, &request) {
        return Ok((RequestRead::Full(request), None));
    }
    let request = present_person_request(state, caller, request).await?;
    let say = match &request {
        RequestRead::Full(request)
            if operation == WriteOperation::AskApproval && status == StatusCode::CREATED =>
        {
            resent_approval_words(state, caller, request).await?
        }
        _ => None,
    };
    Ok((request, say))
}

async fn finish_full_action(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    (status, operation): (StatusCode, WriteOperation),
    (request, (mut say, address), removed, yielded): (
        PersonRequest,
        AskWords,
        Vec<String>,
        Option<YieldedSecret>,
    ),
) -> Result<Response, ApiProblem> {
    say = append_say(
        say,
        lorebay_core::relay_copy_say(state, caller, operation, &request.details.id).await?,
    );
    if withdrawn_by(operation, &request) {
        let details = request.details;
        let catalogs = &state.settings().catalogs;
        let reason = match (details.reason_code, details.reason_values) {
            (Some(code), Some(Value::Object(values))) => catalogs.stored(&code, &values),
            _ => StoredReason::Words(details.reason.unwrap_or_default()).message(catalogs),
        };
        return Err(PersonRequestError::Withdrawn(reason).into());
    }
    if status == StatusCode::ACCEPTED {
        let wait = control_wait(state, caller, &request).await?;
        let waiting = WaitingApprovalResponse::raised(wait, request.try_into()?, removed);
        return Ok((status, Json(waiting)).into_response());
    }
    let request = Box::new(request.try_into()?);
    if operation == WriteOperation::ApproveRequest {
        let has_yielded = yielded.is_some();
        let (secret, token) = match yielded {
            Some(yielded) => (Some(yielded.secret), Some(yielded.token)),
            None => (None, None),
        };
        let body = ApproveActionResponse::Full {
            outcome: WriteOutcome::Done,
            request,
            say,
            address,
            removed,
            secret,
            token,
        };
        if has_yielded {
            let headers = [
                (header::CACHE_CONTROL, "no-store"),
                (header::PRAGMA, "no-cache"),
            ];
            return Ok((status, headers, Json(body)).into_response());
        }
        return Ok((status, Json(body)).into_response());
    }
    Ok((
        status,
        Json(ActionResponse::Full {
            outcome: WriteOutcome::Done,
            request,
            say,
            address,
            removed,
        }),
    )
        .into_response())
}

async fn prepare_action(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    target: ActionTarget<'_>,
    operation: WriteOperation,
    body: &Value,
) -> Result<(Option<String>, String, Action), ApiProblem> {
    // Core judges every other caller, since a person's own agent may decide for them.
    if operation == WriteOperation::AskApproval {
        caller.agent()?;
    }
    if matches!(target, ActionTarget::NamespaceAsk)
        && body.get("operation").is_none_or(Value::is_null)
    {
        return Err(ApiProblem::invalid(
            "operation",
            "required",
            message!(core_messages, "core-validation-failed-control-operation"),
        ));
    }
    let action = Action::parse(operation, body.clone())?;
    action.validate(caller)?;
    // Before the space is resolved, whose refusal would not say that only an Owner archives.
    if let (Action::AskControl(input), ActionTarget::Space { space, .. }) = (&action, &target)
        && input.operation == "archive_space"
    {
        check_archive_asker(state, caller, space).await?;
    }
    let asking = matches!(
        operation,
        WriteOperation::AskQuestion | WriteOperation::AskApproval
    );
    match target {
        ActionTarget::NamespaceAsk => {
            if !matches!(action, Action::AskControl(_)) {
                return Err(ApiProblem::invalid(
                    "operation",
                    "required",
                    message!(core_messages, "core-validation-failed-control-operation"),
                ));
            }
            Ok((None, String::new(), action))
        }
        ActionTarget::Space { space, request } => {
            let space = match &action {
                // Any member's agent hears that only a person asks this, so it needs no writer role.
                Action::AskControl(input) if input.is_person_only() => {
                    read_space(state, caller, space).await?.id
                }
                _ => resolve_write_space(state, caller, space, operation).await?,
            };
            let request = if asking {
                String::new()
            } else {
                read_person_request(state, caller, &space, request)
                    .await?
                    .details
                    .id
            };
            Ok((Some(space), request, action))
        }
        ActionTarget::Namespace { request } => {
            let resolved = read_person_request_in_namespace(state, caller, request).await?;
            let space = resolved.details.space.map(|space| space.id);
            Ok((space, resolved.details.id, action))
        }
    }
}
