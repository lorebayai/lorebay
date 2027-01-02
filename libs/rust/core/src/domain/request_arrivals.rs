use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_http::ApiTime;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{
    agent_arrival, agent_arrival_ack::Model as AckModel, space_agent_approval, space_agent_file,
    space_goal, space_goal_plan, space_goal_pursuit, space_knowledge_proposal,
    space_member_suggestion, space_person_request, space_request_assignment, space_request_hold,
    space_request_relay, space_task, space_task_result, space_task_verdict,
};
use crate::operation::{ArrivalRoute, OperationHandle, object_refs};
use crate::repository::{
    AckSessionKey, AgentApprovalRepository, AgentArrivalRepository, AgentFileReportRepository,
    AgentFileRepository, GoalCheckRepository, GoalFindingRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRepository, KnowledgeProposalRepository, MemberRepository,
    PersonRequestRepository, RequestAssignmentRepository, RequestHoldRepository,
    RequestRelayRepository, SpaceSlugRepository, TaskRepository, TaskResultRepository,
    TaskVerdictRepository, WaitingRequestRepository, unique_uuids,
};
use crate::{
    ActorChannel, CallContext, CallOperation, CallTarget, Caller, LibrarySettings, LibraryState,
    PluginSuggestion, RequestAudience, ServerWordsInput, TargetKind, TaskPluginOfferRequest, Write,
    read_roles_in_spaces,
};

use super::agent_departure::SPACE_ARCHIVED_REASON;
use super::agent_file_stores::file_scopes;
use super::agent_names::{agent_names, agent_names_for_caller};
use super::agent_only;
use super::agent_waiting::{
    allow_waiting_space_policy, readable_waiting_spaces, waiting_words_input,
};
use super::goals::named_agents;
use super::live::{ReadRecord, readable_live_tasks, readable_records};
use super::people::people_names;
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::person_requests::is_approved_archive;
use super::request_arrivals_format::{
    ArrivalLookups, FlippedCheck, format_acceptance, format_answer, format_blocker_removed,
    format_cancellation, format_check_flipped, format_goal_achieved, format_goal_changed,
    format_goal_dropped, format_goal_not_yet, format_goal_ready, format_goal_reopened,
    format_goal_returned, format_handoff, format_link_reported, format_not_in_plan,
    format_plan_result, format_pursuit_released, format_readable_request, format_sent_back,
    format_taken_back, format_unreadable_request, format_upstream_canceled, format_withdrawal,
};
use super::request_decide::live_database_now;
use super::request_not_me::{apply_due_void, apply_offer_void_meta};
use super::space_files::FileVisibility;
use super::space_news::{NewsMark, NewsMoment, answer_space_news};
use super::{PersonRequestError, PersonRequestListItem, PersonRequestPerson, SpaceNews};

/// The most arrival IDs a session start hands out and a `told` value accepts.
// Not a setting: a server behind the same address accepting fewer would refuse another's proof.
pub const TOLD_ARRIVALS_LIMIT: usize = 100;

/// The arrival kind that names a finding in `source_id`.
const CHECK_FLIPPED: &str = "check_flipped";

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArrivalItem {
    pub id: String,
    pub kind: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The request's or task's short link outside a shared channel.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_link: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    pub at: ApiTime,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_on: Option<PersonRequestPerson>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_kind: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArrivalsList {
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub updates_due: Vec<super::goals::GoalUpdateDue>,
    pub items: Vec<ArrivalItem>,
    /// Others' work in the Session's space, only where it was asked for.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<SpaceNews>,
    /// The agent's last-space departure reason and any once-only Question removal notice, where the endpoint asks for it.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// Whether to include others' work in an MCP tool response's arrivals.
#[derive(Clone, Copy, Debug)]
pub enum ToolArrivalNews {
    Include,
    Omit,
}

#[derive(Clone, Debug)]
pub(crate) struct NewArrival {
    pub space_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub kind: &'static str,
    pub request_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub source_id: Option<Uuid>,
    pub actor_person_id: Option<Uuid>,
    pub not_yet_reason: Option<String>,
    pub captured_target: Option<(Uuid, String)>,
    pub version: Option<i64>,
    pub created_at: DateTimeWithTimeZone,
}

impl NewArrival {
    pub(super) fn handoff(
        (space_id, agent_id): (Option<Uuid>, Uuid),
        request_id: Uuid,
        task_id: Option<Uuid>,
        assignment_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: Some(agent_id),
            person_id: None,
            kind: "handoff",
            request_id: Some(request_id),
            task_id,
            source_id: Some(assignment_id),
            actor_person_id: None,
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }

    pub(super) fn answer(
        (space_id, agent_id): (Option<Uuid>, Uuid),
        (request_id, task_id): (Uuid, Option<Uuid>),
        source_id: Option<Uuid>,
        actor_person_id: Option<Uuid>,
        (created_at, version): (DateTimeWithTimeZone, Option<i64>),
    ) -> Self {
        Self {
            space_id,
            agent_id: Some(agent_id),
            person_id: None,
            kind: "answer",
            request_id: Some(request_id),
            task_id,
            source_id,
            actor_person_id,
            not_yet_reason: None,
            captured_target: None,
            version,
            created_at,
        }
    }

    pub(super) fn cancellation(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        actor_person_id: Option<Uuid>,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "cancellation",
            request_id: None,
            task_id: Some(task_id),
            source_id: None,
            actor_person_id,
            not_yet_reason: None,
            captured_target: target_session,
            version: None,
            created_at,
        }
    }

    pub(super) fn archive_cancellation(
        (space, agent): (Uuid, Uuid),
        task_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            source_id: Some(space),
            ..Self::cancellation((space, agent), task_id, None, None, created_at)
        }
    }

    pub(super) fn upstream_canceled(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        blocker_id: Uuid,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "upstream_canceled",
            request_id: None,
            // The write holds the blocker's row; the foreign key on the blocked one would deadlock.
            task_id: Some(blocker_id),
            source_id: Some(task_id),
            actor_person_id: None,
            not_yet_reason: None,
            captured_target: target_session,
            version: None,
            created_at,
        }
    }

    pub(super) fn blocker_removed(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        blocker_id: Uuid,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "blocker_removed",
            request_id: None,
            task_id: Some(task_id),
            source_id: Some(blocker_id),
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }

    pub(super) fn acceptance(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        version: i64,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "acceptance",
            request_id: None,
            task_id: Some(task_id),
            source_id: None,
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: Some(version),
            created_at,
        }
    }

    pub(super) fn goal_changed(
        (space_id, agent_id): (Uuid, Uuid),
        (task_id, goal_id, goal_version): (Uuid, Uuid, i64),
        actor_person_id: Option<Uuid>,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "goal_changed",
            request_id: None,
            task_id: Some(task_id),
            source_id: Some(goal_id),
            actor_person_id,
            not_yet_reason: None,
            captured_target: target_session,
            version: Some(goal_version),
            created_at,
        }
    }

    pub(super) fn goal_ended(
        (kind, task_id, goal_id): (&'static str, Uuid, Uuid),
        (space_id, agent_id): (Uuid, Uuid),
        actor_person_id: Option<Uuid>,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind,
            request_id: None,
            task_id: Some(task_id),
            source_id: Some(goal_id),
            actor_person_id,
            not_yet_reason: None,
            captured_target: target_session,
            version: None,
            created_at,
        }
    }

    /// Tells an agent about a goal, naming the pursuit or the goal itself in place of a task.
    pub(super) fn pursuit_notice(
        kind: &'static str,
        (space_id, agent_id): (Uuid, Uuid),
        (source_id, goal_version): (Uuid, Option<i64>),
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind,
            request_id: None,
            task_id: None,
            source_id: Some(source_id),
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: goal_version,
            created_at,
        }
    }

    pub(super) fn goal_acknowledged(
        pursuit: (Uuid, Uuid),
        (pursuit_id, request): (Uuid, Uuid),
        actor: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            request_id: Some(request),
            ..Self::pursuit_notice(
                "goal_acknowledged",
                pursuit,
                (pursuit_id, None),
                actor,
                created_at,
            )
        }
    }

    pub(super) fn goal_answered(
        pursuit: (Uuid, Uuid),
        (pursuit_id, request): (Uuid, Uuid),
        actor: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            request_id: Some(request),
            ..Self::pursuit_notice(
                "goal_answered",
                pursuit,
                (pursuit_id, None),
                actor,
                created_at,
            )
        }
    }

    /// Tells the pursuing agent of a Not yet, keeping a goal-backed reason with the notice.
    pub(super) fn goal_not_yet(
        pursuit: (Uuid, Uuid),
        (pursuit_id, request_id, reason): (Uuid, Option<Uuid>, String),
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        let source = (pursuit_id, None);
        Self {
            request_id,
            not_yet_reason: request_id.is_none().then_some(reason),
            ..Self::pursuit_notice("goal_not_yet", pursuit, source, actor_person_id, created_at)
        }
    }

    /// Tells the pursuing agent that every check passes independently and the goal is ready to confirm.
    pub(super) fn goal_ready(
        pursuit: (Uuid, Uuid),
        pursuit_id: Uuid,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self::pursuit_notice(
            "goal_ready",
            pursuit,
            (pursuit_id, None),
            actor_person_id,
            created_at,
        )
    }

    /// Tells a goal's pursuing agent a check changed state, naming the finding in place of a task.
    pub(super) fn check_flipped(
        (space_id, agent_id): (Uuid, Uuid),
        finding_id: Uuid,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self::pursuit_notice(
            "check_flipped",
            (space_id, agent_id),
            (finding_id, None),
            actor_person_id,
            created_at,
        )
    }

    /// Tells a goal's pursuing agent that a planned task ended Done.
    pub(super) fn plan_result(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "plan_result",
            request_id: None,
            task_id: Some(task_id),
            source_id: None,
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }

    /// Tells a task's agent that a plan revision left out its working or waiting task.
    pub(super) fn not_in_plan(
        (space_id, agent_id): (Uuid, Uuid),
        (task_id, plan_id): (Uuid, Uuid),
        actor_person_id: Uuid,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "not_in_plan",
            request_id: None,
            task_id: Some(task_id),
            source_id: Some(plan_id),
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: target_session,
            version: None,
            created_at,
        }
    }

    /// Tells the recording agent once that a person cannot open a link record.
    pub(super) fn link_reported(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        file_id: Uuid,
        actor_person_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "link_reported",
            request_id: None,
            task_id: Some(task_id),
            source_id: Some(file_id),
            actor_person_id: Some(actor_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }

    fn withdrawal(
        (space_id, agent_id): (Option<Uuid>, Uuid),
        request_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: Some(agent_id),
            person_id: None,
            kind: "withdrawal",
            request_id: Some(request_id),
            // A task's route would hold the words back until the agent claims it again.
            task_id: None,
            source_id: None,
            actor_person_id: None,
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }

    pub(super) fn request(
        space_id: Option<Uuid>,
        person_id: Uuid,
        request_id: Uuid,
        task_id: Option<Uuid>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: None,
            person_id: Some(person_id),
            kind: "request",
            request_id: Some(request_id),
            task_id,
            source_id: None,
            actor_person_id: None,
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at,
        }
    }
}

/// Tells a request's asking agent of its withdrawal, unless that agent's own write made it.
pub(super) fn queue_withdrawal(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    now: DateTimeWithTimeZone,
) {
    let own = write.caller().and_then(Caller::agent_id);
    let Some(agent) = row
        .requester_agent_id
        .filter(|&agent| row.kind != "agent_join" && own != Some(agent))
    else {
        return;
    };
    let item = NewArrival::withdrawal((row.space_id, agent), row.id, now);
    write.queue_arrival(row.tenant_id, item);
}

/// Tells a request's asking agent and the relaying agent that a relayed decision on it was taken
/// back, also where an agent's own write took it back.
pub(super) fn queue_taken_back(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    (decision, relay_agent): (Uuid, Uuid),
    actor: Uuid,
    at: DateTimeWithTimeZone,
) {
    let ask_task = row.from_task_id.filter(|_| row.take_option_id.is_none());
    let mut recipients = Vec::new();
    if let Some(agent) = row.requester_agent_id {
        recipients.push((agent, ask_task));
    }
    if !recipients.iter().any(|(agent, _)| *agent == relay_agent) {
        recipients.push((relay_agent, None));
    }
    for (agent, task) in recipients {
        let target = (row.space_id, agent);
        let source = (row.id, task);
        let answer = NewArrival::answer(target, source, Some(decision), Some(actor), (at, None));
        let item = NewArrival {
            kind: "not_me",
            ..answer
        };
        write.queue_arrival(row.tenant_id, item);
    }
}

pub(super) fn queue_verdict_taken_back(
    write: &mut Write<'_>,
    (task, result): (&space_task::Model, &space_task_result::Model),
    (decision, actor): (Uuid, Uuid),
    at: DateTimeWithTimeZone,
) {
    write.queue_arrival(
        task.tenant_id,
        NewArrival {
            space_id: Some(task.space_id),
            agent_id: Some(result.agent_id),
            person_id: None,
            kind: "not_me",
            request_id: None,
            task_id: Some(task.id),
            source_id: Some(decision),
            actor_person_id: Some(actor),
            not_yet_reason: None,
            captured_target: None,
            version: Some(result.version),
            created_at: at,
        },
    );
}

/// Lists arrivals strictly after `seen` (or the session's stored watermark) without advancing the watermark past returned items.
pub async fn list_arrivals(
    state: &LibraryState,
    caller: &Caller,
    seen: Option<&str>,
) -> Result<ArrivalsList, PersonRequestError> {
    let seen = seen.map(parse_seen_uuid).transpose()?;
    read_session_arrivals(state, caller, (ArrivalDelivery::Seen(seen), None)).await
}

/// `list_arrivals` with others' work, for an agent asking what arrived or its person's prompt.
pub async fn list_arrivals_with_news(
    state: &LibraryState,
    caller: &Caller,
    seen: Option<&str>,
) -> Result<ArrivalsList, PersonRequestError> {
    let seen = seen.map(parse_seen_uuid).transpose()?;
    let delivery = ArrivalDelivery::Seen(seen);
    read_session_arrivals(state, caller, (delivery, Some(NewsMoment::Fetch))).await
}

/// Reads and immediately acknowledges arrivals for an ordinary MCP tool response.
pub async fn deliver_ordinary_arrivals(
    state: &LibraryState,
    caller: &Caller,
) -> Result<ArrivalsList, PersonRequestError> {
    read_session_arrivals(state, caller, (ArrivalDelivery::Ordinary, None)).await
}

/// `deliver_ordinary_arrivals` with others' work, for the answer to an MCP tool.
pub async fn deliver_ordinary_arrivals_with_news(
    state: &LibraryState,
    caller: &Caller,
) -> Result<ArrivalsList, PersonRequestError> {
    let moment = Some(NewsMoment::Answer);
    read_session_arrivals(state, caller, (ArrivalDelivery::Ordinary, moment)).await
}

/// Delivers ordinary arrivals and claims an eligible offer on the same writer.
pub async fn deliver_arrivals_after_tool(
    state: &LibraryState,
    caller: &Caller,
    news: ToolArrivalNews,
    offer: Option<TaskPluginOfferRequest<'_>>,
) -> Result<(ArrivalsList, Option<PluginSuggestion>), PersonRequestError> {
    let moment = match news {
        ToolArrivalNews::Include => Some(NewsMoment::Answer),
        ToolArrivalNews::Omit => None,
    };
    deliver_session_arrivals(state, caller, (ArrivalDelivery::Ordinary, moment), offer).await
}

/// Opens a session at the current stream position without changing an existing cursor.
pub async fn open_session_cursor(
    write: &mut crate::Write<'_>,
    caller: &Caller,
) -> Result<(), DbErr> {
    let Some(agent) = caller.agent_id() else {
        return Ok(());
    };
    let key = session_key_of(caller, agent)?;
    let now = stored_time(
        write
            .now_millis()
            .map_err(|error| DbErr::Custom(error.to_string()))?,
    )?;
    AgentArrivalRepository::builder()
        .connection(write.transaction())
        .build()
        .open_ack(key, now)
        .await
}

pub(super) async fn session_cursor_is_open(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: Uuid,
) -> Result<bool, DbErr> {
    AgentArrivalRepository::builder()
        .connection(transaction)
        .build()
        .has_ack(session_key_of(caller, agent)?)
        .await
}

/// The arrival IDs of a `told` value, refused unless it is 1 to `TOLD_ARRIVALS_LIMIT` of them.
pub fn parse_told_arrivals(raw: &str) -> Result<Vec<Uuid>, PersonRequestError> {
    raw.split(',')
        .map(parse_arrival_id)
        .collect::<Option<Vec<_>>>()
        .filter(|ids| ids.len() <= TOLD_ARRIVALS_LIMIT)
        .ok_or_else(|| PersonRequestError::Validation {
            field: "told",
            detail: agent_only(format!(
                "Send at most {TOLD_ARRIVALS_LIMIT} arrival IDs a session start returned, \
                 separated by commas."
            )),
        })
}

/// Marks those of `ids` that are the agent's own returns and declines as told. A failure is only
/// logged, as a later session start then names their tasks again.
pub async fn mark_arrivals_told(state: &LibraryState, caller: &Caller, ids: &[Uuid]) {
    if let Err(error) = save_told_arrivals(state, caller, ids).await {
        tracing::warn!(%error, "Could not mark arrivals as told");
    }
}

/// Records the request floor of the Part 4 snapshot without advancing the seen position. An MCP
/// start also keeps the `named` return and decline arrivals until an answer shows it arrived.
pub async fn record_session_start_floor(
    state: &LibraryState,
    caller: &Caller,
    floor_seq: i64,
    named: &[Uuid],
) -> Result<(), PersonRequestError> {
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            super::space_access::check_active_person(write.handle(), caller).await?;
            record_session_start_floor_in(write, caller, floor_seq, named).await?;
            write.finish_without_record();
            Ok::<_, PersonRequestError>(())
        })
        .await
}

pub(super) async fn record_session_start_floor_in(
    write: &mut crate::Write<'_>,
    caller: &Caller,
    floor_seq: i64,
    named: &[Uuid],
) -> Result<(), PersonRequestError> {
    open_session_cursor(write, caller).await?;
    let key = session_key_of(caller, require_stored_id(caller.agent()?)?)?;
    let repo = AgentArrivalRepository::builder()
        .connection(write.transaction())
        .build();
    let ack = required_ack(&repo, key).await?;
    // Only an MCP call shows that the agent read its start; the plugin says so itself.
    let named = (caller.channel == Some(ActorChannel::Mcp)).then(|| unique_uuids(named));
    let now = stored_time(write.now_millis()?)?;
    repo.advance_request_floor(ack, (floor_seq, named.as_deref()), now)
        .await?;
    Ok(())
}

#[derive(Clone, Copy)]
enum ArrivalDelivery {
    Ordinary,
    Seen(Option<Uuid>),
}

struct RenderedArrivals {
    items: Vec<ArrivalItem>,
    max_seq: Option<i64>,
    acknowledge_ids: Vec<Uuid>,
}

struct ArrivalContext {
    agent_id: Uuid,
    person_id: Uuid,
    audience: RequestAudience,
    concealed: bool,
    now: DateTime<Utc>,
    words_input: ServerWordsInput,
    allowed_agent_spaces: HashSet<Uuid>,
    join_answer_spaces: HashSet<Uuid>,
    withdrawal_spaces: HashSet<Uuid>,
    archive_notice_spaces: HashSet<Uuid>,
    eligible_sponsor_spaces: HashSet<Uuid>,
    readable_waiting_spaces: HashSet<Uuid>,
}

#[derive(Default)]
struct LoadedLookups {
    suggestions: HashMap<Uuid, space_member_suggestion::Model>,
    suggestion_reads: HashMap<Uuid, super::Suggestion>,
    names: HashMap<String, String>,
    space_slugs: HashMap<Uuid, String>,
    tasks: HashMap<Uuid, space_task::Model>,
    files: HashMap<Uuid, space_agent_file::Model>,
    active_reports: HashSet<(Uuid, Uuid)>,
    readable_files: HashSet<Uuid>,
    goals: HashMap<Uuid, space_goal::Model>,
    plans: HashMap<Uuid, space_goal_plan::Model>,
    pursuits: HashMap<Uuid, space_goal_pursuit::Model>,
    flips: HashMap<Uuid, FlippedCheck>,
    requests: HashMap<Uuid, space_person_request::Model>,
    assignments: HashMap<Uuid, space_request_assignment::Model>,
    proposals: HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    stale_entries: HashMap<Uuid, String>,
    duplicates: HashMap<Uuid, String>,
    relays: HashMap<Uuid, space_request_relay::Model>,
    verdicts: HashMap<Uuid, space_task_verdict::Model>,
    result_headlines: HashMap<Uuid, String>,
    agents: HashMap<Uuid, String>,
    plan_agents: HashMap<Uuid, String>,
    expired_picks: HashSet<Uuid>,
    pending_approvals: HashSet<Uuid>,
    projected_requests: HashMap<Uuid, PersonRequestListItem>,
    /// The tasks that rows name and the reader can read.
    readable_links: HashSet<Uuid>,
}

async fn read_session_arrivals(
    state: &LibraryState,
    caller: &Caller,
    (delivery, moment): (ArrivalDelivery, Option<NewsMoment>),
) -> Result<ArrivalsList, PersonRequestError> {
    let (arrivals, _) = deliver_session_arrivals(state, caller, (delivery, moment), None).await?;
    Ok(arrivals)
}

async fn deliver_session_arrivals(
    state: &LibraryState,
    caller: &Caller,
    (delivery, moment): (ArrivalDelivery, Option<NewsMoment>),
    offer: Option<TaskPluginOfferRequest<'_>>,
) -> Result<(ArrivalsList, Option<PluginSuggestion>), PersonRequestError> {
    let ids = (
        require_stored_id(caller.agent()?)?,
        require_stored_id(caller.person_id())?,
    );
    let (items, ack, began, suggestion, updates_due) = state
        .run_write(async |write| {
            let (items, ack, began) = read_arrivals_on(state, write, caller, delivery, ids).await?;
            let suggestion = match offer {
                Some(offer) => {
                    state
                        .take_task_plugin_offer(write.transaction(), caller, offer)
                        .await?
                }
                None => None,
            };
            let updates_due =
                match super::goals::goal_updates_due_in(state, write.handle(), caller).await {
                    Ok(due) => due,
                    Err(error) => {
                        tracing::warn!(%error, "Could not read goal update notices");
                        Vec::new()
                    }
                };
            write.finish_without_record();
            Ok::<_, PersonRequestError>((items, ack, began, suggestion, updates_due))
        })
        .await?;
    if matches!(moment, Some(NewsMoment::Answer)) {
        confirm_session_start(state, caller, &ack).await;
    }
    let news = match moment {
        // Boxed, or callers' futures grow past the default test stack.
        Some(moment) => Box::pin(answer_space_news(state, caller, &ack, (moment, began))).await,
        None => None,
    };
    let arrivals = ArrivalsList {
        updates_due,
        items,
        news,
        notice: None,
    };
    Ok((arrivals, suggestion))
}

async fn read_arrivals_on(
    state: &LibraryState,
    write: &mut Write<'_>,
    caller: &Caller,
    delivery: ArrivalDelivery,
    (agent_id, person_id): (Uuid, Uuid),
) -> Result<(Vec<ArrivalItem>, AckModel, i64), PersonRequestError> {
    write.begin_side_write(caller, crate::WriteOperation::RecordSuggestionPickup)?;
    super::space_access::check_active_person(write.handle(), caller).await?;
    allow_arrivals_call(state, write.transaction(), caller).await?;
    open_session_cursor(write, caller).await?;
    let key = session_key_of(caller, agent_id)?;
    // Taken before the row is locked, so that no mark is later than its read.
    let began = write.now_millis()?;
    let now = stored_time(began)?;
    let repo = AgentArrivalRepository::builder()
        .connection(write.transaction())
        .build();
    let mut ack = required_ack(&repo, key).await?;
    let audience = state.request_audience(write.transaction(), caller).await?;
    if let ArrivalDelivery::Seen(Some(id)) = delivery {
        ack = acknowledge_session(
            &repo,
            key,
            (person_id, id),
            ack,
            (now, audience == RequestAudience::SharedChannel),
        )
        .await?;
    }
    // READ COMMITTED gives each query a new snapshot; both scopes must cover one prefix.
    let bounds = (ack.seen_seq, repo.max_seq(key.tenant_id).await?);
    let mut rows = repo.lock_delivery_rows(key, bounds).await?;
    rows.extend(
        repo.audience_rows(key, person_id, bounds, ack.request_floor_seq)
            .await?,
    );
    let named_seq = omit_start_named(&mut rows, ack.start_named.as_ref(), delivery)?;
    let rendered = render_rows(state, write, caller, (agent_id, person_id), rows).await?;
    if matches!(delivery, ArrivalDelivery::Ordinary)
        && let Some(seq) = rendered.max_seq.max(named_seq)
    {
        let repo = AgentArrivalRepository::builder()
            .connection(write.transaction())
            .build();
        ack = repo.advance_ack(ack, seq, now).await?;
        repo.acknowledge_ids(key, &rendered.acknowledge_ids).await?;
    }
    Ok((rendered.items, ack, began))
}

fn omit_start_named(
    rows: &mut Vec<agent_arrival::Model>,
    named: Option<&serde_json::Value>,
    delivery: ArrivalDelivery,
) -> Result<Option<i64>, PersonRequestError> {
    rows.sort_by_key(|row| row.seq);
    let named = named.filter(|_| matches!(delivery, ArrivalDelivery::Ordinary));
    let Some(named) = named else { return Ok(None) };
    let named: HashSet<Uuid> =
        serde_json::from_value(named.clone()).map_err(anyhow::Error::from)?;
    let mut max_seq = None;
    rows.retain(|row| {
        if named.contains(&row.id) {
            max_seq = max_seq.max(Some(row.seq));
            false
        } else {
            true
        }
    });
    Ok(max_seq)
}

/// An answer that isn't a start shows that the agent read what its last MCP start named.
async fn confirm_session_start(state: &LibraryState, caller: &Caller, ack: &AckModel) {
    let Some(named) = ack.start_named.clone() else {
        return;
    };
    match serde_json::from_value::<Vec<Uuid>>(named) {
        Ok(named) => mark_arrivals_told(state, caller, &named).await,
        Err(error) => tracing::warn!(%error, "Could not read the arrivals a start named"),
    }
}

async fn save_told_arrivals(
    state: &LibraryState,
    caller: &Caller,
    ids: &[Uuid],
) -> Result<(), PersonRequestError> {
    let key = session_key_of(caller, require_stored_id(caller.agent()?)?)?;
    let ids = unique_uuids(ids);
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let now = stored_time(write.now_millis()?)?;
            let repo = AgentArrivalRepository::builder()
                .connection(write.transaction())
                .build();
            // The session's row is locked before its arrivals, as everywhere.
            let ack = required_ack(&repo, key).await?;
            repo.mark_sent_back_named(key.tenant_id, key.agent_id, &ids)
                .await?;
            repo.clear_start_named(ack, &ids, now).await?;
            write.finish_without_record();
            Ok::<_, PersonRequestError>(())
        })
        .await
}

/// Saves what a Session was told of others' work, in a short write of its own.
pub(super) async fn save_news_mark(
    state: &LibraryState,
    caller: &Caller,
    (mark, called): (Option<NewsMark>, Option<i64>),
) -> Result<(), PersonRequestError> {
    let key = session_key_of(caller, require_stored_id(caller.agent()?)?)?;
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let repo = AgentArrivalRepository::builder()
                .connection(write.transaction())
                .build();
            let ack = required_ack(&repo, key).await?;
            let read = match mark {
                Some(NewsMark::Heard(space_id, at)) => Some((space_id, stored_time(at)?)),
                Some(NewsMark::Missed(space_id, at)) if ack.news_space_id != Some(space_id) => {
                    Some((space_id, stored_time(at)?))
                }
                Some(NewsMark::Missed(..)) | None => None,
            };
            repo.save_news(ack, read, called.map(stored_time).transpose()?)
                .await?;
            write.finish_without_record();
            Ok::<_, PersonRequestError>(())
        })
        .await
}

async fn required_ack(
    repo: &AgentArrivalRepository<'_, DatabaseTransaction>,
    key: AckSessionKey<'_>,
) -> Result<AckModel, DbErr> {
    repo.lock_ack(key)
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("Arrival cursor is missing".into()))
}

async fn acknowledge_session(
    repo: &AgentArrivalRepository<'_, DatabaseTransaction>,
    key: AckSessionKey<'_>,
    (person, id): (Uuid, Uuid),
    ack: AckModel,
    (now, skip_suggestions): (DateTimeWithTimeZone, bool),
) -> Result<AckModel, DbErr> {
    let Some(seen) = repo.resolve_seen(key, person, id).await? else {
        return Ok(ack);
    };
    if seen.seq <= ack.seen_seq && !repo.is_pending_archive(key, id).await? {
        return Ok(ack);
    }
    repo.acknowledge_upto(key, (ack.seen_seq, seen.seq), skip_suggestions)
        .await?;
    let ack = repo.advance_ack(ack, seen.seq, now).await?;
    Ok(ack)
}

async fn allow_arrivals_call(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), PersonRequestError> {
    state
        .allow_call(
            transaction,
            &CallContext {
                caller,
                operation: CallOperation::Read("list_arrivals"),
                target: CallTarget::None,
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .map_err(PersonRequestError::Caller)
}

async fn render_rows(
    state: &LibraryState,
    write: &mut Write<'_>,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    rows: Vec<agent_arrival::Model>,
) -> Result<RenderedArrivals, PersonRequestError> {
    if rows.is_empty() {
        return Ok(RenderedArrivals {
            items: Vec::new(),
            max_seq: None,
            acknowledge_ids: Vec::new(),
        });
    }
    let handle = write.handle();
    let context = load_context(state, handle, caller, (agent_id, person_id), &rows).await?;
    let mut lookups = load_lookups(state, handle, caller, &context, &rows).await?;
    lookups.readable_links = readable_links(state, handle, caller, (&rows, &lookups.tasks)).await?;
    lookups.readable_files = load_readable_files(state, handle, caller, &lookups.files).await?;
    hide_unreadable_duplicates(state, handle, caller, &mut lookups).await?;
    let filtered = filter_rows(&context, &lookups, rows);
    if filtered.is_empty() {
        return Ok(RenderedArrivals {
            items: Vec::new(),
            max_seq: None,
            acknowledge_ids: Vec::new(),
        });
    }
    lookups.projected_requests = load_projected_requests(
        state,
        handle,
        caller,
        (&context, &filtered, &lookups.requests),
    )
    .await?;
    let zone = state.reader_zone(handle.transaction(), caller).await?;
    load_suggestion_reads((state, caller), write, (&context, &mut lookups), &filtered).await?;
    assemble_items(state.settings(), &context, &lookups, filtered, zone)
}

/// Unlinks a duplicate's target the agent cannot read, so that no decline names it.
async fn hide_unreadable_duplicates(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    lookups: &mut LoadedLookups,
) -> Result<(), PersonRequestError> {
    let targets: Vec<_> = lookups
        .verdicts
        .values()
        .filter_map(|verdict| lookups.tasks.get(&verdict.decline_of_task_id?).cloned())
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    let readable = readable_live_tasks(state, handle.transaction(), Some(caller), &targets).await?;
    for verdict in lookups.verdicts.values_mut() {
        verdict.decline_of_task_id = verdict
            .decline_of_task_id
            .filter(|id| readable.contains(id));
    }
    Ok(())
}

async fn readable_links(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (rows, tasks): (&[agent_arrival::Model], &HashMap<Uuid, space_task::Model>),
) -> Result<HashSet<Uuid>, PersonRequestError> {
    let linked: Vec<_> = rows
        .iter()
        .flat_map(|row| match row.kind.as_str() {
            "acceptance" | "blocker_removed" | "cancellation" | "not_in_plan" | "plan_result"
            | "return" | "upstream_canceled" => [row.task_id, row.source_id],
            "not_me" if row.request_id.is_none() => [row.task_id, None],
            "link_reported" => [row.task_id, None],
            _ => [None, None],
        })
        .flatten()
        .filter_map(|id| tasks.get(&id).cloned())
        .collect();
    if linked.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(readable_live_tasks(state, handle.transaction(), Some(caller), &linked).await?)
}

async fn load_context(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    rows: &[agent_arrival::Model],
) -> Result<ArrivalContext, PersonRequestError> {
    let tx = handle.transaction();
    let now = live_database_now(tx).await?;
    let audience = state.request_audience(tx, caller).await?;
    let concealed = super::request_reads::conceals_request_details(state, tx, caller).await?;
    let agent_name = caller
        .agent
        .as_ref()
        .map_or("", |agent| agent.name.as_str());
    let words_input = waiting_words_input(state.settings(), tx, caller, agent_name).await?;
    let space_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let spaces =
        load_agent_arrival_spaces(state, tx, caller, (agent_id, person_id), &space_ids).await?;
    let archive_spaces = archive_notice_spaces(tx, caller, person_id, (rows, &spaces)).await?;
    let eligible = WaitingRequestRepository::sponsor_spaces_for(
        tx,
        caller.tenant_id.as_str(),
        caller.person_id(),
        None,
    )
    .await?;
    let readable = readable_waiting_spaces(state, tx, caller, "list_arrivals", &eligible).await?;
    Ok(ArrivalContext {
        agent_id,
        person_id,
        audience,
        concealed,
        now,
        words_input,
        allowed_agent_spaces: spaces.active,
        join_answer_spaces: spaces.join_answer,
        withdrawal_spaces: spaces.withdrawal,
        archive_notice_spaces: archive_spaces,
        eligible_sponsor_spaces: eligible.into_iter().collect(),
        readable_waiting_spaces: readable.into_iter().collect(),
    })
}

fn is_archive_cancellation(row: &agent_arrival::Model) -> bool {
    row.kind == "cancellation" && row.source_id.is_some() && row.source_id == row.space_id
}

fn is_archive_answer(row: &agent_arrival::Model, lookups: &LoadedLookups) -> bool {
    row.kind == "answer"
        && row
            .request_id
            .and_then(|id| lookups.requests.get(&id))
            .is_some_and(|request| {
                is_approved_archive(request)
                    && request.space_id == row.space_id
                    && request.requester_agent_id == row.agent_id
            })
}

async fn archive_notice_spaces(
    tx: &DatabaseTransaction,
    caller: &Caller,
    person_id: Uuid,
    (rows, spaces): (&[agent_arrival::Model], &AgentArrivalSpaces),
) -> Result<HashSet<Uuid>, PersonRequestError> {
    let candidates: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "answer" || is_archive_cancellation(row))
        .filter_map(|row| row.space_id)
        .filter(|space| spaces.withdrawal.contains(space))
        .collect();
    let tenant = require_stored_id(&caller.tenant_id)?;
    Ok(read_roles_in_spaces(tx, tenant, person_id, &candidates)
        .await?
        .into_keys()
        .collect())
}

/// The agent's spaces its policy lets it read, by what each still tells it.
#[derive(Default)]
struct AgentArrivalSpaces {
    active: HashSet<Uuid>,
    join_answer: HashSet<Uuid>,
    /// Memberships that may still receive withdrawals and archive notices after departure.
    withdrawal: HashSet<Uuid>,
}

async fn load_agent_arrival_spaces(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    space_ids: &[Uuid],
) -> Result<AgentArrivalSpaces, PersonRequestError> {
    let mut spaces = AgentArrivalSpaces::default();
    if space_ids.is_empty() {
        return Ok(spaces);
    }
    let memberships = MemberRepository::builder()
        .connection(tx)
        .build()
        .agent_memberships(agent_id, space_ids)
        .await?;
    for membership in memberships {
        if membership.account_id != person_id
            || !allow_waiting_space_policy(state, tx, caller, "list_arrivals", membership.space_id)
                .await?
        {
            continue;
        }
        spaces.withdrawal.insert(membership.space_id);
        let active = membership.state == "active";
        if active || matches!(membership.state.as_str(), "pending" | "declined") {
            spaces.join_answer.insert(membership.space_id);
        }
        if active {
            spaces.active.insert(membership.space_id);
        }
    }
    Ok(spaces)
}

async fn load_requests(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
) -> Result<HashMap<Uuid, space_person_request::Model>, PersonRequestError> {
    let request_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&request_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_lookups(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    context: &ArrivalContext,
    rows: &[agent_arrival::Model],
) -> Result<LoadedLookups, PersonRequestError> {
    let tx = handle.transaction();
    let tenant = require_stored_id(&caller.tenant_id)?;
    let suggestions = load_suggestion_rows(tx, rows).await?;
    let mut requests = load_requests(tx, rows).await?;
    let mut tasks = load_tasks(tx, rows, &requests).await?;
    let (files, active_reports) = load_link_reported_files(tx, tenant, rows).await?;
    let verdicts = load_sent_back(tx, (tenant, context.agent_id), rows, &mut tasks).await?;
    let result_headlines = load_plan_result_headlines(tx, rows).await?;
    let pursuits = load_pursuits(tx, rows, &suggestions).await?;
    let plans = load_plans(tx, rows).await?;
    let flips = load_flips((tx, state), caller, rows).await?;
    let goals = load_goals(
        tx,
        rows,
        &requests,
        &suggestions,
        (&pursuits, &flips, &plans),
    )
    .await?;
    let assignments = load_latest_assignments(tx, rows, &requests).await?;
    let (mut proposals, stale_entries) = load_proposals_by_request(tx, rows, &requests).await?;
    let duplicates = load_duplicate_entries(state, tx, caller, &proposals).await?;
    let expired_picks = apply_due_holds(tx, (&mut requests, &mut proposals), context.now).await?;
    let relays = load_relays(tx, tenant, rows, &requests, &proposals).await?;
    let pending_approvals = load_pending_approvals(tx, context.person_id, rows, &requests).await?;
    let (space_slugs, names, (agents, plan_agents)) = load_arrival_labels(
        (tx, caller),
        context,
        rows,
        (&requests, &tasks, &assignments, &proposals),
        (&relays, &plans, &goals),
    )
    .await?;
    Ok(LoadedLookups {
        suggestions,
        names,
        space_slugs,
        tasks,
        files,
        active_reports,
        goals,
        plans,
        pursuits,
        flips,
        requests,
        assignments,
        proposals,
        stale_entries,
        duplicates,
        relays,
        verdicts,
        result_headlines,
        agents,
        plan_agents,
        expired_picks,
        pending_approvals,
        ..Default::default()
    })
}

type ArrivalLabelSources<'a> = (
    &'a HashMap<Uuid, space_person_request::Model>,
    &'a HashMap<Uuid, space_task::Model>,
    &'a HashMap<Uuid, space_request_assignment::Model>,
    &'a HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
);

type ArrivalGoalSources<'a> = (
    &'a HashMap<Uuid, space_request_relay::Model>,
    &'a HashMap<Uuid, space_goal_plan::Model>,
    &'a HashMap<Uuid, space_goal::Model>,
);

type LoadedArrivalLabels = (
    HashMap<Uuid, String>,
    HashMap<String, String>,
    (HashMap<Uuid, String>, HashMap<Uuid, String>),
);

async fn load_arrival_labels(
    (tx, caller): (&DatabaseTransaction, &Caller),
    context: &ArrivalContext,
    rows: &[agent_arrival::Model],
    (requests, tasks, assignments, proposals): ArrivalLabelSources<'_>,
    (relays, plans, goals): ArrivalGoalSources<'_>,
) -> Result<LoadedArrivalLabels, PersonRequestError> {
    let agents = load_arrival_agents(tx, caller, relays, plans).await?;
    let space_slugs =
        load_space_slugs((tx, &caller.tenant_id), context, rows, (requests, tasks)).await?;
    let names = load_people_names(
        tx,
        &caller.tenant_id,
        rows,
        (requests, tasks, assignments, proposals),
        goals,
    )
    .await?;
    Ok((space_slugs, names, agents))
}

async fn load_arrival_agents(
    tx: &DatabaseTransaction,
    caller: &Caller,
    relays: &HashMap<Uuid, space_request_relay::Model>,
    plans: &HashMap<Uuid, space_goal_plan::Model>,
) -> Result<(HashMap<Uuid, String>, HashMap<Uuid, String>), PersonRequestError> {
    let relay_spaces: Vec<_> = relays.values().map(|relay| relay.space_id).collect();
    let agents = agent_names(tx, &unique_uuids(&relay_spaces)).await?;
    let plan_spaces: Vec<_> = plans.values().map(|plan| plan.space_id).collect();
    let plan_agents = agent_names_for_caller(tx, &unique_uuids(&plan_spaces), caller).await?;
    Ok((agents, plan_agents))
}

async fn load_duplicate_entries(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    proposals: &HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
) -> Result<HashMap<Uuid, String>, PersonRequestError> {
    let raw: Vec<_> = proposals
        .values()
        .flatten()
        .filter_map(|p| p.decline_duplicate_of)
        .collect();
    Ok(
        super::person_request_list::duplicate_entries(state, tx, Some(caller), &unique_uuids(&raw))
            .await?
            .into_iter()
            .map(|entry| (entry.id, entry.path))
            .collect(),
    )
}

async fn load_plans(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
) -> Result<HashMap<Uuid, space_goal_plan::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "not_in_plan")
        .filter_map(|row| row.source_id)
        .collect();
    Ok(GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_pursuits(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    suggestions: &HashMap<Uuid, space_member_suggestion::Model>,
) -> Result<HashMap<Uuid, space_goal_pursuit::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| {
            row.task_id.is_none() && is_goal_notice(&row.kind) && row.kind != CHECK_FLIPPED
        })
        .filter_map(|row| row.source_id)
        .chain(suggestions.values().filter_map(|s| s.recipient_pursuit_id))
        .collect();
    Ok(GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&ids))
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_flips(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    rows: &[agent_arrival::Model],
) -> Result<HashMap<Uuid, FlippedCheck>, PersonRequestError> {
    let flipped = || rows.iter().filter(|row| row.kind == CHECK_FLIPPED);
    let ids: Vec<Uuid> = flipped().filter_map(|row| row.source_id).collect();
    let findings = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&ids))
        .await?;
    let checks: Vec<_> = findings.iter().map(|finding| finding.check_id).collect();
    let numbers: HashMap<_, _> = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&checks))
        .await?
        .into_iter()
        .map(|check| (check.id, check.number))
        .collect();
    let spaces: Vec<_> = flipped().filter_map(|row| row.space_id).collect();
    let authors: Vec<_> = findings.iter().filter_map(|row| row.agent_id).collect();
    let (spaces, authors) = (unique_uuids(&spaces), unique_uuids(&authors));
    let agents = named_agents(
        (tx, state),
        &caller.tenant_id,
        &spaces,
        &authors,
        Some(caller),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(findings
        .into_iter()
        .filter_map(|finding| {
            let number = *numbers.get(&finding.check_id)?;
            let agent = finding.agent_id.and_then(|id| agents.get(&id).cloned());
            let flip = FlippedCheck {
                finding,
                number,
                agent,
            };
            Some((flip.finding.id, flip))
        })
        .collect())
}

fn is_goal_notice(kind: &str) -> bool {
    matches!(
        kind,
        CHECK_FLIPPED
            | "goal_achieved"
            | "goal_returned"
            | "goal_changed"
            | "goal_reopened"
            | "goal_dropped"
            | "goal_not_yet"
            | "goal_acknowledged"
            | "goal_answered"
            | "goal_ready"
            | "pursuit_released"
    )
}

/// The goal a notice is about, through its task, or else its finding, pursuit, or the goal itself.
fn notice_goal_id(
    row: &agent_arrival::Model,
    (pursuits, flips, _): GoalSources<'_>,
) -> Option<Uuid> {
    match row.task_id {
        Some(_) => row.source_id,
        None if row.kind == CHECK_FLIPPED => Some(flips.get(&row.source_id?)?.finding.goal_id),
        None => {
            let id = row.source_id?;
            pursuits
                .get(&id)
                .map_or(Some(id), |pursuit| Some(pursuit.goal_id))
        }
    }
}

async fn load_goals(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
    suggestions: &HashMap<Uuid, space_member_suggestion::Model>,
    (pursuits, flips, plans): GoalSources<'_>,
) -> Result<HashMap<Uuid, space_goal::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| is_goal_notice(&row.kind))
        .filter_map(|row| notice_goal_id(row, (pursuits, flips, plans)))
        .chain(plans.values().map(|plan| plan.goal_id))
        .chain(requests.values().filter_map(|row| row.goal_id))
        .chain(suggestions.values().filter_map(|row| row.goal_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(GoalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_relays(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
    proposals: &HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
) -> Result<HashMap<Uuid, space_request_relay::Model>, DbErr> {
    let ids = rows
        .iter()
        .filter_map(|row| {
            let id = row.source_id?;
            if row.kind == "not_me" {
                return Some(id);
            }
            let request = requests
                .get(&row.request_id?)
                .filter(|_| row.kind == "answer")?;
            // A Question or plain Approval decision is worded from its relay, voided or not.
            let missed = match request.kind.as_str() {
                "knowledge" => !proposals.get(&request.id).is_some_and(|list| {
                    list.iter().any(|proposal| {
                        proposal.decision_id == Some(id)
                            || (proposal.id == id && proposal.status == "stale")
                    })
                }),
                kind => matches!(
                    kind,
                    "question" | "approval" | "goal_proposal" | "goal_change"
                ),
            };
            missed.then_some(id)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    Ok(RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, &ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_tasks(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashMap<Uuid, space_task::Model>, DbErr> {
    let task_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.task_id)
        .chain(
            rows.iter()
                .filter(|row| matches!(row.kind.as_str(), "upstream_canceled" | "blocker_removed"))
                .filter_map(|row| row.source_id),
        )
        .chain(requests.values().filter_map(|row| row.from_task_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

/// Loads the return and decline verdicts to word, adding each duplicate's target to `tasks`.
async fn load_sent_back(
    tx: &DatabaseTransaction,
    reader: (Uuid, Uuid),
    rows: &[agent_arrival::Model],
    tasks: &mut HashMap<Uuid, space_task::Model>,
) -> Result<HashMap<Uuid, space_task_verdict::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| matches!(row.kind.as_str(), "return" | "decline"))
        .filter_map(|row| row.source_id)
        .collect();
    let ids = unique_uuids(&ids);
    let mut verdicts = TaskVerdictRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?;
    let untold = untold_voided(tx, reader, &ids).await?;
    verdicts.retain(|row| !untold.contains(&row.id));
    let targets: Vec<Uuid> = verdicts
        .iter()
        .filter_map(|row| row.decline_of_task_id)
        .collect();
    let targets = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&targets))
        .await?;
    tasks.extend(targets.into_iter().map(|row| (row.id, row)));
    Ok(verdicts.into_iter().map(|row| (row.id, row)).collect())
}

/// The voided verdicts among `ids` that stay unsaid. The agent that asked for the review hears a
/// decision that was taken back, and then the taking back.
async fn untold_voided(
    tx: &DatabaseTransaction,
    (tenant, agent_id): (Uuid, Uuid),
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    let mut voided = RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, ids)
        .await?;
    voided.retain(|relay| relay.voided_at.is_some());
    // By the relay's own request: the batch need not hold a row that names it.
    let request_ids: Vec<_> = voided.iter().filter_map(|relay| relay.request_id).collect();
    let asked: HashSet<_> = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&request_ids)
        .await?
        .into_iter()
        .filter(|row| row.requester_agent_id == Some(agent_id))
        .map(|row| row.id)
        .collect();
    voided.retain(|relay| relay.request_id.is_none_or(|id| !asked.contains(&id)));
    Ok(voided.into_iter().map(|relay| relay.id).collect())
}

/// Returns the requests a due pick has answered, and reopens in memory those a due Not me has.
async fn apply_due_holds(
    tx: &DatabaseTransaction,
    (requests, proposals): (
        &mut HashMap<Uuid, space_person_request::Model>,
        &mut HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    ),
    now: DateTime<Utc>,
) -> Result<HashSet<Uuid>, DbErr> {
    let request_ids: Vec<_> = requests.keys().copied().collect();
    let holds = load_holds(tx, &request_ids).await?;
    let due = RequestHoldRepository::builder()
        .connection(tx)
        .build()
        .resolve(holds, now)
        .await?
        .into_iter()
        .filter(|pick| pick.effective.expired_at().is_some());
    let mut picked = HashSet::new();
    for pick in due {
        if pick.hold.kind == "pick" {
            if !requests
                .get(&pick.hold.request_id)
                .is_some_and(|row| row.kind == "question" && row.words_removed)
            {
                picked.insert(pick.hold.request_id);
            }
        } else if let Some(row) = requests.get_mut(&pick.hold.request_id) {
            apply_due_void(row, pick.hold.holder_person_id);
            if let Some(deadline) = pick.effective.expired_at() {
                apply_offer_void_meta(row, deadline, None);
            }
            void_proposals(proposals, &pick.hold);
        }
    }
    Ok(picked)
}

/// A voided Knowledge decision is worded from its relay, as after the job settles it.
fn void_proposals(
    proposals: &mut HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    hold: &space_request_hold::Model,
) {
    for proposal in proposals.get_mut(&hold.request_id).into_iter().flatten() {
        if proposal.decision_id == hold.decision_id {
            proposal.decision_id = None;
        }
    }
}

async fn load_holds(
    tx: &DatabaseTransaction,
    request_ids: &[Uuid],
) -> Result<Vec<space_request_hold::Model>, DbErr> {
    if request_ids.is_empty() {
        return Ok(Vec::new());
    }
    RequestHoldRepository::builder()
        .connection(tx)
        .build()
        .active_for_requests(request_ids)
        .await
        .map(|picks| picks.into_values().collect())
}

async fn load_projected_requests(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (context, rows, requests): (
        &ArrivalContext,
        &[agent_arrival::Model],
        &HashMap<Uuid, space_person_request::Model>,
    ),
) -> Result<HashMap<Uuid, PersonRequestListItem>, PersonRequestError> {
    let readable_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "request")
        .filter_map(|row| row.request_id.and_then(|id| requests.get(&id)))
        .filter(|req| {
            req.space_id
                .is_some_and(|sid| context.readable_waiting_spaces.contains(&sid))
        })
        .cloned()
        .collect();
    if readable_rows.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(project_requests_at(
        (handle, state),
        &caller.tenant_id,
        Some(caller),
        &readable_rows,
        (RequestProjectionMode::ActiveAgentSummary, context.now),
    )
    .await?
    .into_iter()
    .filter_map(|item| Uuid::parse_str(&item.id).ok().map(|id| (id, item)))
    .collect())
}

async fn load_latest_assignments(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashMap<Uuid, space_request_assignment::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "handoff")
        .filter_map(|row| row.request_id)
        .filter(|id| requests.contains_key(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = RequestAssignmentRepository::builder()
        .connection(tx)
        .build()
        .for_requests(&ids)
        .await?;
    let mut latest = HashMap::new();
    for item in list {
        latest.insert(item.request_id, item);
    }
    Ok(latest)
}

type ProposalsAndStaleEntries = (
    HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    HashMap<Uuid, String>,
);

async fn load_proposals_by_request(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<ProposalsAndStaleEntries, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "answer")
        .filter_map(|row| row.request_id)
        .filter(|id| {
            requests
                .get(id)
                .is_some_and(|request| request.kind == "knowledge")
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let children = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .children(&ids)
        .await?;
    let mut map: HashMap<Uuid, Vec<space_knowledge_proposal::Model>> = HashMap::new();
    let mut stale_entries = HashMap::new();
    for (child, entry) in children {
        if child.status == "stale"
            && let Some(entry) = entry
        {
            let key = super::key::format_key(super::key::KeyKind::Knowledge, entry.number);
            stale_entries.insert(child.knowledge_id, key);
        }
        map.entry(child.request_id).or_default().push(child);
    }
    Ok((map, stale_entries))
}

async fn load_pending_approvals(
    tx: &DatabaseTransaction,
    person_id: Uuid,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashSet<Uuid>, DbErr> {
    let join_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "request")
        .filter_map(|row| row.request_id)
        .filter(|id| {
            requests
                .get(id)
                .is_some_and(|request| request.kind == "agent_join")
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if join_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let approvals: Vec<space_agent_approval::Model> = AgentApprovalRepository::builder()
        .connection(tx)
        .build()
        .for_requests(&join_ids)
        .await?;
    Ok(approvals
        .into_iter()
        .filter(|approval| approval.person_id == person_id && approval.state == "pending")
        .map(|approval| approval.request_id)
        .collect())
}

async fn load_space_slugs(
    (tx, tenant): (&DatabaseTransaction, &str),
    context: &ArrivalContext,
    rows: &[agent_arrival::Model],
    (requests, tasks): (
        &HashMap<Uuid, space_person_request::Model>,
        &HashMap<Uuid, space_task::Model>,
    ),
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .chain(requests.values().filter_map(|req| req.space_id))
        .chain(tasks.values().map(|task| task.space_id))
        .filter(|id| context.allowed_agent_spaces.contains(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tenant = require_stored_id(tenant)?;
    Ok(SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current_of_agent_active(&ids, (tenant, context.person_id, context.agent_id))
        .await?
        .into_iter()
        .map(|slug| (slug.space_id, slug.slug))
        .collect())
}

type GoalSources<'a> = (
    &'a HashMap<Uuid, space_goal_pursuit::Model>,
    &'a HashMap<Uuid, FlippedCheck>,
    &'a HashMap<Uuid, space_goal_plan::Model>,
);
type PeopleSources<'a> = (
    &'a HashMap<Uuid, space_person_request::Model>,
    &'a HashMap<Uuid, space_task::Model>,
    &'a HashMap<Uuid, space_request_assignment::Model>,
    &'a HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
);

async fn load_people_names(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    rows: &[agent_arrival::Model],
    (requests, tasks, assignments, proposals): PeopleSources<'_>,
    goals: &HashMap<Uuid, space_goal::Model>,
) -> Result<HashMap<String, String>, DbErr> {
    let mut ids = BTreeSet::new();
    ids.extend(goals.values().map(|goal| goal.owner_person_id));
    for row in rows {
        ids.extend(row.actor_person_id);
    }
    for req in requests.values() {
        ids.extend(req.decided_by);
    }
    for task in tasks.values() {
        ids.extend(task.state_changed_by);
    }
    for assignment in assignments.values() {
        ids.extend(
            [
                assignment.from_person_id,
                assignment.to_person_id,
                assignment.by_person_id,
            ]
            .into_iter()
            .flatten(),
        );
    }
    for list in proposals.values() {
        for proposal in list {
            ids.extend(proposal.decided_by);
        }
    }
    let id_strings: Vec<String> = ids.into_iter().map(|id| id.to_string()).collect();
    people_names(tx, tenant_id, &id_strings).await
}

fn filter_rows(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    rows: Vec<agent_arrival::Model>,
) -> Vec<agent_arrival::Model> {
    let mut latest_request_seq: HashMap<Uuid, i64> = HashMap::new();
    for row in &rows {
        if row.kind == "request"
            && let Some(request_id) = row.request_id
        {
            latest_request_seq.insert(request_id, row.seq);
        }
    }
    let mut latest_not_yet = HashMap::new();
    let mut latest_goal_ready = HashMap::new();
    for row in &rows {
        if row.kind == "goal_not_yet" && row.request_id.is_none() {
            latest_not_yet.insert(row.source_id, row.seq);
        }
        if row.kind == "goal_ready" {
            latest_goal_ready.insert(row.source_id, row.seq);
        }
    }
    rows.into_iter()
        .filter(|row| {
            row.kind != "goal_not_yet"
                || row.request_id.is_some()
                || latest_not_yet.get(&row.source_id) == Some(&row.seq)
        })
        .filter(|row| {
            row.kind != "goal_ready" || latest_goal_ready.get(&row.source_id) == Some(&row.seq)
        })
        .filter(|row| row_reaches_caller(context, lookups, row, &latest_request_seq))
        .collect()
}

fn row_reaches_caller(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    latest_request_seq: &HashMap<Uuid, i64>,
) -> bool {
    if row.kind == "request" {
        return request_row_reaches_caller(context, lookups, row, latest_request_seq);
    }
    if is_archive_cancellation(row) {
        return row.agent_id == Some(context.agent_id)
            && row
                .space_id
                .is_some_and(|id| context.archive_notice_spaces.contains(&id))
            && row
                .task_id
                .and_then(|id| lookups.tasks.get(&id))
                .is_some_and(|task| {
                    Some(task.space_id) == row.space_id
                        && task.state_reason_code.as_deref() == Some(SPACE_ARCHIVED_REASON)
                        && task.ended_at == Some(row.created_at)
                });
    }
    if is_archive_answer(row, lookups) {
        return row.agent_id == Some(context.agent_id)
            && row
                .space_id
                .is_some_and(|id| context.archive_notice_spaces.contains(&id));
    }
    if row
        .space_id
        .is_some_and(|space| !space_reaches_non_request(context, lookups, row, space))
    {
        return false;
    }
    match row.kind.as_str() {
        "suggestion" => suggestion_reaches_caller(context, lookups, row),
        "handoff" => handoff_reaches_caller(lookups, row),
        "not_me" if row.request_id.is_none() => task_reaches_agent(lookups, row),
        "answer" | "not_me" | "withdrawal" => answer_reaches_caller(lookups, row),
        "cancellation" | "acceptance" => task_reaches_agent(lookups, row),
        "link_reported" => link_report_reaches_caller(lookups, row),
        "plan_result" => reads_task(lookups, row.task_id),
        "not_in_plan" => {
            reads_task(lookups, row.task_id)
                && row
                    .source_id
                    .and_then(|id| lookups.plans.get(&id))
                    .is_some_and(|plan| lookups.goals.contains_key(&plan.goal_id))
        }
        "blocker_removed" => blocker_removed_reaches_caller(lookups, row),
        "upstream_canceled" => upstream_canceled_reaches_caller(lookups, row),
        kind if is_goal_notice(kind) => {
            notice_goal_id(row, (&lookups.pursuits, &lookups.flips, &lookups.plans))
                .is_some_and(|id| lookups.goals.contains_key(&id))
        }
        "return" => has_verdict(lookups, row) && task_reaches_agent(lookups, row),
        "decline" => has_verdict(lookups, row),
        _ => false,
    }
}

fn link_report_reaches_caller(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    reads_task(lookups, row.task_id)
        && row
            .source_id
            .zip(row.actor_person_id)
            .is_some_and(|(file_id, person_id)| {
                lookups.readable_files.contains(&file_id)
                    && lookups.active_reports.contains(&(file_id, person_id))
            })
}

fn has_verdict(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    row.source_id
        .is_some_and(|id| lookups.verdicts.contains_key(&id))
}

fn reads_task(lookups: &LoadedLookups, id: Option<Uuid>) -> bool {
    id.is_some_and(|id| lookups.readable_links.contains(&id))
}

/// The task's own agent is told of it; another, such as a goal's pursuer, only if it can read it.
fn task_reaches_agent(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    let own = row
        .task_id
        .and_then(|id| lookups.tasks.get(&id))
        .is_some_and(|task| task.agent_id == row.agent_id);
    own || reads_task(lookups, row.task_id)
}

async fn load_plan_result_headlines(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
) -> Result<HashMap<Uuid, String>, PersonRequestError> {
    let task_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "plan_result")
        .filter_map(|row| row.task_id)
        .collect();
    if task_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(TaskResultRepository::builder()
        .connection(tx)
        .build()
        .latest_for_tasks(&unique_uuids(&task_ids))
        .await?
        .into_iter()
        .filter_map(|(id, row)| row.headline.map(|h| (id, h)))
        .collect())
}

fn blocker_removed_reaches_caller(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    let open = row
        .task_id
        .and_then(|id| lookups.tasks.get(&id))
        .is_some_and(|task| matches!(task.state.as_str(), "planned" | "working" | "waiting"));
    reads_task(lookups, row.task_id) && reads_task(lookups, row.source_id) && open
}

fn upstream_canceled_reaches_caller(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    let open = row
        .source_id
        .and_then(|id| lookups.tasks.get(&id))
        .is_some_and(|task| matches!(task.state.as_str(), "planned" | "working" | "waiting"));
    reads_task(lookups, row.task_id) && reads_task(lookups, row.source_id) && open
}

fn space_reaches_non_request(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    space: Uuid,
) -> bool {
    if lookups.space_slugs.contains_key(&space) {
        return true;
    }
    if row.agent_id != Some(context.agent_id) {
        return false;
    }
    if row.kind == "withdrawal" {
        return context.withdrawal_spaces.contains(&space);
    }
    row.kind == "answer"
        && row
            .request_id
            .and_then(|id| lookups.requests.get(&id))
            .is_some_and(|req| req.kind == "agent_join")
        && context.join_answer_spaces.contains(&space)
}

fn handoff_reaches_caller(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    let Some(req) = row.request_id.and_then(|id| lookups.requests.get(&id)) else {
        return false;
    };
    if req.status != "pending" || is_hold_expired(req, &lookups.expired_picks) {
        return false;
    }
    let Some(assignment) = lookups.assignments.get(&req.id) else {
        return false;
    };
    !row.source_id.is_some_and(|source| source != assignment.id)
}

fn answer_reaches_caller(lookups: &LoadedLookups, row: &agent_arrival::Model) -> bool {
    row.request_id
        .is_some_and(|id| lookups.requests.contains_key(&id))
}

fn request_row_reaches_caller(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    latest_request_seq: &HashMap<Uuid, i64>,
) -> bool {
    let Some(req_id) = row.request_id else {
        return false;
    };
    if latest_request_seq.get(&req_id) != Some(&row.seq) {
        return false;
    }
    let Some(req) = lookups.requests.get(&req_id) else {
        return false;
    };
    if req.requester_agent_id == Some(context.agent_id)
        || req.status != "pending"
        || is_hold_expired(req, &lookups.expired_picks)
    {
        return false;
    }
    let waiting_on_person = req.waits_on == Some(context.person_id)
        || (req.kind == "agent_join" && lookups.pending_approvals.contains(&req.id));
    if !waiting_on_person {
        return false;
    }
    req.space_id.is_none_or(|space_id| {
        context.eligible_sponsor_spaces.contains(&space_id)
            || lookups.pending_approvals.contains(&req.id)
    })
}

fn is_hold_expired(req: &space_person_request::Model, expired_picks: &HashSet<Uuid>) -> bool {
    req.host_kind.is_none()
        && !(req.kind == "question" && req.words_removed)
        && expired_picks.contains(&req.id)
}

fn arrival_lookups<'a>(
    settings: &'a LibrarySettings,
    context: &'a ArrivalContext,
    lookups: &'a LoadedLookups,
    zone: TimeZone,
) -> ArrivalLookups<'a> {
    ArrivalLookups {
        settings,
        suggestions: &lookups.suggestion_reads,
        suggestion_rows: &lookups.suggestions,
        names: &lookups.names,
        space_slugs: &lookups.space_slugs,
        tasks: &lookups.tasks,
        files: &lookups.files,
        goals: &lookups.goals,
        plans: &lookups.plans,
        pursuits: &lookups.pursuits,
        flips: &lookups.flips,
        requests: &lookups.requests,
        assignments: &lookups.assignments,
        proposals: &lookups.proposals,
        stale_entries: &lookups.stale_entries,
        duplicates: &lookups.duplicates,
        relays: &lookups.relays,
        verdicts: &lookups.verdicts,
        result_headlines: &lookups.result_headlines,
        agents: &lookups.agents,
        plan_agents: &lookups.plan_agents,
        words_input: &context.words_input,
        audience: context.audience,
        concealed: context.concealed,
        zone,
    }
}

fn assemble_items(
    settings: &LibrarySettings,
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    filtered: Vec<agent_arrival::Model>,
    zone: TimeZone,
) -> Result<RenderedArrivals, PersonRequestError> {
    let format_lookups = arrival_lookups(settings, context, lookups, zone);
    let mut unreadable_count = 0_u64;
    let mut last_unreadable: Option<agent_arrival::Model> = None;
    let mut ordered: Vec<(i64, ArrivalItem)> = Vec::new();
    let mut acknowledge_ids = Vec::new();
    for row in filtered {
        if row.kind == "request" {
            if let Some((seq, item)) = render_request_row(context, lookups, &row) {
                ordered.push((seq, item));
            } else {
                unreadable_count += 1;
                last_unreadable = Some(row);
            }
            continue;
        }
        if let Some(item) = render_agent_row(&row, &format_lookups)? {
            if should_acknowledge_row(&row, context, lookups) {
                acknowledge_ids.push(row.id);
            }
            ordered.push((row.seq, item));
        }
    }
    if let Some(last) = last_unreadable {
        ordered.push((last.seq, format_unreadable_request(&last, unreadable_count)));
    }
    ordered.sort_by_key(|(seq, _)| *seq);
    let max_seq = ordered.last().map(|(seq, _)| *seq);
    let items = ordered.into_iter().map(|(_, item)| item).collect();
    Ok(RenderedArrivals {
        items,
        max_seq,
        acknowledge_ids,
    })
}

fn should_acknowledge_row(
    row: &agent_arrival::Model,
    context: &ArrivalContext,
    lookups: &LoadedLookups,
) -> bool {
    // Concealed shared-channel suggestions advance seen_seq but stay unacknowledged so a personal session can still pick them up.
    if row.kind == "suggestion" && context.audience == RequestAudience::SharedChannel {
        return false;
    }
    row.route == "session"
        || row.kind == "link_reported"
        || is_archive_cancellation(row)
        || is_archive_answer(row, lookups)
}

fn render_request_row(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> Option<(i64, ArrivalItem)> {
    let req_id = row.request_id?;
    let is_readable = lookups
        .requests
        .get(&req_id)
        .and_then(|req| req.space_id)
        .is_some_and(|sid| context.readable_waiting_spaces.contains(&sid));
    if !is_readable {
        return None;
    }
    let projected = lookups.projected_requests.get(&req_id)?;
    let item = format_readable_request(
        row,
        projected.clone(),
        &context.words_input,
        (context.audience, context.concealed),
    );
    Some((row.seq, item))
}

fn render_agent_row(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Result<Option<ArrivalItem>, PersonRequestError> {
    match row.kind.as_str() {
        "suggestion" => Ok(super::request_arrivals_format::format_suggestion(
            row, lookups,
        )),
        "handoff" => format_handoff(row, lookups),
        "answer" => Ok(format_answer(row, lookups)),
        "withdrawal" => Ok(format_withdrawal(row, lookups)),
        "not_me" => Ok(format_taken_back(row, lookups)),
        "cancellation" => Ok(format_cancellation(row, lookups)),
        "link_reported" => Ok(format_link_reported(row, lookups)),
        "acceptance" => Ok(format_acceptance(row, lookups)),
        "plan_result" => Ok(format_plan_result(row, lookups)),
        "not_in_plan" => Ok(format_not_in_plan(row, lookups)),
        "blocker_removed" => Ok(format_blocker_removed(row, lookups)),
        "upstream_canceled" => Ok(format_upstream_canceled(row, lookups)),
        CHECK_FLIPPED => Ok(format_check_flipped(row, lookups)),
        "goal_returned" => Ok(format_goal_returned(row, lookups)),
        "goal_achieved" => Ok(format_goal_achieved(row, lookups)),
        "goal_changed" => Ok(format_goal_changed(row, lookups)),
        "goal_reopened" => Ok(format_goal_reopened(row, lookups)),
        "goal_dropped" => Ok(format_goal_dropped(row, lookups)),
        "goal_not_yet" => Ok(format_goal_not_yet(row, lookups)),
        "goal_acknowledged" => Ok(super::request_arrivals_format::format_goal_notice(
            row,
            lookups,
            "goal_acknowledged",
        )),
        "goal_answered" => Ok(super::request_arrivals_format::format_goal_notice(
            row,
            lookups,
            "goal_answered",
        )),
        "goal_ready" => Ok(format_goal_ready(row, lookups)),
        "pursuit_released" => Ok(format_pursuit_released(row, lookups)),
        "return" | "decline" => Ok(format_sent_back(row, lookups)),
        _ => Ok(None),
    }
}

async fn load_link_reported_files(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    rows: &[agent_arrival::Model],
) -> Result<
    (
        HashMap<Uuid, space_agent_file::Model>,
        HashSet<(Uuid, Uuid)>,
    ),
    PersonRequestError,
> {
    let file_ids = unique_uuids(
        &rows
            .iter()
            .filter(|row| row.kind == "link_reported")
            .filter_map(|row| row.source_id)
            .collect::<Vec<_>>(),
    );
    if file_ids.is_empty() {
        return Ok((HashMap::new(), HashSet::new()));
    }
    let loaded: Vec<_> = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&file_ids)
        .await?
        .into_iter()
        .filter(|file| file.tenant_id == tenant_id && file.link_address.is_some())
        .collect();
    let scopes: HashSet<_> = loaded
        .iter()
        .flat_map(|file| file_scopes(file.tenant_id, file))
        .collect();
    let covered = FileVisibility::load_covered(tx, scopes).await?;
    let files: HashMap<Uuid, space_agent_file::Model> = loaded
        .into_iter()
        .filter(|file| FileVisibility::tombstone_at(file, None, &covered).is_none())
        .map(|file| (file.id, file))
        .collect();
    let live_ids: Vec<Uuid> = files.keys().copied().collect();
    if live_ids.is_empty() {
        return Ok((files, HashSet::new()));
    }
    let active_reports = AgentFileReportRepository::builder()
        .connection(tx)
        .build()
        .for_files(tenant_id, &live_ids)
        .await?
        .into_iter()
        .map(|row| (row.file_id, row.person_id))
        .collect();
    Ok((files, active_reports))
}

async fn load_readable_files(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    files: &HashMap<Uuid, space_agent_file::Model>,
) -> Result<HashSet<Uuid>, PersonRequestError> {
    if files.is_empty() {
        return Ok(HashSet::new());
    }
    let records = files
        .values()
        .map(|file| ReadRecord {
            tenant_id: file.tenant_id,
            space_id: file.space_id,
            id: file.id,
            target_id: file.id.to_string(),
        })
        .collect();
    Ok(readable_records(
        state,
        handle.transaction(),
        Some(caller),
        ("get_file", TargetKind::File),
        records,
    )
    .await?)
}

fn parse_arrival_id(raw: &str) -> Option<Uuid> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|id| raw.len() == 36 && id.hyphenated().to_string().eq_ignore_ascii_case(raw))
}

fn parse_seen_uuid(raw: &str) -> Result<Uuid, PersonRequestError> {
    parse_arrival_id(raw).ok_or_else(|| PersonRequestError::Validation {
        field: "seen",
        detail: agent_only("Send an arrival ID this call returned."),
    })
}

fn session_key_of(caller: &Caller, agent_id: Uuid) -> Result<AckSessionKey<'_>, DbErr> {
    let (sign_in_id, session_key) = caller.holding_session().unwrap_or_else(|| {
        (
            agent_id,
            caller
                .agent_session_key
                .as_deref()
                .unwrap_or_else(|| caller.agent.as_ref().map_or("", |agent| agent.id.as_str())),
        )
    });
    Ok(AckSessionKey::builder()
        .tenant_id(require_stored_id(&caller.tenant_id)?)
        .agent_id(agent_id)
        .sign_in_id(sign_in_id)
        .session_key(session_key)
        .build())
}

pub(crate) fn arrival_active_model(
    tenant_id: Uuid,
    seq: i64,
    item: NewArrival,
    route: ArrivalRoute,
) -> agent_arrival::ActiveModel {
    let (route, target) = match route {
        ArrivalRoute::Agent => ("agent", None),
        ArrivalRoute::Person => ("person", None),
        ArrivalRoute::Task => ("task", None),
        ArrivalRoute::Session(s, k) => ("session", Some((s, k))),
    };
    let (sign_in, session) = target.map_or((None, None), |(s, k)| (Some(s), Some(k)));
    agent_arrival::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(tenant_id),
        seq: Set(seq),
        space_id: Set(item.space_id),
        agent_id: Set(item.agent_id),
        person_id: Set(item.person_id),
        kind: Set(item.kind.to_owned()),
        request_id: Set(item.request_id),
        task_id: Set(item.task_id),
        source_id: Set(item.source_id),
        actor_person_id: Set(item.actor_person_id),
        not_yet_reason: Set(item.not_yet_reason),
        route: Set(route.to_owned()),
        version: Set(item.version),
        target_sign_in_id: Set(sign_in),
        target_session_key: Set(session),
        acknowledged: Set(false),
        created_at: Set(item.created_at),
    }
}

async fn load_suggestion_reads(
    (state, caller): (&LibraryState, &Caller),
    write: &mut Write<'_>,
    (context, lookups): (&ArrivalContext, &mut LoadedLookups),
    rows: &[agent_arrival::Model],
) -> Result<(), PersonRequestError> {
    if context.audience == RequestAudience::SharedChannel {
        return Ok(());
    }
    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "suggestion")
        .filter_map(|row| row.source_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let now = stored_time(write.now_millis()?)?;
    let picked = crate::repository::MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .pick_up(&ids, now, require_stored_id(caller.agent()?)?)
        .await?;
    let mut picked_map: HashMap<Uuid, space_member_suggestion::Model> =
        HashMap::with_capacity(picked.len());
    for row in picked {
        write.record(
            crate::WriteOperation::RecordSuggestionPickup,
            &caller.tenant_id,
            vec![object_refs("suggestion", row.id, Some(row.space_id))],
        );
        picked_map.insert(row.id, row);
    }
    let delivered: Vec<_> = ids
        .iter()
        .filter_map(|id| {
            picked_map.get(id).cloned().or_else(|| {
                lookups
                    .suggestions
                    .get(id)
                    .filter(|row| row.picked_up_at.is_some())
                    .cloned()
            })
        })
        .collect();
    hydrate_suggestion_reads(state, write, lookups, delivered).await
}

async fn hydrate_suggestion_reads(
    state: &LibraryState,
    write: &mut Write<'_>,
    lookups: &mut LoadedLookups,
    delivered: Vec<space_member_suggestion::Model>,
) -> Result<(), PersonRequestError> {
    let task_ids: BTreeSet<_> = delivered.iter().filter_map(|row| row.task_id).collect();
    let tasks: Vec<_> = task_ids
        .iter()
        .filter_map(|id| lookups.tasks.get(id))
        .collect();
    let goal_ids: BTreeSet<_> = delivered.iter().filter_map(|row| row.goal_id).collect();
    let goals: Vec<_> = goal_ids
        .iter()
        .filter_map(|id| lookups.goals.get(id))
        .collect();
    let reads = super::suggestions::hydrate_suggestions(
        state,
        write.transaction(),
        (&tasks, &goals),
        delivered,
    )
    .await
    .map_err(anyhow::Error::from)?;
    lookups.suggestion_reads.extend(
        reads
            .into_iter()
            .filter_map(|read| stored_id(&read.id).map(|id| (id, read))),
    );
    Ok(())
}

async fn load_suggestion_rows(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
) -> Result<HashMap<Uuid, space_member_suggestion::Model>, DbErr> {
    let suggestion_ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "suggestion")
        .filter_map(|row| row.source_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let suggestions = crate::repository::MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&suggestion_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    Ok(suggestions)
}

fn suggestion_reaches_caller(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> bool {
    row.source_id
        .and_then(|id| lookups.suggestions.get(&id))
        .is_some_and(|suggestion| {
            if suggestion.picked_up_at.is_some() {
                return true;
            }
            if suggestion.withdrawn_at.is_some() {
                return false;
            }
            if let Some(task_id) = suggestion.task_id {
                return lookups.tasks.get(&task_id).is_some_and(|task| {
                    matches!(task.state.as_str(), "working" | "waiting")
                        && task.holder == Some(context.agent_id)
                });
            }
            if let Some(goal_id) = suggestion.goal_id {
                return lookups
                    .goals
                    .get(&goal_id)
                    .is_some_and(|goal| goal.state == "active")
                    && suggestion
                        .recipient_pursuit_id
                        .and_then(|id| lookups.pursuits.get(&id))
                        .is_some_and(|pursuit| {
                            pursuit.ended_at.is_none() && pursuit.agent_id == context.agent_id
                        });
            }
            false
        })
}
