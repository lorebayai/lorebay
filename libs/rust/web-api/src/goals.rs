use lorebay_core::RequestSizes;
use lorebay_http::apply_body_limit;
pub(crate) mod bearings;
pub(crate) mod findings;
pub(crate) mod history;
pub(crate) mod outline;
pub(crate) mod plans;
pub(crate) mod rounds;
pub(crate) mod spend;
pub(crate) mod updates;
pub(crate) mod writes;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, Caller, Goal, GoalCheckKind, GoalDirection, GoalPage, GoalQuery, GoalRead,
    LibraryState, NewGoal, NewGoalBudget, NewGoalCheck, NewGoalGate, NewGoalTarget, ProposedGoal,
    Write, WriteCall, WriteOperation, Written, write_once,
};
use lorebay_http::{IdempotencyKey, PageQuery, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use lorebay_http::idempotency_layer;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::pagination::page_options;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

const GOALS_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals";

pub(crate) fn findings_route<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    lorebay_http::apply_limits(
        apply_body_limit(
            Router::new()
                .route(
                    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer",
                    post(writes::offer::<S>),
                )
                .route(
                    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept",
                    post(writes::accept::<S>),
                )
                .route(findings::FINDINGS_ROUTE, post(findings::add::<S>)),
            sizes.file_start.max(sizes.verdict),
        ),
        lorebay_http::RouteLimits::builder()
            .body_limit(sizes.file_start.max(sizes.verdict))
            .build(),
    )
    .layer(idempotency_layer())
}

pub(crate) fn routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    apply_body_limit(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing",
                post(writes::make_standing::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/block",
                post(writes::block::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack",
                post(writes::ack::<S>),
            )
            .route(GOALS_ROUTE, get(list::<S>).post(set::<S>))
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/propose",
                post(propose::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes",
                post(writes::propose_change::<S>),
            )
            .route("/namespaces/{namespace}/goals", get(list_namespace::<S>))
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}",
                get(read::<S>).patch(writes::change::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/history",
                get(history::history::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/outline",
                get(outline::outline::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/edit-review",
                post(writes::edit_review::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions",
                post(writes::suggest::<S>),
            )
            .merge(goal_action_routes()),
        sizes.goal,
    )
    .merge(apply_body_limit(
        Router::new().route(plans::PLANS_ROUTE, post(plans::revise::<S>)),
        sizes.plan,
    ))
    .merge(apply_body_limit(
        Router::new()
            .route(rounds::ROUNDS_ROUTE, post(rounds::add::<S>))
            .route(
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer",
                post(writes::answer::<S>),
            ),
        sizes.round,
    ))
}

fn goal_action_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(spend::SPEND_ROUTE, post(spend::add::<S>))
        .route(updates::UPDATES_ROUTE, post(updates::add::<S>))
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve",
            post(writes::approve::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline",
            post(writes::decline::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates",
            patch(writes::gates::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop",
            post(writes::drop::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen",
            post(writes::reopen::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm",
            post(writes::confirm::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet",
            post(writes::not_yet::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/join",
            post(writes::join::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue",
            post(writes::pursue::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/release",
            post(writes::release::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/bearings",
            get(bearings::bearings::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/done-condition",
            get(bearings::done_condition::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/dead-ends",
            get(bearings::dead_ends::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind",
            post(writes::bind::<S>),
        )
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespacePath {
    /// The namespace's current slug.
    namespace: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPath {
    /// The containing space, with its current slug.
    pub(crate) space: String,
    /// The goal at the selected proposal or terms version.
    pub(crate) goal: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalVersion {
    /// A proposal version while Proposed, otherwise a terms version; omission reads the current version.
    v: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListQuery {
    /// The list view: active, waiting, mine, repeating, or finished.
    view: Option<String>,
    /// The lifecycle or evidence state of this record.
    state: Option<String>,
    /// The goal's health or its explanation; null before a health rule fires.
    health: Option<String>,
    /// The accountable person, whose effective space role is Contributor or higher.
    owner: Option<String>,
    /// The agent holding the pursuit, or null while nobody pursues the goal.
    pursuer: Option<String>,
    /// The ordering: health by default, or nearest deadline.
    order: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
#[schema(as = GoalSetRequest)]
pub(crate) struct SetRequest {
    /// The person's title, at most 200 characters by default; a server may set another.
    title: String,
    /// The outcome the person wants to achieve, at most 2,000 characters by default; a server may set another.
    outcome: String,
    /// Limits on how to pursue the outcome, or null when omitted.
    constraints: Option<String>,
    /// The checks in their terms order.
    checks: Vec<CheckRequest>,
    /// The deadline in YYYY-MM-DD, judged against today in UTC.
    due: Option<String>,
    /// Repeating day, week, two_weeks or month, in place of due and cadence.
    period: Option<String>,
    /// The update interval; weekly when omitted at creation.
    cadence: Option<String>,
    /// The allowed amount with its unit and attributed words, or null.
    budget: Option<BudgetRequest>,
    /// Ask-first conditions and their deciding people.
    #[serde(default)]
    gates: Vec<GateRequest>,
    /// A non-Viewer person invited to own this goal.
    offer_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckRequest {
    /// The words describing what this check or gate requires.
    wording: Option<String>,
    /// The required evidence; null asks for a link or a note.
    evidence_needed: Option<String>,
    /// The contract kind of this record.
    kind: Option<GoalCheckKind>,
    /// The finite numeric threshold and its measurement details, or null.
    target: Option<TargetRequest>,
    /// The judgment check's deciding person; defaults to the caller when setting it.
    decider: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct TargetRequest {
    /// The current display name, or the name of the measured quantity.
    name: String,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    unit: String,
    /// Whether a measurement passes at or above, or at or below, the target.
    direction: GoalDirection,
    /// The finite starting measurement in the target's unit.
    baseline: f64,
    /// The baseline's unit, defaulting to the target's unit.
    baseline_unit: Option<String>,
    /// The finite numeric threshold and its measurement details, or null.
    target: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct BudgetRequest {
    /// A finite numeric amount in the accompanying unit.
    amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    unit: String,
    /// The human-readable statement accompanying this record.
    words: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GateRequest {
    /// The words describing what this check or gate requires.
    wording: String,
    /// The active, non-Viewer person who decides this gate.
    person: String,
}

impl From<ListQuery> for GoalQuery {
    fn from(value: ListQuery) -> Self {
        Self {
            view: value.view,
            state: value.state,
            health: value.health,
            owner: value.owner,
            pursuer: value.pursuer,
            order: value.order,
        }
    }
}

impl From<SetRequest> for NewGoal {
    fn from(value: SetRequest) -> Self {
        Self {
            offer_to: value.offer_to,
            title: value.title,
            outcome: value.outcome,
            constraints: value.constraints,
            checks: value.checks.into_iter().map(Into::into).collect(),
            due: value.due.unwrap_or_default(),
            period: value.period,
            cadence: value.cadence,
            budget: value.budget.map(Into::into),
            gates: value.gates.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<CheckRequest> for NewGoalCheck {
    fn from(value: CheckRequest) -> Self {
        Self {
            wording: value.wording,
            evidence_needed: value.evidence_needed,
            kind: value.kind,
            target: value.target.map(Into::into),
            decider: value.decider,
        }
    }
}

impl From<TargetRequest> for NewGoalTarget {
    fn from(value: TargetRequest) -> Self {
        Self {
            name: value.name,
            unit: value.unit,
            direction: value.direction,
            baseline: value.baseline,
            baseline_unit: value.baseline_unit,
            target: value.target,
        }
    }
}

impl From<BudgetRequest> for NewGoalBudget {
    fn from(value: BudgetRequest) -> Self {
        Self {
            amount: value.amount,
            unit: value.unit,
            words: value.words,
        }
    }
}

impl From<GateRequest> for NewGoalGate {
    fn from(value: GateRequest) -> Self {
        Self {
            wording: value.wording,
            person: value.person,
        }
    }
}

/// A keyed call names the space and goal by ID, so a repeat matches however they were named.
pub(super) async fn keyed_goal_path<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    goal: &str,
) -> Result<(GoalPath, Vec<Uuid>), ApiProblem> {
    let space = lorebay_core::read_space(state.library(), caller, space)
        .await?
        .id;
    let goal = lorebay_core::get_goal(state.library(), caller, &space, goal, None)
        .await?
        .goal;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        goal.id,
    ];
    let path = GoalPath {
        space,
        goal: goal.id.to_string(),
    };
    Ok((path, ids))
}

/// Runs a goal write once under its key, answering a repeat from the ID the first call kept.
pub(super) async fn write_goal_once<T>(
    state: &LibraryState,
    call: WriteCall<'_>,
    status: StatusCode,
    write: impl AsyncFnOnce(&mut Write<'_>) -> Result<(T, Uuid), ApiProblem> + Clone,
    read: impl AsyncFnOnce(Uuid) -> Result<T, ApiProblem>,
) -> Result<T, ApiProblem> {
    if call.keyed.is_some() {
        lorebay_core::authorize_repeat(state, call.caller, call.operation, call.target).await?;
    }
    let result = write_once(state, call, async move |context| {
        let (answer, id) = write(context).await?;
        let outcome = RecordedOutcome::builder()
            .status(status.as_u16())
            .result_ids(vec![id])
            .build();
        Ok::<_, ApiProblem>((answer, outcome))
    })
    .await?;
    match result {
        Written::First(answer) => Ok(answer),
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded result ID"))?;
            read(*id).await
        }
    }
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals", operation_id = "list_goals",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space slug or ID"),
        ("view" = Option<String>, Query, description = "view filter"),
        ("state" = Option<String>, Query, description = "state filter"),
        ("health" = Option<String>, Query, description = "health filter"),
        ("owner" = Option<String>, Query, description = "owner filter"),
        ("pursuer" = Option<String>, Query, description = "pursuer filter"),
        ("order" = Option<String>, Query, description = "order filter"),
        PageQuery),
    responses(
        (status = 200, body = GoalPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<ListQuery>,
    page: PageQuery,
) -> Result<Json<GoalPage>, ApiProblem> {
    Ok(Json(
        lorebay_core::list_goals(
            state.library(),
            &caller,
            &path.space,
            query.into(),
            page_options(&page),
        )
        .await?,
    ))
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/goals", operation_id = "list_namespace_goals",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("view" = Option<String>, Query, description = "view filter"),
        ("state" = Option<String>, Query, description = "state filter"),
        ("health" = Option<String>, Query, description = "health filter"),
        ("owner" = Option<String>, Query, description = "owner filter"),
        ("pursuer" = Option<String>, Query, description = "pursuer filter"),
        ("order" = Option<String>, Query, description = "order filter"),
        PageQuery),
    responses(
        (status = 200, body = GoalPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespacePath>,
    ApiQuery(query): ApiQuery<ListQuery>,
    page: PageQuery,
) -> Result<Json<GoalPage>, ApiProblem> {
    Ok(Json(
        lorebay_core::list_namespace_goals(
            state.library(),
            &caller,
            Some(&path.namespace),
            query.into(),
            page_options(&page),
        )
        .await?,
    ))
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}", operation_id = "get_goal",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space slug or ID"),
        ("goal" = String, Path, description = "The goal key or ID"),
        ("v" = Option<i64>, Query, description = "A proposal version while Proposed, otherwise a terms version")),
    responses(
        (status = 200, body = GoalRead),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    ApiQuery(query): ApiQuery<GoalVersion>,
) -> Result<Json<GoalRead>, ApiProblem> {
    Ok(Json(
        lorebay_core::get_goal(state.library(), &caller, &path.space, &path.goal, query.v).await?,
    ))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals", operation_id = "set_goal",
    request_body = SetRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.held; space.archived; goal.unit_mismatch; goal.decider_not_allowed; goal.offer_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn set<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<SetRequest>,
) -> Result<(StatusCode, Json<WriteResult<Goal>>), ApiProblem> {
    let space = if key.is_some() {
        lorebay_core::read_space(state.library(), &caller, &path.space)
            .await?
            .id
    } else {
        path.space
    };
    let ids = if key.is_some() {
        vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
    } else {
        Vec::new()
    };
    let keyed = keyed_write(&caller, key, ("POST", GOALS_ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::SetGoal,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let result = write_once(state.library(), call, async |write| {
        let goal = lorebay_core::set_goal(write, &caller, &space, request.into()).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![goal.id])
            .build();
        Ok::<_, ApiProblem>((goal, outcome))
    })
    .await?;
    let goal = match result {
        Written::First(goal) => goal,
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded goal ID"))?;
            lorebay_core::get_goal(state.library(), &caller, &space, &id.to_string(), None)
                .await?
                .goal
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(goal))))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/propose", operation_id = "propose_goal",
    request_body = ProposedGoal,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.held; space.archived; goal.unit_mismatch; goal.decider_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn propose<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ProposedGoal>,
) -> Result<(StatusCode, Json<WriteResult<Goal>>), ApiProblem> {
    let space = if key.is_some() {
        lorebay_core::read_space(state.library(), &caller, &path.space)
            .await?
            .id
    } else {
        path.space
    };
    let ids = if key.is_some() {
        vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
    } else {
        Vec::new()
    };
    let keyed = keyed_write(
        &caller,
        key,
        (
            "POST",
            "/namespaces/{namespace}/spaces/{space}/goals/propose",
            ids,
        ),
        Some(&request),
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ProposeGoal,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let result = write_once(state.library(), call, async |write| {
        let goal = lorebay_core::propose_goal(write, &caller, &space, request).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![goal.id])
            .build();
        Ok::<_, ApiProblem>((goal, outcome))
    })
    .await?;
    let goal = match result {
        Written::First(goal) => goal,
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded goal ID"))?;
            lorebay_core::get_goal(state.library(), &caller, &space, &id.to_string(), None)
                .await?
                .goal
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(goal))))
}
