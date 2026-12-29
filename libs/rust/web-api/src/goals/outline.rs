use std::collections::BTreeMap;

use crate::messages;
use axum::{Json, extract::State};
use lorebay_core::{
    GoalChapterEvent, GoalFinding, GoalOutline, GoalOutlineChapter, GoalOutlineContent,
    GoalOutlineHeader, GoalOutlineInput, GoalOutlineObject, GoalOutlineRound, GoalPlan, GoalRead,
    NewGoalUpdate, NewRoundFound, PlanRevisionDiff, PursuitTarget, TaskResult, TaskVerdict,
};
use lorebay_core::{GoalOutlineText, GoalOutlineTextInput};
use lorebay_http::ApiTime;
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::GoalPath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::page_argument;
use crate::person_requests::PersonRequestResponse;
use crate::problems::ApiProblem;
use crate::task_outline::OutlineOrderParam;
use crate::tasks::{
    DecisionResponse, SpaceTaskSummaryResponse, TaskResultResponse, TaskVerdictResponse,
    outline_form,
};
use crate::times::api_time;

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum GoalOutlineAnswer {
    Text(GoalOutlineText),
    Typed(Box<GoalOutlineResponse>),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalOutlineResponse {
    kind: GoalKind,
    #[schema(value_type=String,format="uuid")]
    id: Uuid,
    key: String,
    /// An opaque event position for typed `since` reads, not a text revision.
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    header: Option<Header>,
    chapters: Vec<GoalOutlineChapter>,
    objects: Vec<Object>,
    next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum GoalKind {
    Goal,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Header {
    goal: GoalRead,
    plan: Option<GoalPlan>,
    requests: Vec<PersonRequestResponse>,
    request_links: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Object {
    #[schema(value_type=String,format="uuid")]
    id: Uuid,
    chapter: i64,
    at: ApiTime,
    /// `round`, `finding`, `plan_revision`, `update`, `request`, `outcome`, `request_link`, `result`, `task`, or a goal history event kind.
    kind: String,
    record: Record,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
enum Record {
    Event(GoalChapterEvent),
    Finding(Box<GoalFinding>),
    PlanRevision {
        number: i64,
        base: i64,
        reason: String,
        round_cap: Option<i64>,
        diff: PlanRevisionDiff,
    },
    Request(Box<PersonRequestResponse>),
    RequestLink(String),
    Result {
        task_id: String,
        task_key: String,
        by: String,
        version: i64,
        result: Box<TaskResultResponse>,
        verdicts: Vec<TaskVerdictResponse>,
        used_at: Option<ApiTime>,
    },
    Round(Round),
    Task(Box<SpaceTaskSummaryResponse>),
    Update {
        report: Box<NewGoalUpdate>,
        #[schema(value_type=Option<String>,format="uuid")]
        spend_report_id: Option<Uuid>,
        by: String,
        added_after_close: bool,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Round {
    number: i64,
    headline: String,
    plan_read_back: Option<String>,
    by: String,
    decisions: BTreeMap<String, DecisionResponse>,
    found: Vec<NewRoundFound>,
}

impl TryFrom<GoalOutline> for GoalOutlineResponse {
    type Error = ApiProblem;
    fn try_from(outline: GoalOutline) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: GoalKind::Goal,
            id: outline.id,
            key: outline.key,
            revision: outline.revision,
            header: outline.header.map(TryInto::try_into).transpose()?,
            chapters: outline.chapters,
            objects: outline
                .objects
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            next_cursor: outline.next_cursor,
        })
    }
}
impl TryFrom<GoalOutlineHeader> for Header {
    type Error = ApiProblem;
    fn try_from(h: GoalOutlineHeader) -> Result<Self, Self::Error> {
        Ok(Self {
            goal: h.goal,
            plan: h.plan,
            requests: h
                .requests
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            request_links: h.request_links,
        })
    }
}
impl From<GoalOutlineRound> for Round {
    fn from(r: GoalOutlineRound) -> Self {
        Self {
            number: r.number,
            headline: r.headline,
            plan_read_back: r.plan_read_back,
            by: r.by,
            decisions: r
                .decisions
                .into_iter()
                .map(|(key, value)| (key, value.into()))
                .collect(),
            found: r.found,
        }
    }
}
impl TryFrom<GoalOutlineObject> for Object {
    type Error = ApiProblem;
    fn try_from(o: GoalOutlineObject) -> Result<Self, Self::Error> {
        let kind = kind(&o.content).to_owned();
        Ok(Self {
            id: o.id,
            chapter: o.chapter,
            at: api_time(o.at)?,
            kind,
            record: o.content.try_into()?,
        })
    }
}

impl TryFrom<GoalOutlineContent> for Record {
    type Error = ApiProblem;
    fn try_from(content: GoalOutlineContent) -> Result<Self, Self::Error> {
        Ok(match content {
            GoalOutlineContent::Event(e) => Self::Event(*e),
            GoalOutlineContent::Finding(f) => Self::Finding(f),
            GoalOutlineContent::Outcome(r) | GoalOutlineContent::Request(r) => {
                Self::Request(Box::new((*r).try_into()?))
            }
            GoalOutlineContent::PlanRevision {
                number,
                base,
                reason,
                round_cap,
                diff,
            } => plan_record(number, base, reason, round_cap, diff),
            GoalOutlineContent::RequestLink(k) => Self::RequestLink(k),
            GoalOutlineContent::Result {
                task_id,
                task_key,
                by,
                version,
                result,
                verdicts,
                used_at,
            } => result_record(
                (task_id, task_key, by, version),
                (*result, verdicts, used_at),
            )?,
            GoalOutlineContent::Round(r) => Self::Round((*r).into()),
            GoalOutlineContent::Task(t) => Self::Task(Box::new((*t).try_into()?)),
            GoalOutlineContent::Update {
                report,
                by,
                spend_report_id,
                added_after_close,
            } => Self::Update {
                report,
                by,
                spend_report_id,
                added_after_close,
            },
        })
    }
}

fn kind(content: &GoalOutlineContent) -> &str {
    match content {
        GoalOutlineContent::Event(e) => &e.kind,
        GoalOutlineContent::Finding(_) => "finding",
        GoalOutlineContent::Outcome(_) => "outcome",
        GoalOutlineContent::PlanRevision { .. } => "plan_revision",
        GoalOutlineContent::Request(_) => "request",
        GoalOutlineContent::RequestLink(_) => "request_link",
        GoalOutlineContent::Result { .. } => "result",
        GoalOutlineContent::Round(_) => "round",
        GoalOutlineContent::Task(_) => "task",
        GoalOutlineContent::Update { .. } => "update",
    }
}

fn plan_record(
    number: i64,
    base: i64,
    reason: String,
    round_cap: Option<i64>,
    diff: PlanRevisionDiff,
) -> Record {
    Record::PlanRevision {
        number,
        base,
        reason,
        round_cap,
        diff,
    }
}

fn result_record(
    (task_id, task_key, by, version): (String, String, String, i64),
    (result, verdicts, used_at): (TaskResult, Vec<TaskVerdict>, Option<ApiTime>),
) -> Result<Record, ApiProblem> {
    Ok(Record::Result {
        task_id,
        task_key,
        by,
        version,
        result: Box::new(result.try_into()?),
        verdicts: verdicts
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?,
        used_at,
    })
}

/// Returns typed goal records in chapter and kind order. Every change page replaces the header and live heading.
/// Skipped weeks appear on a full read; changes to names, membership, erased records, taken-back decisions,
/// tasks moved into or out of the goal, deleted tasks or an expired event window require reading the outline again.
#[utoipa::path(get, path="/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/outline", operation_id="get_goal_outline",
    params(("namespace"=String,Path),("space"=String,Path),("goal"=String,Path),
    ("chapter"=Option<i64>,Query,description="Read one chapter; cannot be combined with since"),
    ("text"=Option<bool>,Query,description="true gives bounded text without since, limit or cursor"),
    ("round"=Option<i64>,Query,description="With text=true, read one uncut round, without chapter"),
    ("part"=Option<i64>,Query,description="With text=true, read a part; later parts require revision"),
    ("revision"=Option<String>,Query,description="Text content revision, distinct from since. Waiting-only parts survive new rounds; closed chapter and round parts survive unrelated writes. Read every part before acting."),
    ("order"=Option<OutlineOrderParam>,Query,description="oldest by default; newest reverses chapters and records within each kind"),
    ("since"=Option<String>,Query,description="Return only changes after this opaque typed event position"),
    ("limit"=Option<u64>,Query,description="Records and headings per page; defaults to the configured list size"),
    ("cursor"=Option<String>,Query,description="Continue with the first page's revision; concurrent inserts can wait until the next since read")),
    responses(
        (status=200,body=GoalOutlineAnswer),
        (status=400,description="validation.malformed",body=ProblemDocument,content_type="application/problem+json"),
        (status=401,description="auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended",body=ProblemDocument,content_type="application/problem+json",headers(("WWW-Authenticate"=String,description="Bearer"))),
        (status=402,description="A refusal's own code for a limit",body=ProblemDocument,content_type="application/problem+json"),
        (status=403,description="agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule",body=ProblemDocument,content_type="application/problem+json"),
        (status=404,description="not_found.generic",body=ProblemDocument,content_type="application/problem+json"),
        (status=422,description="validation.failed",body=ProblemDocument,content_type="application/problem+json"),
        (status=500,description="server.internal",body=ProblemDocument,content_type="application/problem+json"),
        (status=501,description="server.feature_unsupported",body=ProblemDocument,content_type="application/problem+json"),
        (status=503,description="server.timeout",body=ProblemDocument,content_type="application/problem+json",headers(("Retry-After"=u64,description="Seconds before retrying")))
    ))]
pub(crate) async fn outline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    ApiQuery(query): ApiQuery<Vec<(String, String)>>,
) -> Result<Json<GoalOutlineAnswer>, ApiProblem> {
    let target = PursuitTarget {
        path_space: Some(&path.space),
        goal_id: &path.goal,
    };
    let as_text = match outline_form(&query, &["round", "part", "revision"]) {
        Ok(value) => value,
        Err(field) => {
            lorebay_core::get_goal_outline(
                state.library(),
                &caller,
                target,
                GoalOutlineInput::builder().build(),
            )
            .await?;
            return Err(ApiProblem::invalid(
                field,
                "invalid",
                message!(
                    messages,
                    "web-api-validation-failed-outline-argument",
                    field = lorebay_messages::Value::Text(field.into())
                ),
            ));
        }
    };
    if as_text {
        let input = GoalOutlineTextInput::builder()
            .chapter(page_argument(&query, "chapter"))
            .round(page_argument(&query, "round"))
            .part(page_argument(&query, "part"))
            .revision(page_argument(&query, "revision"))
            .order(page_argument(&query, "order"))
            .build();
        return Ok(Json(GoalOutlineAnswer::Text(
            lorebay_core::read_goal_outline_text(state.library(), &caller, target, input).await?,
        )));
    }
    let input = GoalOutlineInput::builder()
        .chapter(page_argument(&query, "chapter"))
        .order(page_argument(&query, "order"))
        .since(page_argument(&query, "since"))
        .limit(page_argument(&query, "limit"))
        .cursor(page_argument(&query, "cursor"))
        .build();
    let outline = lorebay_core::get_goal_outline(
        state.library(),
        &caller,
        PursuitTarget {
            path_space: Some(&path.space),
            goal_id: &path.goal,
        },
        input,
    )
    .await?;
    Ok(Json(GoalOutlineAnswer::Typed(Box::new(
        outline.try_into()?,
    ))))
}
