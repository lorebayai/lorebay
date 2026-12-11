use std::collections::BTreeMap;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    KnowledgeChanges, KnowledgeProposal, KnowledgeTarget, NewKnowledgeEntry, PersonRequest,
    PersonRequestAction, PersonRequestContent, PersonRequestEntry, PersonRequestFilters,
    PersonRequestListItem, PersonRequestPerson, PersonRequestRejection, PersonRequestRevision,
    PersonRequestSource, PersonRequestStatus, RequestAssignment, RevisedPersonRequest,
    SubmittedPersonRequest, TaskTarget, WaitingRequestFilters, WaitingRequestOrder,
    WaitingRequestView, WaitingRequestsPage, approve_person_request, list_person_requests,
    list_waiting_requests, read_person_request, read_person_request_in_namespace,
    reject_person_request, revise_person_request, submit_person_requests,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::knowledge::{
    KNOWLEDGE_BODY_MAX_BYTES, method_refusal, present_nullable_string, present_string,
};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::tasks::TaskSpaceResponse;
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ProposalRequest {
    action: String,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    target_path: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    target_key: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    path: Option<String>,
    #[serde(default, deserialize_with = "present_nullable_string")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    content: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct SubmitRequest {
    proposals: Vec<ProposalRequest>,
    #[serde(default, deserialize_with = "present_secret")]
    #[schema(value_type = Option<String>, nullable = false)]
    task_id: Option<Secret<String>>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestPath {
    space: String,
    request: String,
}

/// A proposal UUID.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalPath {
    space: String,
    proposal: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListQuery {
    status: Option<String>,
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RejectRequest {
    reason: String,
    revision: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[schema(as = KnowledgeProposalDecisionRequest)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionRequest {
    revision: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviseRequest {
    proposal_id: String,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    path: Option<String>,
    #[serde(default, deserialize_with = "present_nullable_string")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    content: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiPersonRequestAction {
    Change,
    Create,
    Delete,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiPersonRequestStatus {
    Approved,
    Pending,
    Rejected,
    Resolved,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestEntryResponse {
    kind: String,
    id: String,
    key: String,
    path: String,
    title: String,
    #[schema(required = true)]
    version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestPersonResponse {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestAssignmentResponse {
    #[schema(required = true)]
    from: Option<RequestPersonResponse>,
    #[schema(required = true)]
    to: Option<RequestPersonResponse>,
    cause: String,
    at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalResponse {
    id: String,
    action: ApiPersonRequestAction,
    status: ApiPersonRequestStatus,
    target: PersonRequestEntryResponse,
    revision: i64,
    requested_by: String,
    #[schema(required = true)]
    requester_agent_name: Option<String>,
    #[schema(required = true)]
    reviser_agent_name: Option<String>,
    #[schema(required = true)]
    revised_by: Option<String>,
    #[schema(required = true)]
    revised_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outdated: Option<bool>,
    #[schema(required = true)]
    new_name: Option<String>,
    clear_name: bool,
    #[schema(required = true)]
    new_path: Option<String>,
    #[schema(required = true)]
    new_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new_content: Option<String>,
    #[schema(required = true)]
    base_version: Option<i64>,
    #[schema(required = true)]
    base_name: Option<String>,
    #[schema(required = true)]
    base_path: Option<String>,
    #[schema(required = true)]
    decided_by: Option<String>,
    #[schema(required = true)]
    decided_at: Option<ApiTime>,
    #[schema(required = true)]
    reject_reason: Option<String>,
    decisions: Vec<String>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestListItemResponse {
    kind: String,
    verb: String,
    space: TaskSpaceResponse,
    blocking: bool,
    #[schema(required = true)]
    agent_open_count: Option<i64>,
    #[schema(required = true)]
    task: Option<RequestTaskResponse>,
    id: String,
    key: String,
    status: ApiPersonRequestStatus,
    requested_by: String,
    #[schema(required = true)]
    requester_agent_name: Option<String>,
    #[schema(required = true)]
    waits_on: Option<RequestPersonResponse>,
    #[schema(required = true)]
    target: Option<PersonRequestEntryResponse>,
    proposals: Vec<KnowledgeProposalResponse>,
    assignments: Vec<RequestAssignmentResponse>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestResponse {
    #[serde(flatten)]
    details: PersonRequestListItemResponse,
    #[schema(required = true)]
    from_task_key: Option<String>,
    #[schema(required = true)]
    decided_by: Option<String>,
    #[schema(required = true)]
    decided_at: Option<ApiTime>,
}
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SubmittedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    proposal_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_title: Option<String>,
}
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SubmittedBatchResponse {
    requests: Vec<SubmittedResponse>,
}
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RevisedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    proposal_id: String,
    was_outdated: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestTaskResponse {
    task_id: String,
    key: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingQuery {
    view: Option<String>,
    space: Option<String>,
    kind: Option<String>,
    agent: Option<String>,
    order: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceRequestPath {
    request: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingVerbResponse {
    answer: u64,
    approve: u64,
    review: u64,
    decide: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingHeadResponse {
    total: u64,
    blocking: u64,
    #[schema(required = true)]
    oldest_asked_at: Option<ApiTime>,
    by_verb: WaitingVerbResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResolvedWaitingResponse {
    #[serde(flatten)]
    request: PersonRequestListItemResponse,
    decided_by: String,
    decided_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingResponse {
    server_time: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    head: Option<WaitingHeadResponse>,
    items: Vec<PersonRequestListItemResponse>,
    #[schema(required = true)]
    next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    also_decide: Option<Vec<PersonRequestListItemResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    also_decide_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    resolved: Option<Vec<ResolvedWaitingResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    counts: Option<BTreeMap<String, u64>>,
}

impl From<PersonRequestAction> for ApiPersonRequestAction {
    fn from(action: PersonRequestAction) -> Self {
        match action {
            PersonRequestAction::Change => Self::Change,
            PersonRequestAction::Create => Self::Create,
            PersonRequestAction::Delete => Self::Delete,
        }
    }
}

impl From<PersonRequestStatus> for ApiPersonRequestStatus {
    fn from(status: PersonRequestStatus) -> Self {
        match status {
            PersonRequestStatus::Approved => Self::Approved,
            PersonRequestStatus::Pending => Self::Pending,
            PersonRequestStatus::Rejected => Self::Rejected,
            PersonRequestStatus::Resolved => Self::Resolved,
        }
    }
}

impl From<PersonRequestEntry> for PersonRequestEntryResponse {
    fn from(entry: PersonRequestEntry) -> Self {
        Self {
            kind: entry.kind,
            id: entry.id,
            key: entry.key,
            path: entry.path,
            title: entry.title,
            version: entry.version,
        }
    }
}
impl From<PersonRequestPerson> for RequestPersonResponse {
    fn from(person: PersonRequestPerson) -> Self {
        Self {
            id: person.id,
            name: person.name,
        }
    }
}
impl TryFrom<RequestAssignment> for RequestAssignmentResponse {
    type Error = ApiProblem;
    fn try_from(assignment: RequestAssignment) -> Result<Self, Self::Error> {
        Ok(Self {
            from: assignment.from.map(Into::into),
            to: assignment.to.map(Into::into),
            cause: assignment.cause,
            at: api_time(assignment.at)?,
        })
    }
}
impl TryFrom<KnowledgeProposal> for KnowledgeProposalResponse {
    type Error = ApiProblem;
    fn try_from(proposal: KnowledgeProposal) -> Result<Self, Self::Error> {
        Ok(Self {
            id: proposal.id,
            action: proposal.action.into(),
            status: proposal.status.into(),
            target: proposal.target.into(),
            revision: proposal.revision,
            requested_by: proposal.requested_by,
            requester_agent_name: proposal.requester_agent_name,
            reviser_agent_name: proposal.reviser_agent_name,
            revised_by: proposal.revised_by,
            revised_at: optional_time(proposal.revised_at)?,
            outdated: proposal.outdated,
            new_name: proposal.new_name,
            clear_name: proposal.clear_name,
            new_path: proposal.new_path,
            new_summary: proposal.new_summary,
            new_content: proposal.new_content,
            base_version: proposal.base_version,
            base_name: proposal.base_name,
            base_path: proposal.base_path,
            decided_by: proposal.decided_by,
            decided_at: optional_time(proposal.decided_at)?,
            reject_reason: proposal.reject_reason,
            decisions: proposal.decisions,
            created_at: api_time(proposal.created_at)?,
        })
    }
}

impl TryFrom<ProposalRequest> for PersonRequestContent {
    type Error = ApiProblem;

    fn try_from(value: ProposalRequest) -> Result<Self, Self::Error> {
        Ok(match value.action.as_str() {
            "create" => {
                refuse_fields(&[
                    ("target_path", &value.target_path),
                    ("target_key", &value.target_key),
                ])?;
                Self::Create(NewKnowledgeEntry::new(
                    required("path", value.path)?,
                    value.name.flatten(),
                    required("summary", value.summary)?,
                    required("content", value.content)?,
                )?)
            }
            "change" => Self::Change(
                KnowledgeTarget::new(value.target_path, value.target_key)?,
                KnowledgeChanges::new(value.path, value.name.into(), value.summary, value.content)?,
            ),
            "delete" => {
                if value.name.is_some() {
                    return Err(ApiProblem::invalid(
                        "name",
                        "invalid",
                        "`name` is not accepted.",
                    ));
                }
                refuse_fields(&[
                    ("path", &value.path),
                    ("summary", &value.summary),
                    ("content", &value.content),
                ])?;
                Self::Delete(KnowledgeTarget::new(value.target_path, value.target_key)?)
            }
            _ => {
                return Err(ApiProblem::invalid(
                    "action",
                    "invalid",
                    "`action` must be one of `change`, `create`, `delete`.",
                ));
            }
        })
    }
}

impl TryFrom<ListQuery> for PersonRequestFilters {
    type Error = ApiProblem;

    fn try_from(query: ListQuery) -> Result<Self, Self::Error> {
        let status = query
            .status
            .as_deref()
            .map(|status| match status {
                "pending" => Ok(PersonRequestStatus::Pending),
                "resolved" => Ok(PersonRequestStatus::Resolved),
                _ => Err(()),
            })
            .transpose()
            .map_err(|_| {
                ApiProblem::invalid("status", "invalid", "Send `pending` or `resolved`.")
            })?;
        Ok(Self::new(status, query.keyword)?)
    }
}

impl TryFrom<PersonRequestListItem> for PersonRequestListItemResponse {
    type Error = ApiProblem;
    fn try_from(item: PersonRequestListItem) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: item.kind,
            verb: item.verb,
            space: item.space.into(),
            blocking: item.blocking,
            agent_open_count: item.agent_open_count,
            task: item.task.map(|task| RequestTaskResponse {
                task_id: task.task_id,
                key: task.key,
            }),
            id: item.id,
            key: item.key,
            status: item.status.into(),
            requested_by: item.requested_by,
            requester_agent_name: item.requester_agent_name,
            waits_on: item.waits_on.map(Into::into),
            target: item.target.map(Into::into),
            proposals: item
                .proposals
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            assignments: item
                .assignments
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            created_at: api_time(item.created_at)?,
        })
    }
}
impl TryFrom<PersonRequest> for PersonRequestResponse {
    type Error = ApiProblem;
    fn try_from(request: PersonRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            details: request.details.try_into()?,
            from_task_key: request.from_task_key,
            decided_by: request.decided_by,
            decided_at: optional_time(request.decided_at)?,
        })
    }
}
impl TryFrom<SubmittedPersonRequest> for SubmittedResponse {
    type Error = ApiProblem;
    fn try_from(submitted: SubmittedPersonRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            request: submitted.person_request.try_into()?,
            proposal_ids: submitted.proposal_ids,
            task_title: submitted.task_title,
        })
    }
}
impl TryFrom<RevisedPersonRequest> for RevisedResponse {
    type Error = ApiProblem;
    fn try_from(revised: RevisedPersonRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            request: revised.person_request.try_into()?,
            proposal_id: revised.proposal_id,
            was_outdated: revised.was_outdated,
        })
    }
}

impl TryFrom<WaitingQuery> for WaitingRequestFilters {
    type Error = ApiProblem;
    fn try_from(query: WaitingQuery) -> Result<Self, Self::Error> {
        let view = match query.view.as_deref().unwrap_or("waiting") {
            "waiting" => WaitingRequestView::Waiting,
            "also_decide" => WaitingRequestView::AlsoDecide,
            _ => {
                return Err(ApiProblem::invalid(
                    "view",
                    "invalid",
                    "Send `waiting` or `also_decide`.",
                ));
            }
        };
        let order = match query.order.as_deref().unwrap_or("due") {
            "due" => WaitingRequestOrder::Due,
            "oldest" => WaitingRequestOrder::Oldest,
            "space" => WaitingRequestOrder::Space,
            "kind" => WaitingRequestOrder::Kind,
            _ => {
                return Err(ApiProblem::invalid(
                    "order",
                    "invalid",
                    "Send `due`, `oldest`, `space` or `kind`.",
                ));
            }
        };
        Ok(Self {
            view,
            order,
            space: query.space,
            kind: query.kind,
            agent: query.agent,
        })
    }
}

impl TryFrom<WaitingRequestsPage> for WaitingResponse {
    type Error = ApiProblem;
    fn try_from(page: WaitingRequestsPage) -> Result<Self, Self::Error> {
        Ok(Self {
            server_time: api_time(page.server_time)?,
            head: page
                .head
                .map(|head| {
                    Ok::<_, ApiProblem>(WaitingHeadResponse {
                        total: head.total,
                        blocking: head.blocking,
                        oldest_asked_at: optional_time(head.oldest_asked_at)?,
                        by_verb: WaitingVerbResponse {
                            answer: head.by_verb.answer,
                            approve: head.by_verb.approve,
                            review: head.by_verb.review,
                            decide: head.by_verb.decide,
                        },
                    })
                })
                .transpose()?,
            items: page
                .items
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            next_cursor: page.next_cursor,
            also_decide: page
                .also_decide
                .map(|items| items.into_iter().map(TryInto::try_into).collect())
                .transpose()?,
            also_decide_count: page.also_decide_count,
            resolved: page
                .resolved
                .map(|items| {
                    items
                        .into_iter()
                        .map(|item| {
                            Ok::<_, ApiProblem>(ResolvedWaitingResponse {
                                request: item.request.try_into()?,
                                decided_by: item.decided_by,
                                decided_at: api_time(item.decided_at)?,
                            })
                        })
                        .collect::<Result<_, _>>()
                })
                .transpose()?,
            counts: page.counts,
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests",
    operation_id = "list_requests",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        ListQuery,
    ),
    responses(
        (status = 200, body = Page<PersonRequestListItemResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<Json<Page<PersonRequestListItemResponse>>, ApiProblem> {
    let filters = query.try_into()?;
    let page = list_person_requests(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
    operation_id = "get_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
    ),
    responses(
        (status = 200, body = PersonRequestResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
) -> Result<Json<PersonRequestResponse>, ApiProblem> {
    let request = read_person_request(state.library(), &caller, &path.space, &path.request).await?;
    Ok(Json(request.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
    operation_id = "propose_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = SubmitRequest,
    responses(
        (status = 201, body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "task.not_holder", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn submit<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<SubmitRequest, KNOWLEDGE_BODY_MAX_BYTES>,
) -> Result<(StatusCode, Json<SubmittedBatchResponse>), ApiProblem> {
    let task_id = request.task_id;
    let contents = request
        .proposals
        .into_iter()
        .map(PersonRequestContent::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let source = match &task_id {
        Some(task_id) => PersonRequestSource::Task(TaskTarget {
            path_space: Some(&path.space),
            task_id: task_id.expose(),
        }),
        None => PersonRequestSource::Space(&path.space),
    };
    let submitted = state
        .library()
        .run_write(async |write| submit_person_requests(write, &caller, source, contents).await)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(SubmittedBatchResponse {
            requests: submitted
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    operation_id = "revise_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
    ),
    request_body = ReviseRequest,
    responses(
        (status = 201, body = RevisedResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn revise<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(request): ApiJson<ReviseRequest, KNOWLEDGE_BODY_MAX_BYTES>,
) -> Result<(StatusCode, Json<RevisedResponse>), ApiProblem> {
    let changes = if request.path.is_none()
        && request.name.is_none()
        && request.summary.is_none()
        && request.content.is_none()
    {
        None
    } else {
        Some(KnowledgeChanges::new(
            request.path,
            request.name.into(),
            request.summary,
            request.content,
        )?)
    };
    let revised = state
        .library()
        .run_write(async |write| {
            revise_person_request(
                write,
                &caller,
                &path.space,
                &path.request,
                PersonRequestRevision {
                    proposal_id: request.proposal_id.clone(),
                    changes,
                },
            )
            .await
        })
        .await?;
    Ok((StatusCode::CREATED, Json(revised.try_into()?)))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
    operation_id = "approve_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    request_body = DecisionRequest,
    responses(
        (status = 200, body = PersonRequestResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.path_taken; knowledge.proposal_changed; knowledge.proposal_out_of_date; request.already_decided", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn approve<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    ApiJson(request): ApiJson<DecisionRequest>,
) -> Result<Json<PersonRequestResponse>, ApiProblem> {
    let approved = state
        .library()
        .run_write(async |write| {
            approve_person_request(
                write,
                &caller,
                &path.space,
                &path.proposal,
                request.revision,
            )
            .await
        })
        .await?;
    Ok(Json(approved.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
    operation_id = "decline_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    request_body = RejectRequest,
    responses(
        (status = 200, body = PersonRequestResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.proposal_changed; request.already_decided", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn decline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    ApiJson(request): ApiJson<RejectRequest>,
) -> Result<Json<PersonRequestResponse>, ApiProblem> {
    let rejection = PersonRequestRejection::new(request.reason, request.revision)?;
    let declined = state
        .library()
        .run_write(async |write| {
            reject_person_request(write, &caller, &path.space, &path.proposal, rejection).await
        })
        .await?;
    Ok(Json(declined.try_into()?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/requests",
    operation_id = "list_waiting_requests",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
        WaitingQuery,
    ),
    responses(
        (status = 200, body = WaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
    ApiQuery(query): ApiQuery<WaitingQuery>,
) -> Result<Json<WaitingResponse>, ApiProblem> {
    caller.person()?;
    let filters: WaitingRequestFilters = query.try_into()?;
    let zone = if filters.view == WaitingRequestView::Waiting {
        state
            .caller_time_zone(caller.person_id())
            .await
            .map_err(|error| ApiProblem::internal(error.as_ref()))?
    } else {
        None
    };
    let page = list_waiting_requests(
        state.library(),
        &caller,
        page_options(&page),
        filters,
        zone.as_deref(),
    )
    .await?;
    Ok(Json(page.try_into()?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/requests/{request}",
    operation_id = "get_namespace_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("request" = String, Path, description = "The request's key or ID"),
    ),
    responses(
        (status = 200, body = PersonRequestResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceRequestPath>,
) -> Result<Json<PersonRequestResponse>, ApiProblem> {
    Ok(Json(
        read_person_request_in_namespace(state.library(), &caller, &path.request)
            .await?
            .try_into()?,
    ))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/namespaces/{namespace}/requests", get(list_namespace::<S>))
        .route(
            "/namespaces/{namespace}/requests/{request}",
            get(read_namespace::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests",
            get(list::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}",
            get(read::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
            post(revise::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/propose",
            post(submit::<S>).fallback(static_method_refusal),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
            post(approve::<S>).fallback(static_method_refusal),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
            post(decline::<S>).fallback(static_method_refusal),
        )
}

fn present_secret<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Secret<String>>, D::Error> {
    present_string(deserializer).map(|value| value.map(Secret::from))
}

fn required(field: &str, value: Option<String>) -> Result<String, ApiProblem> {
    value.ok_or_else(|| ApiProblem::invalid(field, "required", format!("`{field}` is required.")))
}

fn refuse_fields(fields: &[(&str, &Option<String>)]) -> Result<(), ApiProblem> {
    if let Some((field, _)) = fields.iter().find(|(_, value)| value.is_some()) {
        return Err(ApiProblem::invalid(
            field,
            "invalid",
            format!("`{field}` is not accepted."),
        ));
    }
    Ok(())
}

async fn static_method_refusal(request: Request) -> Response {
    method_refusal(request.uri().path(), request.method(), "POST")
}
