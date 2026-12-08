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
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::knowledge::{KNOWLEDGE_BODY_MAX_BYTES, present_string};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct SubmitRequest {
    action: String,
    #[serde(default, deserialize_with = "present_string")]
    target_name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    target_key: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    content: Option<String>,
    #[serde(default, deserialize_with = "present_secret")]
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

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListQuery {
    status: Option<String>,
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RejectRequest {
    reason: String,
    revision: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionRequest {
    revision: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviseRequest {
    #[serde(default, deserialize_with = "present_string")]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    content: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestListItemResponse {
    id: String,
    key: String,
    action: PersonRequestAction,
    status: PersonRequestStatus,
    requested_by: String,
    requester_agent_name: Option<String>,
    reviser_agent_name: Option<String>,
    revised_by: Option<String>,
    revised_at: Option<ApiTime>,
    revision: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    outdated: Option<bool>,
    target: Option<PersonRequestEntry>,
    new_name: Option<String>,
    new_summary: Option<String>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestResponse {
    #[serde(flatten)]
    details: PersonRequestListItemResponse,
    new_content: Option<String>,
    from_task_key: Option<String>,
    base_version: Option<i64>,
    decided_by: Option<String>,
    decided_at: Option<ApiTime>,
    reject_reason: Option<String>,
    base_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SubmittedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_title: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RevisedResponse {
    #[serde(flatten)]
    request: PersonRequestResponse,
    was_outdated: bool,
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
            .target(item.target)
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

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
) -> Result<Json<PersonRequestResponse>, ApiProblem> {
    let request = read_person_request(state.library(), &caller, &path.space, &path.request).await?;
    Ok(Json(request.try_into()?))
}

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
