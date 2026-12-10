use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    KnowledgeChanges, KnowledgeTarget, NewKnowledgeEntry, PersonRequest, PersonRequestAction,
    PersonRequestContent, PersonRequestEntry, PersonRequestFilters, PersonRequestListItem,
    PersonRequestRejection, PersonRequestSource, PersonRequestStatus, RevisedPersonRequest,
    SubmittedPersonRequest, TaskTarget, approve_person_request, list_person_requests,
    read_person_request, reject_person_request, revise_person_request, submit_person_request,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::knowledge::{KNOWLEDGE_BODY_MAX_BYTES, present_string};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct SubmitRequest {
    action: String,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    target_name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    target_key: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    content: Option<String>,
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

/// `proposal` is the request's key or ID; each request holds one proposal.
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
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    name: Option<String>,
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
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestEntryResponse {
    id: String,
    key: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestListItemResponse {
    id: String,
    key: String,
    action: ApiPersonRequestAction,
    status: ApiPersonRequestStatus,
    requested_by: String,
    #[schema(required = true)]
    requester_agent_name: Option<String>,
    #[schema(required = true)]
    reviser_agent_name: Option<String>,
    #[schema(required = true)]
    revised_by: Option<String>,
    #[schema(required = true)]
    revised_at: Option<ApiTime>,
    revision: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    outdated: Option<bool>,
    #[schema(required = true)]
    target: Option<PersonRequestEntryResponse>,
    #[schema(required = true)]
    new_name: Option<String>,
    #[schema(required = true)]
    new_summary: Option<String>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestResponse {
    #[serde(flatten)]
    details: PersonRequestListItemResponse,
    #[schema(required = true)]
    new_content: Option<String>,
    #[schema(required = true)]
    from_task_key: Option<String>,
    #[schema(required = true)]
    base_version: Option<i64>,
    #[schema(required = true)]
    decided_by: Option<String>,
    #[schema(required = true)]
    decided_at: Option<ApiTime>,
    #[schema(required = true)]
    reject_reason: Option<String>,
    #[schema(required = true)]
    base_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SubmittedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    task_title: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RevisedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    was_outdated: bool,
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
        }
    }
}

impl From<PersonRequestEntry> for PersonRequestEntryResponse {
    fn from(entry: PersonRequestEntry) -> Self {
        Self::builder()
            .id(entry.id)
            .key(entry.key)
            .name(entry.name)
            .build()
    }
}

impl TryFrom<SubmitRequest> for PersonRequestContent {
    type Error = ApiProblem;

    fn try_from(value: SubmitRequest) -> Result<Self, Self::Error> {
        Ok(match value.action.as_str() {
            "create" => {
                refuse_fields(&[
                    ("target_name", &value.target_name),
                    ("target_key", &value.target_key),
                ])?;
                Self::Create(NewKnowledgeEntry::new(
                    required("name", value.name)?,
                    required("summary", value.summary)?,
                    required("content", value.content)?,
                )?)
            }
            "change" => Self::Change(
                KnowledgeTarget::new(value.target_name, value.target_key)?,
                KnowledgeChanges::new(value.name, value.summary, value.content)?,
            ),
            "delete" => {
                refuse_fields(&[
                    ("name", &value.name),
                    ("summary", &value.summary),
                    ("content", &value.content),
                ])?;
                Self::Delete(KnowledgeTarget::new(value.target_name, value.target_key)?)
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
            .map(PersonRequestStatus::try_from)
            .transpose()
            .map_err(|_| {
                ApiProblem::invalid(
                    "status",
                    "invalid",
                    "Send `pending`, `approved` or `rejected`.",
                )
            })?;
        Ok(Self::new(status, query.keyword)?)
    }
}

impl TryFrom<PersonRequestListItem> for PersonRequestListItemResponse {
    type Error = ApiProblem;

    fn try_from(item: PersonRequestListItem) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(item.id)
            .key(item.key)
            .action(item.action)
            .status(item.status)
            .requested_by(item.requested_by)
            .requester_agent_name(item.requester_agent_name)
            .reviser_agent_name(item.reviser_agent_name)
            .revised_by(item.revised_by)
            .revised_at(optional_time(item.revised_at)?)
            .revision(item.revision)
            .outdated(item.outdated)
            .target(item.target.map(Into::into))
            .new_name(item.new_name)
            .new_summary(item.new_summary)
            .created_at(api_time(item.created_at)?)
            .build())
    }
}

impl TryFrom<PersonRequest> for PersonRequestResponse {
    type Error = ApiProblem;

    fn try_from(request: PersonRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .details(PersonRequestListItemResponse::try_from(request.details)?)
            .new_content(request.new_content)
            .from_task_key(request.from_task_key)
            .base_version(request.base_version)
            .decided_by(request.decided_by)
            .decided_at(optional_time(request.decided_at)?)
            .reject_reason(request.reject_reason)
            .base_name(request.base_name)
            .build())
    }
}

impl TryFrom<SubmittedPersonRequest> for SubmittedResponse {
    type Error = ApiProblem;

    fn try_from(submitted: SubmittedPersonRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .request(PersonRequestResponse::try_from(submitted.person_request)?)
            .task_title(submitted.task_title)
            .build())
    }
}

impl TryFrom<RevisedPersonRequest> for RevisedResponse {
    type Error = ApiProblem;

    fn try_from(revised: RevisedPersonRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .request(PersonRequestResponse::try_from(revised.person_request)?)
            .was_outdated(revised.was_outdated)
            .build())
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
        (status = 201, body = SubmittedResponse),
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
    ApiJson(mut request): ApiJson<SubmitRequest, KNOWLEDGE_BODY_MAX_BYTES>,
) -> Result<(StatusCode, Json<SubmittedResponse>), ApiProblem> {
    let task_id = request.task_id.take();
    let content = request.try_into()?;
    let source = match &task_id {
        Some(task_id) => PersonRequestSource::Task(TaskTarget {
            path_space: Some(&path.space),
            task_id: task_id.expose(),
        }),
        None => PersonRequestSource::Space(&path.space),
    };
    let submitted = state
        .library()
        .run_write(async |write| submit_person_request(write, &caller, source, content).await)
        .await?;
    Ok((StatusCode::CREATED, Json(submitted.try_into()?)))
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
    let changes =
        if request.name.is_none() && request.summary.is_none() && request.content.is_none() {
            None
        } else {
            Some(KnowledgeChanges::new(
                request.name,
                request.summary,
                request.content,
            )?)
        };
    let revised = state
        .library()
        .run_write(async |write| {
            revise_person_request(write, &caller, &path.space, &path.request, changes).await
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
        ("proposal" = String, Path, description = "The proposal's request key or ID"),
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
        ("proposal" = String, Path, description = "The proposal's request key or ID"),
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

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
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
            post(submit::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
            post(approve::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
            post(decline::<S>),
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
