use axum::{Json, extract::State};
use lorebay_core::{
    AgentFileError, KnowledgeProposalVendor, LatestResult, ResultDeliverable, list_latest_results,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::records::{FileTaskResponse, SpaceFileResponse};
use crate::WebApiState;
use crate::extract::{ApiQuery, NamespaceCaller};
use crate::figures::space_names;
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::tasks::{AgentPersonResponse, ApiTaskReviewState, TaskSpaceResponse};
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewQuery {
    /// Only `results`, the latest results with their requested files.
    view: Option<String>,
    /// A space's slug or ID, to list that space's results alone.
    space: Option<String>,
    /// The space's ID; beside `space`, both must name the same space.
    space_id: Option<String>,
    // `PageQuery` reads these two; naming them lets every other parameter be refused.
    #[param(ignore)]
    #[serde(rename = "limit")]
    _limit: Option<String>,
    #[param(ignore)]
    #[serde(rename = "cursor")]
    _cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ResultAgentResponse {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    sponsor: Option<AgentPersonResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LatestResultResponse {
    space: TaskSpaceResponse,
    task: FileTaskResponse,
    version: i64,
    delivered_at: ApiTime,
    review: ApiTaskReviewState,
    to_review: bool,
    /// The review asked for waits on the reader.
    waits_on_you: bool,
    agent: ResultAgentResponse,
    files: Vec<SpaceFileResponse>,
}

impl TryFrom<LatestResult> for LatestResultResponse {
    type Error = ApiProblem;

    fn try_from(result: LatestResult) -> Result<Self, Self::Error> {
        let files = result.files.into_iter().filter_map(|file| match file {
            ResultDeliverable::File(file) => Some((*file).try_into()),
            ResultDeliverable::Tombstone(_) => None,
        });
        Ok(Self {
            space: result.space.into(),
            task: result.task.into(),
            version: result.version,
            delivered_at: api_time(result.delivered_at)?,
            review: result.review.into(),
            to_review: result.to_review,
            waits_on_you: result.waits_on_you,
            agent: ResultAgentResponse {
                id: result.agent_id,
                name: result.agent_name,
                vendor: result.agent_vendor.map(|mark| *mark),
                sponsor: result.agent_sponsor.map(|person| (*person).into()),
            },
            files: files.collect::<Result<_, _>>()?,
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/files",
    operation_id = "list_namespace_files",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ViewQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<LatestResultResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only, or a refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn latest<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
    ApiQuery(query): ApiQuery<ViewQuery>,
) -> Result<Json<Page<LatestResultResponse>>, ApiProblem> {
    if query.view.as_deref() != Some("results") {
        return Err(AgentFileError::InvalidFilter("view").into());
    }
    let named = space_names(query.space.as_deref(), query.space_id.as_deref())?;
    let options = page_options(&page);
    let page = list_latest_results(state.library(), &caller, named, options).await?;
    Ok(Json(api_page(page)?))
}
