use axum::routing::get;
use axum::{Json, Router, extract::State};
use lorebay_core::{
    AgentFileError, AgentOutcomeCounts, AgentSpendItem, DoneLately, DoneLatelyGoals, NamedSpace,
    OwnReturnedFailed, RETURNED_FAILED_SURFACE, ReturnedFailed, ReturnedFailedCounts,
    SpaceIdentity, TaskOutcome, TaskOutcomeKind, TaskOutcomes, list_task_outcomes,
    read_agent_spend, read_done_lately, read_own_returned_failed, read_returned_failed,
};
use lorebay_http::{ApiTime, PageQuery, feature_unsupported};
use lorebay_messages::{Value, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Reference;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::messages;
use crate::pagination::page_options;
use crate::problems::{ApiProblem, FIGURES_SUBJECT_NOT_OFFERED};
use crate::times::api_time;

const DONE_LATELY: &str = "done-lately";
const AGENT_SPEND: &str = "agent-spend";
const RETURNED_FAILED: &str = "returned-failed";
/// The contract's figures this server doesn't read.
const UNSERVED: [&str; 8] = [
    "agent-activity",
    "spend-pace",
    "goal-activity",
    "tasks-ended",
    "file-arrivals",
    "storage-trend",
    "wait-age",
    "target-readings",
];

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FigurePath {
    figure: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(crate) struct FigureQuery {
    /// A space's slug or ID, for the space's subject.
    space: Option<String>,
    /// The space's ID; beside `space`, both must name the same space.
    space_id: Option<String>,
    /// `mine`, the default, or `all` to count every goal; refused beside `space` and `space_id`.
    goals: Option<String>,
    /// Refused: `done-lately` takes no agent.
    agent: Option<String>,
    /// Refused: `done-lately` takes no agent.
    agents: Option<String>,
    /// Refused: `done-lately` takes no goal.
    goal: Option<String>,
    /// Refused: `done-lately` takes no goal.
    check: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FigureResponse {
    figure: &'static str,
    subject: FigureSubject,
    #[schema(required = true)]
    agent: Option<()>,
    window: FigureWindow,
    items: Vec<FigureItem>,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum FigureSubject {
    Reader,
    Space {
        id: String,
        slug: String,
        name: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FigureWindow {
    start: ApiTime,
    end: ApiTime,
    unit: &'static str,
    time_zone: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FigureItem {
    refs: Vec<FigureRef>,
    points: Vec<FigurePoint>,
    lines: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FigureRef {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FigurePoint {
    start: ApiTime,
    accepted: u64,
    incomplete: bool,
}

/// Figure routes, relative to the API's `/v1` base.
pub fn figure_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/namespaces/{namespace}/figures/{figure}", get(read::<S>))
        .route(
            "/namespaces/{namespace}/figures/agent-spend",
            get(read_spend::<S>),
        )
        .route(
            "/namespaces/{namespace}/figures/returned-failed",
            get(read_returned::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/outcomes",
            get(list_outcomes::<S>),
        )
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/figures/{figure}",
    operation_id = "get_figure",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("figure" = String, Path, description = "The figure's name; `done-lately` is served"),
        FigureQuery,
    ),
    responses(
        (status = 200, body = FigureResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only, or a refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; figures.subject_not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FigurePath>,
    ApiQuery(query): ApiQuery<FigureQuery>,
) -> Result<Json<FigureResponse>, ApiProblem> {
    if UNSERVED.contains(&path.figure.as_str()) {
        return Err(feature_unsupported("figure").into());
    }
    if path.figure != DONE_LATELY {
        return Err(ApiProblem::invalid(
            "figure",
            "invalid",
            message!(messages, "web-api-figures-unknown"),
        ));
    }
    let space = named_space(&query)?;
    let goals = counted_goals(&query)?;
    let zone = state
        .caller_time_zone(caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    let asked = (goals, zone.as_deref());
    let figure = read_done_lately(state.library(), &caller, space, asked).await?;
    Ok(Json(done_lately(figure)?))
}

/// The space as `space` and `space_id` name it, after refusing what the figure doesn't take.
fn named_space(query: &FigureQuery) -> Result<NamedSpace<'_>, ApiProblem> {
    if query.agent.is_some() || query.agents.is_some() {
        return Err(refused_subject(DONE_LATELY, "--agent"));
    }
    if query.goal.is_some() || query.check.is_some() {
        return Err(refused_subject(DONE_LATELY, "--goal"));
    }
    space_names(query.space.as_deref(), query.space_id.as_deref())
}

fn refused_subject(figure: &str, flag: &str) -> ApiProblem {
    let detail = message!(
        messages,
        "figures-subject-not-offered",
        figure = Value::Text(figure.to_owned()),
        flag = Value::Text(flag.to_owned()),
    );
    ApiProblem::new(FIGURES_SUBJECT_NOT_OFFERED, detail)
}

/// A space as the `space` and `space_id` parameters name it; `space_id` takes an ID alone.
pub(crate) fn space_names<'a>(
    space: Option<&'a str>,
    id: Option<&'a str>,
) -> Result<NamedSpace<'a>, ApiProblem> {
    if id.is_some_and(|id| !matches!(Reference::parse(id), Reference::Id(_))) {
        return Err(ApiProblem::invalid(
            "space_id",
            "invalid",
            message!(messages, "web-api-figures-space-id"),
        ));
    }
    Ok(NamedSpace {
        slug_or_id: space,
        id,
    })
}

/// The goals the reader's own figure counts; a space's figure takes no choice.
fn counted_goals(query: &FigureQuery) -> Result<DoneLatelyGoals, ApiProblem> {
    let of_space = query.space.is_some() || query.space_id.is_some();
    match query.goals.as_deref() {
        None => Ok(DoneLatelyGoals::Mine),
        Some("mine") if !of_space => Ok(DoneLatelyGoals::Mine),
        Some("all") if !of_space => Ok(DoneLatelyGoals::All),
        Some(_) => Err(ApiProblem::invalid(
            "goals",
            "invalid",
            message!(messages, "web-api-figures-goals"),
        )),
    }
}

fn done_lately(figure: DoneLately) -> Result<FigureResponse, ApiProblem> {
    let items = figure
        .series
        .into_iter()
        .map(|series| {
            let counts: Vec<_> = series
                .weeks
                .iter()
                .map(|week| week.accepted.to_string())
                .collect();
            let line = format!(
                "Done lately · {} weeks · {} accepted",
                counts.len(),
                counts.join(", ")
            );
            let last = series.weeks.len().saturating_sub(1);
            let points = series
                .weeks
                .iter()
                .enumerate()
                .map(|(index, week)| {
                    Ok(FigurePoint {
                        start: api_time(week.start)?,
                        accepted: week.accepted,
                        incomplete: index == last,
                    })
                })
                .collect::<Result<_, ApiProblem>>()?;
            Ok(FigureItem {
                refs: vec![FigureRef {
                    id: series.space.id,
                    name: series.space.name.clone(),
                }],
                points,
                lines: vec![line],
            })
        })
        .collect::<Result<_, ApiProblem>>()?;
    Ok(FigureResponse {
        figure: DONE_LATELY,
        subject: figure.space.map_or(FigureSubject::Reader, subject),
        agent: None,
        window: FigureWindow {
            start: api_time(figure.start)?,
            end: api_time(figure.end)?,
            unit: "week",
            time_zone: figure.time_zone,
        },
        items,
        next_cursor: None,
    })
}

fn subject(space: SpaceIdentity) -> FigureSubject {
    FigureSubject::Space {
        id: space.id,
        slug: space.slug,
        name: space.name,
    }
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceFigureQuery {
    /// A space's slug or ID. Supply this or `space_id`.
    space: Option<String>,
    /// The space's ID. Supply this or `space`. When supplied together they must identify the same space.
    space_id: Option<String>,
    // `PageQuery` reads these two; naming them lets every other parameter be refused.
    #[param(ignore)]
    #[serde(rename = "limit")]
    _limit: Option<String>,
    #[param(ignore)]
    #[serde(rename = "cursor")]
    _cursor: Option<String>,
    #[param(ignore)]
    agent: Option<String>,
    #[param(ignore)]
    agents: Option<String>,
    #[param(ignore)]
    goal: Option<String>,
    #[param(ignore)]
    check: Option<String>,
    #[param(ignore)]
    goals: Option<String>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReturnedFigureQuery {
    /// A space's slug or ID, for the space's goals. Omit both `space` and `space_id` for your own agents.
    space: Option<String>,
    /// The space's ID. With `space`, both must identify the same space.
    space_id: Option<String>,
    // `PageQuery` reads these two; naming them lets every other parameter be refused.
    #[param(ignore)]
    #[serde(rename = "limit")]
    _limit: Option<String>,
    #[param(ignore)]
    #[serde(rename = "cursor")]
    _cursor: Option<String>,
    #[param(ignore)]
    agent: Option<String>,
    #[param(ignore)]
    agents: Option<String>,
    #[param(ignore)]
    goal: Option<String>,
    #[param(ignore)]
    check: Option<String>,
    #[param(ignore)]
    goals: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ReturnedSubject {
    Reader {
        id: String,
    },
    Space {
        id: String,
        slug: String,
        name: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReturnedResponse {
    figure: &'static str,
    /// Changes when the visible counts or their calendar periods change.
    version: String,
    subject: ReturnedSubject,
    #[schema(required = true)]
    agent: Option<()>,
    window: FigureWindow,
    items: Vec<ReturnedItem>,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReturnedItem {
    refs: Vec<FigureRef>,
    points: Vec<ReturnedPoint>,
    reasons: Vec<ReturnedReason>,
    lines: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReturnedPoint {
    start: ApiTime,
    checks_failed: u64,
    results_returned: u64,
    results_declined: u64,
    tasks_failed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    tasks_canceled: Option<u64>,
    incomplete: bool,
    reasons: Vec<ReturnedReason>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReturnedReason {
    code: String,
    count: u64,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/figures/returned-failed",
    operation_id = "get_returned_failed_figure",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ReturnedFigureQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = ReturnedResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; figures.subject_not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read_returned<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
    ApiQuery(query): ApiQuery<ReturnedFigureQuery>,
) -> Result<Json<ReturnedResponse>, ApiProblem> {
    let library = state.library();
    if !library
        .settings()
        .released
        .contains(RETURNED_FAILED_SURFACE)
    {
        return Err(feature_unsupported(RETURNED_FAILED_SURFACE.0).into());
    }
    if query.space.is_none() && query.space_id.is_none() {
        if has_returned_filter(&query) {
            return Err(feature_unsupported(RETURNED_FAILED_SURFACE.0).into());
        }
        let zone = state
            .caller_time_zone(caller.person_id())
            .await
            .map_err(|error| ApiProblem::internal(error.as_ref()))?;
        let figure =
            read_own_returned_failed(library, &caller, (zone.as_deref(), page_options(&page)))
                .await?;
        return Ok(Json(own_returned_failed(&caller.tenant_id, figure)?));
    }
    let space_query = SpaceFigureQuery {
        space: query.space,
        space_id: query.space_id,
        _limit: query._limit,
        _cursor: query._cursor,
        agent: query.agent,
        agents: query.agents,
        goal: query.goal,
        check: query.check,
        goals: query.goals,
    };
    let named = space_figure(&space_query, RETURNED_FAILED, RETURNED_FAILED_SURFACE.0)?;
    let zone = state
        .caller_time_zone(caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    let figure = read_returned_failed(
        library,
        &caller,
        named,
        (zone.as_deref(), page_options(&page)),
    )
    .await
    .map_err(figure_space_error)?;
    Ok(Json(returned_failed(figure)?))
}

fn has_returned_filter(query: &ReturnedFigureQuery) -> bool {
    query.agent.is_some()
        || query.agents.is_some()
        || query.goal.is_some()
        || query.goals.is_some()
        || query.check.is_some()
}

fn space_figure<'a>(
    query: &'a SpaceFigureQuery,
    figure: &str,
    unsupported: &str,
) -> Result<NamedSpace<'a>, ApiProblem> {
    if (query.space.is_none() && query.space_id.is_none())
        || query.agent.is_some()
        || query.agents.is_some()
    {
        return Err(feature_unsupported(unsupported).into());
    }
    if query.check.is_some() && query.goal.is_none() {
        return Err(ApiProblem::invalid(
            "check",
            "invalid",
            message!(messages, "web-api-figures-check-needs-goal"),
        ));
    }
    if query.goal.is_some() {
        return Err(refused_subject(figure, "--goal"));
    }
    if query.goals.is_some() {
        return Err(ApiProblem::invalid(
            "goals",
            "invalid",
            message!(messages, "web-api-figures-goals"),
        ));
    }
    space_names(query.space.as_deref(), query.space_id.as_deref())
}

fn figure_space_error(error: AgentFileError) -> ApiProblem {
    match error {
        AgentFileError::InvalidFilter("space_id") => {
            ApiProblem::invalid("space_id", "disagree", error.message())
        }
        error => error.into(),
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSpendResponse {
    figure: &'static str,
    subject: FigureSubject,
    #[schema(required = true)]
    agent: Option<()>,
    window: FigureWindow,
    items: Vec<AgentSpendItem>,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/figures/agent-spend",
    operation_id = "get_agent_spend_figure",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        SpaceFigureQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = AgentSpendResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; figures.subject_not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read_spend<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
    ApiQuery(query): ApiQuery<SpaceFigureQuery>,
) -> Result<Json<AgentSpendResponse>, ApiProblem> {
    let named = space_figure(&query, AGENT_SPEND, "figure")?;
    let zone = state
        .caller_time_zone(caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    let figure = read_agent_spend(
        state.library(),
        &caller,
        named,
        (zone.as_deref(), page_options(&page)),
    )
    .await
    .map_err(figure_space_error)?;
    Ok(Json(AgentSpendResponse {
        figure: AGENT_SPEND,
        subject: subject(figure.space),
        agent: None,
        window: FigureWindow {
            start: figure.start,
            end: figure.end,
            unit: "day",
            time_zone: figure.time_zone,
        },
        items: figure.page.items,
        next_cursor: figure.page.next_cursor,
    }))
}

fn returned_failed(figure: ReturnedFailed) -> Result<ReturnedResponse, ApiProblem> {
    let [previous_at, current_at] = figure.starts.map(api_time);
    let (previous_at, current_at) = (previous_at?, current_at?);
    let items = figure
        .page
        .items
        .into_iter()
        .map(|series| {
            let refs: Vec<_> = series
                .goal
                .into_iter()
                .map(|(id, name)| FigureRef {
                    id: id.to_string(),
                    name,
                })
                .collect();
            let name = refs.first().map_or("Unfiled", |goal| goal.name.as_str());
            let [previous, current] = series.periods;
            let line = format!(
                "{name} · previous 30 days: {} · current 30 days: {}",
                outcome_words(&previous),
                outcome_words(&current),
            );
            ReturnedItem {
                refs,
                reasons: reasons(&current),
                points: vec![
                    point(previous_at, previous, false),
                    point(current_at, current, true),
                ],
                lines: vec![line],
            }
        })
        .collect();
    Ok(ReturnedResponse {
        figure: RETURNED_FAILED,
        version: figure.version,
        subject: ReturnedSubject::Space {
            id: figure.space.id,
            slug: figure.space.slug,
            name: figure.space.name,
        },
        agent: None,
        window: FigureWindow {
            start: previous_at,
            end: api_time(figure.end)?,
            unit: "day",
            time_zone: figure.time_zone,
        },
        items,
        next_cursor: figure.page.next_cursor,
    })
}

fn own_returned_failed(
    tenant_id: &str,
    figure: OwnReturnedFailed,
) -> Result<ReturnedResponse, ApiProblem> {
    let [previous_at, current_at] = figure.starts.map(api_time);
    let (previous_at, current_at) = (previous_at?, current_at?);
    let items = figure
        .page
        .items
        .into_iter()
        .map(|series| {
            let mut points = Vec::with_capacity(if series.previous.is_some() { 2 } else { 1 });
            let previous_line = match &series.previous {
                Some(previous) => format!("previous 30 days: {}", agent_outcome_words(previous)),
                None => "no previous 30 days".to_owned(),
            };
            let line = format!(
                "{} · {previous_line} · current 30 days: {}",
                series.name,
                agent_outcome_words(&series.current),
            );
            if let Some(previous) = series.previous {
                points.push(agent_point(previous_at, previous, false));
            }
            points.push(agent_point(current_at, series.current, true));
            ReturnedItem {
                refs: vec![FigureRef {
                    id: series.agent.to_string(),
                    name: series.name,
                }],
                points,
                reasons: Vec::new(),
                lines: vec![line],
            }
        })
        .collect();
    Ok(ReturnedResponse {
        figure: RETURNED_FAILED,
        version: figure.version,
        subject: ReturnedSubject::Reader {
            id: tenant_id.to_owned(),
        },
        agent: None,
        window: FigureWindow {
            start: previous_at,
            end: api_time(figure.end)?,
            unit: "day",
            time_zone: figure.time_zone,
        },
        items,
        next_cursor: figure.page.next_cursor,
    })
}

fn agent_point(start: ApiTime, counts: AgentOutcomeCounts, incomplete: bool) -> ReturnedPoint {
    ReturnedPoint {
        start,
        checks_failed: 0,
        results_returned: counts.results_returned,
        results_declined: counts.results_declined,
        tasks_failed: counts.tasks_failed,
        tasks_canceled: Some(counts.tasks_canceled),
        incomplete,
        reasons: Vec::new(),
    }
}

fn agent_outcome_words(counts: &AgentOutcomeCounts) -> String {
    format!(
        "{} results returned, {} results declined, {} tasks failed, {} tasks canceled",
        counts.results_returned,
        counts.results_declined,
        counts.tasks_failed,
        counts.tasks_canceled,
    )
}

fn point(start: ApiTime, counts: ReturnedFailedCounts, incomplete: bool) -> ReturnedPoint {
    ReturnedPoint {
        start,
        checks_failed: counts.checks_failed,
        results_returned: counts.results_returned,
        results_declined: counts.results_declined,
        tasks_failed: counts.tasks_failed,
        tasks_canceled: None,
        incomplete,
        reasons: reasons(&counts),
    }
}

fn reasons(counts: &ReturnedFailedCounts) -> Vec<ReturnedReason> {
    counts
        .reasons
        .iter()
        .map(|(code, &count)| ReturnedReason {
            code: code.clone(),
            count,
        })
        .collect()
}

fn outcome_words(counts: &ReturnedFailedCounts) -> String {
    format!(
        "{} checks failed, {} results returned, {} results declined, {} tasks failed",
        counts.checks_failed, counts.results_returned, counts.results_declined, counts.tasks_failed,
    )
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutcomesPath {
    space: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct OutcomesQuery {
    // `PageQuery` reads these two; naming them lets every other parameter be refused.
    #[serde(rename = "limit")]
    _limit: Option<String>,
    #[serde(rename = "cursor")]
    _cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskOutcomesResponse {
    space: TaskOutcomeSpace,
    items: Vec<TaskOutcomeItem>,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskOutcomeSpace {
    id: String,
    slug: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskOutcomeItem {
    id: String,
    kind: &'static str,
    at: ApiTime,
    task: TaskOutcomeTask,
    #[schema(required = true)]
    result: Option<TaskOutcomeResult>,
    #[schema(required = true)]
    agent: Option<FigureRef>,
    #[schema(required = true)]
    reason_code: Option<String>,
    #[schema(required = true)]
    reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskOutcomeTask {
    id: String,
    key: String,
    title: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskOutcomeResult {
    id: String,
    version: i64,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/outcomes",
    operation_id = "list_task_outcomes",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = TaskOutcomesResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list_outcomes<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<OutcomesPath>,
    page: PageQuery,
    ApiQuery(_query): ApiQuery<OutcomesQuery>,
) -> Result<Json<TaskOutcomesResponse>, ApiProblem> {
    let library = state.library();
    if !library
        .settings()
        .released
        .contains(RETURNED_FAILED_SURFACE)
    {
        return Err(feature_unsupported(RETURNED_FAILED_SURFACE.0).into());
    }
    let named = NamedSpace {
        slug_or_id: Some(&path.space),
        id: None,
    };
    let outcomes = list_task_outcomes(library, &caller, named, page_options(&page)).await?;
    Ok(Json(task_outcomes(outcomes)?))
}

fn task_outcomes(outcomes: TaskOutcomes) -> Result<TaskOutcomesResponse, ApiProblem> {
    let items = outcomes
        .page
        .items
        .into_iter()
        .map(task_outcome_item)
        .collect::<Result<_, ApiProblem>>()?;
    Ok(TaskOutcomesResponse {
        space: TaskOutcomeSpace {
            id: outcomes.space.id,
            slug: outcomes.space.slug,
            name: outcomes.space.name,
        },
        items,
        next_cursor: outcomes.page.next_cursor,
    })
}

fn task_outcome_item(item: TaskOutcome) -> Result<TaskOutcomeItem, ApiProblem> {
    let kind = match item.kind {
        TaskOutcomeKind::Declined => "declined",
        TaskOutcomeKind::Failed => "failed",
        TaskOutcomeKind::Returned => "returned",
    };
    Ok(TaskOutcomeItem {
        id: item.id.to_string(),
        kind,
        at: api_time(item.at)?,
        task: TaskOutcomeTask {
            id: item.task_id,
            key: item.task_key,
            title: item.title,
        },
        result: item.result.map(|(id, version)| TaskOutcomeResult {
            id: id.to_string(),
            version,
        }),
        agent: item.agent.map(|(id, name)| FigureRef {
            id: id.to_string(),
            name,
        }),
        reason_code: item.reason_code,
        reason: item.reason,
    })
}
