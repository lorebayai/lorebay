use axum::Json;
use axum::extract::State;
use lorebay_core::{
    AgentReadsSummary, KnowledgeFlag, KnowledgeHealth, KnowledgeHealthCounts,
    KnowledgeHealthFilters, KnowledgeHealthFolder, KnowledgeHealthItem, KnowledgeReads,
    read_knowledge_health, read_knowledge_reads,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::KnowledgeMarkSummaryResponse;
use super::proposals::KnowledgeProposalWaitsResponse;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::page_options;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeHealthQuery {
    flag: Option<String>,
    folder: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeDayReadsResponse {
    day: String,
    reads: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeEntryReadsResponse {
    id: String,
    key: String,
    path: String,
    daily: Vec<KnowledgeDayReadsResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeReadsResponse {
    days: u32,
    first_day: String,
    last_day: String,
    entries: Vec<KnowledgeEntryReadsResponse>,
}

impl From<KnowledgeReads> for KnowledgeReadsResponse {
    fn from(reads: KnowledgeReads) -> Self {
        Self {
            days: reads.days,
            first_day: reads.first_day.to_string(),
            last_day: reads.last_day.to_string(),
            entries: reads
                .entries
                .into_iter()
                .map(|entry| KnowledgeEntryReadsResponse {
                    id: entry.id,
                    key: entry.key,
                    path: entry.path,
                    daily: entry
                        .daily
                        .into_iter()
                        .map(|day| KnowledgeDayReadsResponse {
                            day: day.day.to_string(),
                            reads: day.reads,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeFlagResponse {
    flag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    count: Option<u64>,
    label: String,
}

impl From<KnowledgeFlag> for KnowledgeFlagResponse {
    fn from(flag: KnowledgeFlag) -> Self {
        Self {
            flag: flag.flag.as_str().to_owned(),
            count: flag.count,
            label: flag.label,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentReadsResponse {
    reads: u64,
    tasks: u64,
    days: u32,
}

impl From<AgentReadsSummary> for AgentReadsResponse {
    fn from(summary: AgentReadsSummary) -> Self {
        Self {
            reads: summary.reads,
            tasks: summary.tasks,
            days: summary.days,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeHealthCountsResponse {
    change_waiting: u64,
    broken_link: u64,
    review_date_passed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    changed_since_marked_up_to_date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    orphaned: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    unused: Option<u64>,
}

impl From<KnowledgeHealthCounts> for KnowledgeHealthCountsResponse {
    fn from(counts: KnowledgeHealthCounts) -> Self {
        Self {
            change_waiting: counts.change_waiting,
            broken_link: counts.broken_link,
            review_date_passed: counts.review_date_passed,
            changed_since_marked_up_to_date: counts.changed_since_marked_up_to_date,
            orphaned: counts.orphaned,
            unused: counts.unused,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeHealthFolderResponse {
    path: String,
    name: String,
    entries: u64,
    counts: KnowledgeHealthCountsResponse,
}

impl From<KnowledgeHealthFolder> for KnowledgeHealthFolderResponse {
    fn from(folder: KnowledgeHealthFolder) -> Self {
        Self {
            path: folder.path,
            name: folder.name,
            entries: folder.entries,
            counts: folder.counts.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeHealthItemResponse {
    id: String,
    key: String,
    path: String,
    name: String,
    #[schema(required = true)]
    short_link: Option<String>,
    rule: bool,
    version: i64,
    changed_at: ApiTime,
    #[schema(required = true)]
    review_date: Option<String>,
    #[schema(required = true)]
    marked_up_to_date: Option<KnowledgeMarkSummaryResponse>,
    can_mark: bool,
    agent_reads: AgentReadsResponse,
    flags: Vec<KnowledgeFlagResponse>,
}

impl TryFrom<KnowledgeHealthItem> for KnowledgeHealthItemResponse {
    type Error = ApiProblem;

    fn try_from(item: KnowledgeHealthItem) -> Result<Self, Self::Error> {
        Ok(Self {
            id: item.id,
            key: item.key,
            path: item.path,
            name: item.name,
            short_link: item.short_link,
            rule: item.rule,
            version: item.version,
            changed_at: api_time(item.changed_at)?,
            review_date: item.review_date,
            marked_up_to_date: item
                .marked_up_to_date
                .map(KnowledgeMarkSummaryResponse::try_from)
                .transpose()?,
            can_mark: item.can_mark,
            agent_reads: item.agent_reads.into(),
            flags: item.flags.into_iter().map(Into::into).collect(),
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeHealthResponse {
    namespace_id: String,
    space_id: String,
    entries: u64,
    flagged: u64,
    counts: KnowledgeHealthCountsResponse,
    folders: Vec<KnowledgeHealthFolderResponse>,
    waits: KnowledgeProposalWaitsResponse,
    #[serde(flatten)]
    page: Page<KnowledgeHealthItemResponse>,
}

impl TryFrom<KnowledgeHealth> for KnowledgeHealthResponse {
    type Error = ApiProblem;

    fn try_from(health: KnowledgeHealth) -> Result<Self, Self::Error> {
        let items = health
            .page
            .items
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, ApiProblem>>()?;
        Ok(Self {
            namespace_id: health.namespace_id,
            space_id: health.space_id,
            entries: health.entries,
            flagged: health.flagged,
            counts: health.counts.into(),
            folders: health.folders.into_iter().map(Into::into).collect(),
            waits: health.waits.into(),
            page: Page {
                items,
                next_cursor: health.page.next_cursor,
            },
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/health",
    operation_id = "get_knowledge_health",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        KnowledgeHealthQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = KnowledgeHealthResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; agent_sign_in.ended; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; agent.no_space; agent.declined; agent.disconnected; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 405, description = "validation.method_not_allowed", body = ProblemDocument, content_type = "application/problem+json", headers(("Allow" = String, description = "GET, HEAD"))),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn health<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<KnowledgeHealthQuery>,
    page: PageQuery,
) -> Result<Json<KnowledgeHealthResponse>, ApiProblem> {
    let filters = KnowledgeHealthFilters::new(query.flag, query.folder)?;
    let options = page_options(&page);
    let result =
        read_knowledge_health(state.library(), &caller, &path.space, filters, options).await?;
    Ok(Json(result.try_into()?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/health/reads",
    operation_id = "get_knowledge_reads",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = KnowledgeReadsResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; agent_sign_in.ended; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; agent.no_space; agent.declined; agent.disconnected; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 405, description = "validation.method_not_allowed", body = ProblemDocument, content_type = "application/problem+json", headers(("Allow" = String, description = "GET, HEAD"))),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn reads<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<KnowledgeReadsResponse>, ApiProblem> {
    let result = read_knowledge_reads(state.library(), &caller, &path.space).await?;
    Ok(Json(result.into()))
}
