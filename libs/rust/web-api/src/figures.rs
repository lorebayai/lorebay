use axum::routing::get;
use axum::{Json, Router, extract::State};
use lorebay_core::{DoneLately, SpaceIdentity, read_done_lately};
use lorebay_http::{ApiTime, feature_unsupported};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;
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

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct FigurePath {
    figure: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FigureQuery {
    /// A space's slug or ID, for the space's subject.
    space: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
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

#[derive(Clone, Debug, Serialize, ToSchema)]
struct FigureWindow {
    start: ApiTime,
    end: ApiTime,
    unit: &'static str,
    time_zone: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
struct FigureItem {
    refs: Vec<FigureRef>,
    points: Vec<FigurePoint>,
    lines: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
struct FigureRef {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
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
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("figure" = String, Path, description = "The figure's name; `done-lately` is served"),
        FigureQuery,
    ),
    responses(
        (status = 200, body = FigureResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only, or a refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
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
            "Choose one of agent-activity, agent-spend, spend-pace, goal-activity, tasks-ended, \
             returned-failed, file-arrivals, storage-trend, done-lately, wait-age and \
             target-readings.",
        ));
    }
    let zone = state
        .caller_time_zone(caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    let space = query.space.as_deref();
    let figure = read_done_lately(state.library(), &caller, space, zone.as_deref()).await?;
    Ok(Json(done_lately(figure)?))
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
