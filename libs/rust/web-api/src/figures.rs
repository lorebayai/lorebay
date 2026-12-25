use axum::routing::get;
use axum::{Json, Router, extract::State};
use lorebay_core::{DoneLately, DoneLatelyGoals, NamedSpace, SpaceIdentity, read_done_lately};
use lorebay_http::{ApiTime, feature_unsupported};
use lorebay_messages::{Value, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Reference;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::messages;
use crate::problems::{ApiProblem, FIGURES_SUBJECT_NOT_OFFERED};
use crate::times::api_time;

const DONE_LATELY: &str = "done-lately";
/// The contract's figures this server doesn't read.
const UNSERVED: [&str; 10] = [
    "agent-activity",
    "agent-spend",
    "spend-pace",
    "goal-activity",
    "tasks-ended",
    "returned-failed",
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
    Router::new().route("/namespaces/{namespace}/figures/{figure}", get(read::<S>))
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
    let refused = |flag: &str| {
        let detail = message!(
            messages,
            "figures-subject-not-offered",
            flag = Value::Text(flag.to_owned()),
        );
        ApiProblem::new(FIGURES_SUBJECT_NOT_OFFERED, detail)
    };
    if query.agent.is_some() || query.agents.is_some() {
        return Err(refused("--agent"));
    }
    if query.goal.is_some() || query.check.is_some() {
        return Err(refused("--goal"));
    }
    space_names(query.space.as_deref(), query.space_id.as_deref())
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
