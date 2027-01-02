use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{TimeStyle, Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::bearings::{GoalBearings, bearings};
use super::change::{goal_key, require_state};
use super::findings::readable_goal;
use super::health;
use super::input::invalid;
use super::plan::pursuit_plan_and_say;
use super::read::render;
use super::verifying::verifies;
use super::words::api_time;
use super::{GoalAgent, GoalError, GoalMode, GoalPursuer, GoalReleased, GoalWrite, PursuedGoal};
use crate::StoredReason;
use crate::domain::agent_members::AgentMembershipError;
use crate::domain::agent_names::{
    agent_name, agent_names, agent_names_for_reader, former_person_name, qualified_agent_name,
    qualifies_for_caller,
};
use crate::domain::id::primary_key;
use crate::domain::notification_reads::format_month_day;
use crate::domain::people::{people_names, people_with_former};
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, WRITE_ROLES, check_space_membership, local_viewer_refusal,
};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::domain::task_input::validate_one_line_form;
use crate::entity::{space_goal, space_goal_pursuit, space_person_request, space_task};
use crate::operation::object_refs;
use crate::repository::{
    GoalFindingRepository, GoalPursuitRepository, GoalRepository, GoalVerifierRepository,
    MemberRepository, TaskRepository, unique_uuids,
};
use crate::{
    CallTarget, Caller, GOAL_PURSUIT_RELEASED, LibraryState, PersonRef, SpaceAccessError,
    SpaceEntry, SpaceRole, TargetKind, TaskTextError, TextSanitizer, Write, WriteOperation,
    check_changed, messages, open_space, tool_beside,
};

/// Names a goal by its ID, or by its key in a space.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PursuitTarget<'a> {
    pub path_space: Option<&'a str>,
    /// The goal's ID, or its key when `path_space` names its space.
    pub goal_id: &'a str,
}

impl<'a> From<PursuitTarget<'a>> for CallTarget<'a> {
    fn from(target: PursuitTarget<'a>) -> Self {
        target.path_space.map_or(
            CallTarget::Object(TargetKind::Goal, target.goal_id),
            CallTarget::Space,
        )
    }
}

/// A recorded goal mode with the goal's current bearings.
#[derive(Clone, Debug, serde::Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BoundGoal {
    /// The pursuing agent's recorded goal mode.
    pub goal_mode: GoalMode,
    /// Bearings as the goal stands now.
    pub bearings: GoalBearings,
}

/// A goal's latest pursuit with the names its words need.
pub(in crate::domain) struct Pursuit {
    pub(in crate::domain) row: space_goal_pursuit::Model,
    pub(in crate::domain) agent: GoalAgent,
    bare_name: String,
    pub(in crate::domain) addressed_name: String,
    sponsor: String,
    sponsor_former: bool,
    other_sponsor: bool,
}

impl GoalAgent {
    /// The agent's name with its vendor, such as `Quill (Codex)`.
    pub(in crate::domain) fn label(&self) -> String {
        match tool_beside(&self.name, &self.vendor) {
            Some(vendor) => format!("{} ({vendor})", self.name),
            None => self.name.clone(),
        }
    }
}

impl Pursuit {
    fn sponsor_ref(&self) -> PersonRef {
        PersonRef {
            id: self.row.sponsor_person_id,
            name: self.sponsor.clone(),
            former: self.sponsor_former,
        }
    }

    pub(super) fn pursuer(&self, goal: &space_goal::Model) -> Option<GoalPursuer> {
        self.row.ended_at.is_none().then(|| GoalPursuer {
            agent: self.agent.clone(),
            sponsor: self.sponsor_ref(),
            since: api_time(self.row.started_at),
            words: format!(
                "{} · working on {} since {}",
                self.addressed_name,
                goal_key(goal),
                format_month_day(self.row.started_at)
            ),
            goal_mode: self.goal_mode(goal),
        })
    }

    fn goal_mode(&self, goal: &space_goal::Model) -> Option<GoalMode> {
        self.row
            .goal_mode
            .as_ref()
            .zip(self.row.goal_mode_bound_at)
            .map(|(_, at)| GoalMode {
                words: format!(
                    "{} started {} toward {} · {}",
                    self.addressed_name,
                    if self.agent.vendor.is_empty() {
                        "a goal mode".into()
                    } else {
                        format!("{}'s goal mode", self.agent.vendor)
                    },
                    goal_key(goal),
                    format_month_day(at)
                ),
                at: api_time(at),
            })
    }

    fn display_name(&self) -> String {
        if self.sponsor_former && self.other_sponsor {
            qualified_agent_name(
                &self.bare_name,
                Some(&former_person_name(&self.sponsor, true)),
            )
        } else {
            self.addressed_name.clone()
        }
    }

    /// The pursuing agent released when confirming `goal` reached, using reader-qualified
    /// naming matching [`Self::released`].
    pub(super) fn released_for_confirmation(&self, goal: &space_goal::Model) -> Option<GoalAgent> {
        let finished_at = goal.finished_at?;
        (goal.state == "achieved"
            && self.row.ended_at == Some(finished_at)
            && self.row.end_reason_code.as_deref() == Some("work_end.goal_achieved"))
        .then(|| {
            let mut agent = self.agent.clone();
            agent.name = self.display_name();
            agent
        })
    }

    /// Why the agent stopped, when that happened since the goal last became active.
    pub(super) fn released(
        &self,
        goal: &space_goal::Model,
        catalogs: &lorebay_messages::Catalogs,
    ) -> Option<GoalReleased> {
        let at = self.row.ended_at?;
        let reason = StoredReason::pursuit(&self.row)?
            .message(catalogs)
            .english();
        let name = self.display_name();
        (goal.state == "active" && at >= goal.active_since).then(|| GoalReleased {
            agent: PersonRef {
                id: self.agent.id,
                name: self.bare_name.clone(),
                former: false,
            },
            sponsor: self.sponsor_ref(),
            words: format!("{name} stopped working on {}: '{reason}'", goal_key(goal)),
            reason: reason.clone(),
            reason_code: self.row.end_reason_code.clone(),
            reason_values: self.row.end_reason_values.clone(),
            at: api_time(at),
        })
    }
}

/// The pursuer of each goal an agent works on now.
pub(super) async fn current_pursuers(
    at: (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    goals: &[space_goal::Model],
) -> Result<HashMap<Uuid, GoalPursuer>, GoalError> {
    Ok(pursuits_and_pursuers(at, caller, goals).await?.1)
}

/// Latest pursuits and currently active pursuers for `goals` in one bulk query.
pub(super) async fn pursuits_and_pursuers(
    at: (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    goals: &[space_goal::Model],
) -> Result<(HashMap<Uuid, Pursuit>, HashMap<Uuid, GoalPursuer>), GoalError> {
    let ids: Vec<_> = goals.iter().map(|goal| goal.id).collect();
    let pursuits = latest_pursuits(at, caller, &ids).await?;
    let pursuers = goals
        .iter()
        .filter_map(|goal| Some((goal.id, pursuits.get(&goal.id)?.pursuer(goal)?)))
        .collect();
    Ok((pursuits, pursuers))
}

/// The latest pursuit of each goal that has one.
async fn latest_pursuits(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    goals: &[Uuid],
) -> Result<HashMap<Uuid, Pursuit>, GoalError> {
    let rows = GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .latest_for(goals)
        .await?;
    let pursuits = with_names((tx, state), caller, rows).await?;
    Ok(pursuits
        .into_iter()
        .map(|pursuit| (pursuit.row.goal_id, pursuit))
        .collect())
}

fn build_pursuit(
    row: space_goal_pursuit::Model,
    agent: &GoalAgent,
    bare_name: String,
    (sponsor, sponsor_former): (String, bool),
    (qualified, reader_person): (bool, Option<Uuid>),
) -> Pursuit {
    let other_sponsor = Some(row.sponsor_person_id) != reader_person;
    let addressed_name = if qualified {
        agent.name.clone()
    } else {
        qualified_agent_name(&agent.name, other_sponsor.then_some(sponsor.as_str()))
    };
    Pursuit {
        agent: agent.clone(),
        bare_name,
        addressed_name,
        sponsor,
        sponsor_former,
        other_sponsor,
        row,
    }
}

pub(super) fn latest_pursuit_cached(
    cache: &super::cache::GoalCache,
    caller: &Caller,
) -> Result<Option<Pursuit>, GoalError> {
    let Some(row) = cache.latest_pursuit_row().cloned() else {
        return Ok(None);
    };
    Ok(with_names_cached(cache, caller, vec![row])?.pop())
}

fn with_names_cached(
    cache: &super::cache::GoalCache,
    caller: &Caller,
    rows: Vec<space_goal_pursuit::Model>,
) -> Result<Vec<Pursuit>, GoalError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids = unique_uuids(&rows.iter().map(|row| row.agent_id).collect::<Vec<_>>());
    let qualified = qualifies_for_caller(caller);
    let reader = qualified.then_some(caller);
    let agents = cache.named_agents_in_memory(reader, &ids)?;
    let bare_names = qualified.then(|| cache.agent_names());
    let reader_person = stored_id(caller.person_id());
    rows.into_iter()
        .map(|row| {
            let agent = agents
                .get(&row.agent_id)
                .ok_or_else(|| anyhow::anyhow!("Missing pursuit agent"))?;
            let bare_name = match &bare_names {
                Some(names) => agent_name(names, row.agent_id)?,
                None => agent.name.clone(),
            };
            let sponsor = cache
                .people
                .get(&row.sponsor_person_id.to_string())
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing pursuit sponsor"))?;
            Ok(build_pursuit(
                row,
                agent,
                bare_name,
                sponsor,
                (qualified, reader_person),
            ))
        })
        .collect()
}

/// Names each row's agent and sponsor, keeping the rows' order.
async fn with_names(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    rows: Vec<space_goal_pursuit::Model>,
) -> Result<Vec<Pursuit>, GoalError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let tenant = &caller.tenant_id;
    let unique_spaces = unique_uuids(&rows.iter().map(|row| row.space_id).collect::<Vec<_>>());
    let ids = unique_uuids(&rows.iter().map(|row| row.agent_id).collect::<Vec<_>>());
    let qualified = qualifies_for_caller(caller);
    let reader = qualified.then_some(caller);
    let agents = named_agents((tx, state), tenant, &unique_spaces, &ids, reader).await?;
    let bare_names = if qualified {
        Some(agent_names(tx, &unique_spaces).await?)
    } else {
        None
    };
    let sponsors: Vec<_> = unique_uuids(
        &rows
            .iter()
            .map(|row| row.sponsor_person_id)
            .collect::<Vec<_>>(),
    )
    .iter()
    .map(Uuid::to_string)
    .collect();
    let sponsors = people_with_former(tx, tenant, &sponsors).await?;
    let reader_person = stored_id(caller.person_id());
    rows.into_iter()
        .map(|row| {
            let agent = agents
                .get(&row.agent_id)
                .ok_or_else(|| anyhow::anyhow!("Missing pursuit agent"))?;
            let bare_name = match &bare_names {
                Some(names) => agent_name(names, row.agent_id)?,
                None => agent.name.clone(),
            };
            let sponsor = sponsors
                .get(&row.sponsor_person_id.to_string())
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing pursuit sponsor"))?;
            Ok(build_pursuit(
                row,
                agent,
                bare_name,
                sponsor,
                (qualified, reader_person),
            ))
        })
        .collect()
}

/// Each agent's name and vendor, for the words of pursuits, verifiers and findings.
pub(in crate::domain) async fn named_agents(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    tenant: &str,
    spaces: &[Uuid],
    agents: &[Uuid],
    reader: Option<&Caller>,
) -> Result<HashMap<Uuid, GoalAgent>, GoalError> {
    Ok(
        named_agents_and_sponsors((tx, state), tenant, spaces, agents, reader)
            .await?
            .0,
    )
}

/// Each agent's name and vendor alongside its sponsor person ID when known.
pub(super) async fn named_agents_and_sponsors(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    tenant: &str,
    spaces: &[Uuid],
    agents: &[Uuid],
    reader: Option<&Caller>,
) -> Result<(HashMap<Uuid, GoalAgent>, HashMap<Uuid, Uuid>), GoalError> {
    if agents.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let names = agent_names_for_reader(tx, spaces, reader).await?;
    let marks = state
        .agent_vendor_marks(tx, require_stored_id(tenant)?, agents, state.read_time())
        .await?;
    let mut sponsors: HashMap<Uuid, Uuid> = marks
        .iter()
        .map(|(&id, mark)| (id, mark.sponsor_id))
        .collect();
    if agents.iter().any(|id| !sponsors.contains_key(id)) {
        for member in MemberRepository::builder()
            .connection(tx)
            .build()
            .agents_in_spaces(spaces)
            .await?
        {
            if let Some(id) = member.agent_id {
                sponsors.entry(id).or_insert(member.account_id);
            }
        }
    }
    let agents = agents
        .iter()
        .map(|&id| {
            let agent = GoalAgent {
                id,
                name: agent_name(&names, id)?,
                vendor: marks
                    .get(&id)
                    .map(|mark| mark.vendor_name.clone())
                    .unwrap_or_default(),
            };
            Ok((id, agent))
        })
        .collect::<Result<_, GoalError>>()?;
    Ok((agents, sponsors))
}

pub(in crate::domain) async fn latest_pursuit(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    goal: Uuid,
) -> Result<Option<Pursuit>, GoalError> {
    Ok(latest_pursuits((tx, state), caller, &[goal])
        .await?
        .remove(&goal))
}

/// Records the calling agent as the one agent working on an active goal.
pub async fn pursue_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
) -> Result<PursuedGoal, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::PursueGoal).await?;
    require_state(write, &row).await?;
    let agent = require_stored_id(caller.agent()?)?;
    if verifies(write, row.id, agent).await? {
        return Err(GoalError::RoleHeld(message!(
            messages,
            "goal-role-held-verify",
            goal = MessageValue::Text(goal_key(&row)),
        )));
    }
    let latest = latest_row(write, row.id).await?;
    if let Some(current) = latest.as_ref().filter(|latest| latest.ended_at.is_none()) {
        if current.agent_id != agent {
            return Err(already_pursued(write, caller, &row).await?);
        }
        write.finish_without_record();
        return render_pursued(write, caller, row, &space).await;
    }
    let now = health::now(write)?;
    let started = insert_pursuit(write, caller, &row, (agent, now)).await?;
    let updated = update_goal(write, &row, Some(&started), now).await?;
    let mut metadata = BTreeMap::from([
        ("agent_id".into(), json!(agent)),
        ("pursuit_id".into(), json!(started.id)),
    ]);
    if let Some(previous) = latest.filter(|latest| latest.agent_id != agent) {
        metadata.insert("took_over_from".into(), json!(previous.agent_id));
    }
    write.record_metadata(
        WriteOperation::PursueGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        metadata,
    );
    render_pursued(write, caller, updated, &space).await
}

/// Reads the goal with its plan and handover instruction, as a repeated `pursue_goal` answers.
pub async fn read_pursuit(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
) -> Result<PursuedGoal, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, space) = readable_goal(handle, caller, goal).await?;
                build_pursued_goal((tx, state, caller), row, &space).await
            },
        )
        .await
}

async fn render_pursued(
    write: &Write<'_>,
    caller: &Caller,
    row: space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<PursuedGoal, GoalError> {
    build_pursued_goal((write.transaction(), write.state(), caller), row, space).await
}

async fn build_pursued_goal(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<PursuedGoal, GoalError> {
    let cache = super::cache::GoalCache::load((tx, state, caller), &row).await?;
    let goal =
        super::read::render_with_cache((tx, state, caller), Some(&cache), row.clone(), space, None)
            .await?;
    let (current, previous) = latest_two_pursuits_cached(&cache, caller)?;
    let (plan, say) = match current.filter(|c| c.row.ended_at.is_none()) {
        Some(current) => {
            let reader = (tx, state, caller);
            pursuit_plan_and_say(reader, Some(&cache), &row, (&current, previous.as_ref())).await?
        }
        None => (None, None),
    };
    let (bearings, dead_ends) =
        super::bearings::bearings_with_cache((tx, state, caller), Some(&cache), &goal).await?;
    let outline = super::outline::for_pursuit_cached(
        (tx, state, caller),
        &cache,
        &row,
        space,
        (&goal, plan.as_ref(), &dead_ends),
    )
    .await?;
    Ok(PursuedGoal {
        goal,
        plan,
        say,
        bearings,
        outline,
    })
}

fn latest_two_pursuits_cached(
    cache: &super::cache::GoalCache,
    caller: &Caller,
) -> Result<(Option<Pursuit>, Option<Pursuit>), GoalError> {
    let rows = cache.latest_two_pursuit_rows();
    let mut latest = with_names_cached(cache, caller, rows)?.into_iter();
    Ok((latest.next(), latest.next()))
}

/// Ends a goal's pursuit, for its pursuing agent, the goal's owner or the agent's sponsor.
pub async fn release_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    reason: &str,
) -> Result<GoalWrite, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::ReleaseGoal).await?;
    let current = require_release(write, caller, &row).await?;
    let mut reason = reason.to_owned();
    super::input::clean_line(
        &mut reason,
        "reason",
        write.state().settings().core.texts.reason,
        message!(messages, "core-validation-failed-goal-reason-line"),
    )?;
    let now = health::now(write)?;
    let reason = StoredReason::Words(reason);
    let groups = BTreeMap::from([(&reason, vec![&current])]);
    end_pursuits(write, &caller.tenant_id, &groups, now).await?;
    let ended = space_goal_pursuit::Model {
        ended_at: Some(now.fixed_offset()),
        ..current.clone()
    };
    let updated = update_goal(write, &row, Some(&ended), now).await?;
    if !caller.is_agent() {
        queue_pursuer_notice(write, caller, "pursuit_released", (&current, None), now)?;
    }
    render(
        (write.transaction(), write.state(), caller),
        updated,
        &space,
        None,
    )
    .await
}

/// Checks caller policy for a goal write before any storage reservation or row lock.
pub(super) async fn begin_goal_operation(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(), GoalError> {
    write
        .begin_operation(caller, operation, target.into())
        .await??;
    Ok(())
}

/// Locks the caller's membership and the goal, then refuses callers who can't write here.
pub(in crate::domain) async fn lock_and_authorize_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, space_goal::Model), GoalError> {
    let space = match target.path_space {
        Some(space) => space.to_owned(),
        None => GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(target.goal_id)
            .await?
            .ok_or(GoalError::NotFound)?
            .space_id
            .to_string(),
    };
    let mut authorized =
        check_space_membership(write.access(), caller, &space, READ_ROLES, true).await?;
    // A person's role must outlast the goal lock, so their member row locks before the goal.
    if !caller.is_agent() {
        let member = MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_person(authorized.space.id, caller.person_id())
            .await?
            .ok_or(GoalError::NotFound)?;
        authorized.role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    }
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(authorized.space.id, target.goal_id)
        .await?
        .ok_or(GoalError::NotFound)?;
    lorebay_http::record_write_target_if_unset(Some(row.id));
    require_agent(caller, operation, &row)?;
    super::periods::hold_after_close(write, &[row.id]).await?;
    if !WRITE_ROLES.contains(&authorized.role) {
        let refusal = local_viewer_refusal(write.transaction(), caller, &authorized.space)
            .await?
            .unwrap_or(SpaceAccessError::PermissionRequired);
        return Err(refusal.into());
    }
    authorized.space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    Ok((authorized, row))
}

/// Checks caller policy, locks the caller's membership and the goal, then refuses callers who can't write here.
pub(in crate::domain) async fn enter(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, space_goal::Model), GoalError> {
    if operation == WriteOperation::BlockGoal {
        return super::confirm::lock_decided_goal(write, caller, target, operation).await;
    }
    begin_goal_operation(write, caller, target, operation).await?;
    lock_and_authorize_goal(write, caller, target, operation).await
}

/// Refuses a person on the operations only an agent runs.
fn require_agent(
    caller: &Caller,
    operation: WriteOperation,
    row: &space_goal::Model,
) -> Result<(), GoalError> {
    if caller.is_agent() {
        return Ok(());
    }
    let key = MessageValue::Text(goal_key(row));
    if operation == WriteOperation::PursueGoal {
        return Err(GoalError::RoleNotAllowed(message!(
            messages,
            "core-access-role-not-allowed-goal-pursue",
            goal = key,
        )));
    }
    if operation == WriteOperation::JoinGoal {
        return Err(GoalError::RoleNotAllowed(message!(
            messages,
            "core-access-role-not-allowed-goal-verify",
            goal = key,
        )));
    }
    Ok(())
}

pub(super) async fn latest_row(
    write: &Write<'_>,
    goal: Uuid,
) -> Result<Option<space_goal_pursuit::Model>, DbErr> {
    Ok(GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_for(&[goal])
        .await?
        .pop())
}

pub(super) async fn latest_at(
    tx: &DatabaseTransaction,
    goals: &[Uuid],
    at: DateTime<Utc>,
) -> Result<Vec<space_goal_pursuit::Model>, DbErr> {
    let rows = GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .for_goals(goals)
        .await?;
    Ok(goals
        .iter()
        .filter_map(|goal| {
            rows.iter()
                .filter(|p| p.goal_id == *goal && p.started_at <= at)
                .cloned()
                .map(|mut p| {
                    p.ended_at = p.ended_at.filter(|end| *end <= at);
                    p
                })
                .max_by_key(|p| (p.ended_at.is_none(), p.ended_at, p.started_at, p.id))
        })
        .collect())
}

async fn already_pursued(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<GoalError, GoalError> {
    let at = (write.transaction(), write.state());
    let pursuit = latest_pursuit(at, caller, row.id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing goal pursuit"))?;
    Ok(GoalError::Pursued(message!(
        messages,
        "goal-pursued-since",
        agent = MessageValue::Text(pursuit.addressed_name),
        goal = MessageValue::Text(goal_key(row)),
        date = MessageValue::Time {
            at: pursuit.row.started_at.to_utc(),
            zone: None,
            style: TimeStyle::ShortDate,
        },
        sponsor = MessageValue::Text(pursuit.sponsor),
    )))
}

/// The current pursuit, if the caller may end it.
async fn require_release(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<space_goal_pursuit::Model, GoalError> {
    let key = goal_key(row);
    let at = (write.transaction(), write.state());
    let pursuit = latest_pursuit(at, caller, row.id)
        .await?
        .filter(|pursuit| pursuit.row.ended_at.is_none())
        .ok_or_else(|| {
            GoalError::NotPursuer(message!(
                messages,
                "goal-not-pursuer-nobody",
                goal = MessageValue::Text(key.clone()),
            ))
        })?;
    if caller.is_agent() {
        if caller.agent_id() == Some(pursuit.row.agent_id) {
            return Ok(pursuit.row);
        }
        return Err(GoalError::NotPursuer(message!(
            messages,
            "goal-not-pursuer-release",
            agent = MessageValue::Text(pursuit.agent.name),
            goal = MessageValue::Text(key),
        )));
    }
    let person = require_stored_id(caller.person_id())?;
    if person == row.owner_person_id || person == pursuit.row.sponsor_person_id {
        return Ok(pursuit.row);
    }
    let owner = row.owner_person_id.to_string();
    let owner = people_names(
        write.transaction(),
        &caller.tenant_id,
        slice::from_ref(&owner),
    )
    .await?
    .remove(&owner)
    .ok_or_else(|| anyhow::anyhow!("Missing goal owner"))?;
    let detail = if row.owner_person_id == pursuit.row.sponsor_person_id {
        message!(
            messages,
            "core-access-role-not-allowed-goal-release-owner",
            owner = MessageValue::Text(owner),
            agent = MessageValue::Text(pursuit.addressed_name),
            goal = MessageValue::Text(key),
        )
    } else {
        message!(
            messages,
            "core-access-role-not-allowed-goal-release-sponsor",
            sponsor = MessageValue::Text(pursuit.sponsor),
            owner = MessageValue::Text(owner),
            agent = MessageValue::Text(pursuit.addressed_name),
            goal = MessageValue::Text(key),
        )
    };
    Err(GoalError::RoleNotAllowed(detail))
}

async fn insert_pursuit(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (agent, now): (Uuid, DateTime<Utc>),
) -> Result<space_goal_pursuit::Model, GoalError> {
    let at = now.fixed_offset();
    Ok(GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_pursuit::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            goal_id: Set(row.id),
            agent_id: Set(agent),
            sponsor_person_id: Set(require_stored_id(caller.person_id())?),
            started_at: Set(at),
            ended_at: Set(None),
            end_reason: Set(None),
            end_reason_code: Set(None),
            end_reason_values: Set(None),
            goal_mode: Set(None),
            goal_mode_bound_at: Set(None),
            created_at: Set(at),
            updated_at: Set(at),
        })
        .await?)
}

/// Writes the goal's health and revision after its pursuit changed.
pub(super) async fn update_goal(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    latest: Option<&space_goal_pursuit::Model>,
    now: DateTime<Utc>,
) -> Result<space_goal::Model, GoalError> {
    let active = row.clone().into_active_model();
    apply_health(write, (row, active, row), latest, now).await
}

/// Applies state and health derived from `facts` onto `active` and saves the goal.
pub(super) async fn apply_health(
    write: &mut Write<'_>,
    (before, mut active, facts): (
        &space_goal::Model,
        space_goal::ActiveModel,
        &space_goal::Model,
    ),
    latest: Option<&space_goal_pursuit::Model>,
    now: DateTime<Utc>,
) -> Result<space_goal::Model, GoalError> {
    let loaded = health::load_facts(write, from_ref(facts)).await?;
    let at = (now, write.task_settings().stalled_after);
    let derived = loaded.derive(facts, latest, at)?;
    active.revision = Set(before.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(write, before, &mut active, derived)?;
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    super::update_reads::capture(write, &updated, now).await?;
    Ok(updated)
}

/// Queues what the pursuing agent reads at its next call.
pub(super) fn queue_pursuer_notice(
    write: &mut Write<'_>,
    caller: &Caller,
    kind: &'static str,
    (pursuit, version): (&space_goal_pursuit::Model, Option<i64>),
    at: DateTime<Utc>,
) -> Result<(), GoalError> {
    let arrival = NewArrival::pursuit_notice(
        kind,
        (pursuit.space_id, pursuit.agent_id),
        (pursuit.id, version),
        require_stored_id(caller.person_id())?,
        at.fixed_offset(),
    );
    write.queue_arrival(require_stored_id(&caller.tenant_id)?, arrival);
    Ok(())
}

/// Tells agents that verify or recorded a check finding on `goal` about changed terms, reopening,
/// or return to Proposed.
pub(super) async fn queue_goal_agent_notices(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (kind, skip_agent): (&'static str, Option<Uuid>),
    (version, at): (Option<i64>, DateTime<Utc>),
) -> Result<(), GoalError> {
    let verifiers = GoalVerifierRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal.id)
        .await?;
    let findings = GoalFindingRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_by_wording(goal.id, None)
        .await?;
    let mut agents: BTreeSet<Uuid> = verifiers.into_iter().map(|row| row.agent_id).collect();
    agents.extend(findings.into_iter().filter_map(|row| row.agent_id));
    if let Some(skip) = skip_agent {
        agents.remove(&skip);
    }
    if let Some(own) = caller.agent_id() {
        agents.remove(&own);
    }
    let tenant = require_stored_id(&caller.tenant_id)?;
    let actor = require_stored_id(caller.person_id())?;
    for agent_id in agents {
        let arrival = NewArrival::pursuit_notice(
            kind,
            (goal.space_id, agent_id),
            (goal.id, version),
            actor,
            at.fixed_offset(),
        );
        write.queue_arrival(tenant, arrival);
    }
    Ok(())
}

/// Ends pursuits, each group with its reason, and records one release per goal.
pub(super) async fn end_pursuits(
    write: &mut Write<'_>,
    tenant: &str,
    groups: &BTreeMap<&StoredReason, Vec<&space_goal_pursuit::Model>>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let ids = groups
        .iter()
        .map(|(&reason, rows)| (reason, rows.iter().map(|row| row.id).collect()))
        .collect();
    GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .end(&ids, now.fixed_offset())
        .await?;
    let operation = release_operation(write);
    for row in groups.values().flatten() {
        write.record_kind_metadata(
            operation,
            GOAL_PURSUIT_RELEASED,
            tenant,
            (
                vec![object_refs("goal", row.goal_id, Some(row.space_id))],
                [
                    ("agent_id".into(), json!(row.agent_id)),
                    ("pursuit_id".into(), json!(row.id)),
                ]
                .into(),
            ),
        );
    }
    Ok(())
}

// A Host's job ends memberships under no operation of its own.
fn release_operation(write: &Write<'_>) -> WriteOperation {
    write
        .current_operation()
        .unwrap_or(WriteOperation::RemoveMember)
}

/// Ends the pursuits of agents that lost access; the caller locks and refreshes all affected goals.
pub(in crate::domain) async fn end_departed_pursuits(
    write: &mut Write<'_>,
    tenant: &str,
    pursuits: &[space_goal_pursuit::Model],
    (reason, space_reasons): (&StoredReason, &BTreeMap<Uuid, StoredReason>),
) -> Result<(), AgentMembershipError> {
    if pursuits.is_empty() {
        return Ok(());
    }
    let mut groups = BTreeMap::<&StoredReason, Vec<_>>::new();
    for pursuit in pursuits {
        let reason = space_reasons.get(&pursuit.space_id).unwrap_or(reason);
        groups.entry(reason).or_default().push(pursuit);
    }
    let now = stored_time(write.now_millis()?)?.to_utc();
    end_pursuits(write, tenant, &groups, now).await?;
    Ok(())
}

pub(in crate::domain) async fn refresh_request_goals(
    write: &mut Write<'_>,
    rows: &[space_person_request::Model],
) -> anyhow::Result<()> {
    let tasks = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(
            &rows
                .iter()
                .filter_map(|r| r.from_task_id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let ids = unique_uuids(
        &rows
            .iter()
            .filter_map(|r| r.goal_id)
            .chain(tasks.iter().filter_map(|t| t.goal_id))
            .collect::<Vec<_>>(),
    );
    refresh_goals(write, &ids).await
}

pub(in crate::domain) async fn refresh_task_goals(
    write: &mut Write<'_>,
    tasks: &[space_task::Model],
) -> anyhow::Result<()> {
    refresh_goals(
        write,
        &unique_uuids(&tasks.iter().filter_map(|t| t.goal_id).collect::<Vec<_>>()),
    )
    .await
}

pub(in crate::domain) async fn refresh_goals(
    write: &mut Write<'_>,
    goal_ids: &[Uuid],
) -> anyhow::Result<()> {
    if goal_ids.is_empty() {
        return Ok(());
    }
    let mut ids = goal_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let latest: HashMap<_, _> = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_for(&ids)
        .await?
        .into_iter()
        .map(|row| (row.goal_id, row))
        .collect();
    let now = stored_time(write.now_millis()?)?.to_utc();
    refresh_goals_health(write, &ids, &latest, now).await?;
    Ok(())
}

async fn refresh_goals_health(
    write: &mut Write<'_>,
    ids: &[Uuid],
    pursuits: &HashMap<Uuid, space_goal_pursuit::Model>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let goals = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(ids)
        .await?;
    let loaded = health::load_facts(write, &goals).await?;
    let operation = release_operation(write);
    let at = (now, write.task_settings().stalled_after);
    let mut updates: HashMap<health::Derived, Vec<Uuid>> = HashMap::new();
    for goal in &goals {
        let derived = loaded.derive(goal, pursuits.get(&goal.id), at)?;
        if goal.health != derived.health() {
            health::record_change(write, operation, goal, &goal.state, &derived);
        }
        if goal.health != derived.health()
            || goal.health_rules != derived.rules_json()
            || goal.health_due_at.map(|at| at.to_utc()) != derived.due_at
        {
            updates.entry(derived).or_default().push(goal.id);
        }
    }
    for (derived, ids) in updates {
        let mut changes = space_goal::ActiveModel {
            updated_at: Set(now.fixed_offset()),
            ..Default::default()
        };
        derived.set(&mut changes);
        GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .update_revisions(&ids, changes)
            .await?;
    }
    Ok(())
}

/// The agent's name and pursued goal, for a drop's preview.
pub(super) async fn pursuer_name(
    write: &Write<'_>,
    caller: &Caller,
    goal: Uuid,
) -> Result<Option<(String, space_goal_pursuit::Model)>, GoalError> {
    let at = (write.transaction(), write.state());
    Ok(latest_pursuit(at, caller, goal)
        .await?
        .filter(|pursuit| pursuit.row.ended_at.is_none())
        .map(|pursuit| (pursuit.addressed_name, pursuit.row)))
}

/// Records the goal mode only for the agent currently pursuing the active goal.
pub async fn bind_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    goal_mode: &str,
) -> Result<(BoundGoal, Uuid), GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::BindGoal).await?;
    require_state(write, &row).await?;
    let mut pursuit = require_mode_pursuer(write, caller, &row).await?;
    let mut mode = goal_mode.to_owned();
    TextSanitizer::new().clean(&mut mode, "goal_mode");
    validate_one_line_form(&mode)
        .map_err(|_| invalid("goal_mode", message!(messages, "goal-mode-one-line")))?;
    check_changed(
        &mode,
        pursuit.row.goal_mode.as_deref(),
        write.state().settings().core.texts.title,
    )
    .map_err(|length| invalid("goal_mode", TaskTextError::TooLong(length).message()))?;
    let mut active = pursuit.row.clone().into_active_model();
    active.goal_mode = Set(Some(mode));
    let now = health::now(write)?.fixed_offset();
    active.goal_mode_bound_at = Set(Some(now));
    active.updated_at = Set(now);
    pursuit.row = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    let goal_mode = pursuit.goal_mode(&row).ok_or(GoalError::NotFound)?;
    write.record_metadata(
        WriteOperation::BindGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        BTreeMap::new(),
    );
    let goal = render(
        (write.transaction(), write.state(), caller),
        row,
        &space,
        None,
    )
    .await?;
    Ok((
        BoundGoal {
            goal_mode,
            bearings: bearings((write.transaction(), write.state(), caller), &goal).await?,
        },
        pursuit.row.id,
    ))
}

async fn require_mode_pursuer(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<Pursuit, GoalError> {
    let pursuit = latest_pursuit((write.transaction(), write.state()), caller, row.id)
        .await?
        .filter(|p| p.row.ended_at.is_none());
    let Some(pursuit) = pursuit else {
        return Err(GoalError::NotPursuer(message!(
            messages,
            "goal-mode-no-pursuer",
            goal = MessageValue::Text(goal_key(row))
        )));
    };
    if caller.agent_id() == Some(pursuit.row.agent_id) {
        return Ok(pursuit);
    }
    Err(GoalError::NotPursuer(message!(
        messages,
        "goal-mode-other-pursuer",
        goal = MessageValue::Text(goal_key(row)),
        agent = MessageValue::Text(pursuit.addressed_name),
        sponsor = MessageValue::Text(pursuit.sponsor),
        date = MessageValue::Time {
            at: pursuit.row.started_at.to_utc(),
            zone: None,
            style: TimeStyle::ShortDate
        }
    )))
}
/// Reads the recorded pursuit's binding and fresh bearings after a repeated keyed bind.
pub async fn read_bound_goal(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    pursuit: Uuid,
) -> Result<BoundGoal, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, space) = readable_goal(handle, caller, goal).await?;
                let pursuit = GoalPursuitRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(&[pursuit])
                    .await?
                    .pop()
                    .filter(|p| p.goal_id == row.id)
                    .ok_or(GoalError::NotFound)?;
                let pursuit = with_names((tx, state), caller, vec![pursuit])
                    .await?
                    .pop()
                    .ok_or(GoalError::NotFound)?;
                let goal_mode = pursuit.goal_mode(&row).ok_or(GoalError::NotFound)?;
                let goal = render((tx, state, caller), row, &space, None).await?;
                Ok(BoundGoal {
                    goal_mode,
                    bearings: bearings((tx, state, caller), &goal).await?,
                })
            },
        )
        .await
}
