//! The owner's two decisions on a finite goal: confirm it reached, or answer Not yet.

use crate::domain::person_request_withdraw::withdrawn_error_in;
use std::collections::{BTreeMap, BTreeSet};
use std::slice;

use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::Set;
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change::{goal_key, require_revision as require_goal_revision};
use super::confirmation::{self, ConfirmEvidence, ConfirmationColumns, StandingCheck, Touched};
use super::findings::{FindingInput, insert_findings};
use super::finish::{
    Ending, LockedGoal, PreviewCase, end_goal, ending_preview_lines, preview_open_with_descendants,
};
use super::health;
use super::input::invalid;
use super::pursuit::{PursuitTarget, apply_health, latest_row, pursuer_name, update_goal};
use super::read::render;
use super::{GoalError, GoalText, GoalVerdict, GoalWrite, NewFinding, NewGoalReading};
use crate::domain::agent_only;
use crate::domain::id::primary_key;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::people::people_names;
use crate::domain::person_request_apply::{resolution_channel_and_tool, waiting_person_name};

use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_decide::{named_request, request_label};
use crate::domain::request_relays::{
    RelayAct, RelayContext, RelayTarget, refusal_words, relay_context, relay_gate, relay_gate_at,
    relay_words,
};
use crate::domain::short_links::{request_short_link, short_link};
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceRole, check_space, check_space_membership,
    local_viewer_refusal, tenant_space,
};
use crate::domain::space_state::{SpaceEntry, open_space};
use crate::domain::step_ups::{StepUpFor, StepUpTarget, spend_step_up, step_up_served};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{space_goal, space_person_request, space_task};
use crate::operation::object_refs;
use crate::repository::{
    GoalRepository, GoalTermCheckRepository, MemberRepository, PersonRepository,
    PersonRequestRepository,
};
use crate::{
    ACHIEVEMENT_REQUESTS_SURFACE, ActorChannel, CallTarget, Caller, CallerError, LibraryState,
    OperationAccess, OperationHandle, PersonRequestError, REQUEST_RESOLVED, SpaceAccessError,
    SpaceError, StepUpWait, TargetKind, Write, WriteOperation, messages,
};

const CONFIRMED: &str = "confirm_goal";
const DEFERRED: &str = "not_yet_goal";

/// What confirming a goal reached takes.
#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalConfirm {
    /// The Achievement request that carries the decision, by ID or key.
    pub request: Option<String>,
    /// The revision the preview gave; a confirmation needs it.
    pub revision: Option<i64>,
    /// Every check only an agent says passes, by key.
    pub passes: Vec<String>,
    /// True confirms; otherwise the refusal carries the preview and nothing changes.
    pub confirm: bool,
    /// The owner's own words, when an agent relays a confirmation.
    pub quote: Option<String>,
}

/// The owner's Not yet.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalNotYetAnswer {
    /// Whether a web session answers from the step-up page.
    #[serde(skip)]
    #[builder(default = false)]
    pub from_step_up_page: bool,
    /// The Achievement request that carries the answer, by ID or key.
    pub request: Option<String>,
    /// The goal revision the caller read; a goal changed since is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub revision: Option<i64>,
    /// The check this Not yet concerns, by key or ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub check: Option<String>,
    /// A nonempty, one-line reason.
    pub reason: String,
    /// The owner's own words, when an agent relays a Not yet answer.
    pub quote: Option<String>,
}

/// A confirmation that was recorded, or that waits for its owner to check what agents claim.
#[derive(Debug)]
pub enum ConfirmGoalOutcome {
    Done(Box<GoalWrite>),
    Waiting(StepUpWait),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PreviewCheck {
    key: String,
    wording: GoalText,
    state: String,
    state_line: String,
    source: String,
    evidence: Vec<ConfirmEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corroboration: Option<String>,
}

/// The answer a call gives a request, to tell its repeat from another decision.
#[derive(Clone, Copy, Debug)]
enum Answer<'a> {
    Confirm(Option<i64>),
    NotYet(&'a str, Option<Uuid>),
}

impl Answer<'_> {
    fn repeats(self, caller: &Caller, row: &space_person_request::Model) -> bool {
        let same = match self {
            Self::Confirm(revision) => {
                row.resolution_decision.as_deref() == Some(CONFIRMED)
                    && revision.is_some_and(|revision| revision >= row.target_version)
            }
            Self::NotYet(reason, check_id) => {
                row.resolution_decision.as_deref() == Some(DEFERRED)
                    && row.resolution_text.as_deref() == Some(reason)
                    && confirmation::AchievementValues::read(row)
                        .is_ok_and(|values| values.not_yet_check_id == check_id)
            }
        };
        same && row.decided_by == stored_id(caller.person_id())
    }
}

/// Confirms a finite goal reached, or previews what confirming does.
pub async fn confirm_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalConfirm,
) -> Result<ConfirmGoalOutcome, GoalError> {
    let operation = WriteOperation::ConfirmGoal;
    let (space, locked) = lock_decided_goal_scope(write, caller, target, operation).await?;
    reject_person_quote(caller, input.quote.as_deref())?;
    if input.confirm && input.revision.is_none() {
        return Err(invalid(
            "revision",
            message!(messages, "core-validation-failed-goal-confirm-revision"),
        ));
    }
    let open = if input.confirm {
        super::change_proposal::lock_tasks_and_requests(
            write,
            &locked,
            super::change_proposal::TaskScope::WithDescendants,
            None,
        )
        .await?
    } else {
        Vec::new()
    };
    let mut row = locked.goal;
    let answer = Answer::Confirm(input.revision.filter(|_| input.confirm));
    let context = resolve_goal_request(
        write,
        caller,
        &space,
        &mut row,
        (input.request.as_deref(), answer),
    )
    .await?;
    Box::pin(finish_confirmation(write, caller, context, (input, open))).await
}

/// Answers that a goal isn't reached yet, for a one-line reason; a new finding asks again.
pub async fn not_yet_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    mut input: GoalNotYetAnswer,
) -> Result<ConfirmGoalOutcome, GoalError> {
    let operation = WriteOperation::NotYetGoal;
    let (space, mut row) = lock_decided_goal(write, caller, target, operation).await?;
    reject_person_quote(caller, input.quote.as_deref())?;
    super::input::clean_line(
        &mut input.reason,
        "reason",
        write.state().settings().core.texts.reason,
        message!(messages, "core-validation-failed-goal-reason-line"),
    )?;
    if input.request.is_none() {
        require_goal_revision(&row, input.revision)?;
    }
    let check_id = match input.check.as_deref() {
        Some(reference) => Some(
            super::change::resolve_check_id(write.transaction(), &row, reference, "check").await?,
        ),
        None => None,
    };
    let answer = Answer::NotYet(&input.reason, check_id);
    let ctx = resolve_goal_request(
        write,
        caller,
        &space,
        &mut row,
        (input.request.as_deref(), answer),
    )
    .await?;
    if !ctx.repeated {
        require_goal_revision(ctx.goal, input.revision)?;
    }
    if ctx.request.is_none() && caller.channel != Some(ActorChannel::Web) {
        return wait_on_claims(write, caller, &ctx, None).await;
    }
    let target = RelayTarget::Goal {
        goal: ctx.goal,
        request: ctx.request.as_ref(),
    };
    let relay = relay_context(write, caller, target, (input.quote, RelayAct::NotYetGoal))
        .await
        .map_err(goal_relay_error)?;
    let updated = if ctx.repeated {
        write.finish_without_record();
        ctx.goal.clone()
    } else {
        record_not_yet(
            write,
            caller,
            ctx,
            (input.reason, check_id, input.from_step_up_page),
            relay.as_ref(),
        )
        .await?
    };
    done(write, caller, updated, &space).await
}

async fn record_not_yet(
    write: &mut Write<'_>,
    caller: &Caller,
    ctx: ConfirmContext<'_>,
    (reason, check_id, from_step_up_page): (String, Option<Uuid>, bool),
    relay: Option<&RelayContext>,
) -> Result<space_goal::Model, GoalError> {
    let request_id = ctx.request.as_ref().map(|request| request.id);
    let columns = if let Some(mut request) = ctx.request {
        let mut stored = confirmation::AchievementValues::read(&request)?;
        stored.not_yet_check_id = check_id;
        request.values = Some(json!(stored));
        resolve(
            write,
            caller,
            (ctx.goal, request),
            (DEFERRED, Some(reason.clone()), RelayAct::NotYetGoal),
            (relay, from_step_up_page),
        )
        .await?;
        ctx.columns.as_ref().map(|columns| columns.apply(ctx.goal))
    } else {
        let columns = ConfirmationColumns {
            state: Some("not_yet".into()),
            not_yet_check_id: check_id,
            ..Default::default()
        };
        let (mut facts, mut active) = columns.apply(ctx.goal);
        let at = stored_time(write.now_millis()?)?;
        let by = require_stored_id(caller.person_id())?;
        facts.not_yet_reason = Some(reason.clone());
        facts.not_yet_at = Some(at);
        facts.not_yet_by = Some(by);
        active.not_yet_reason = Set(Some(reason.clone()));
        active.not_yet_at = Set(Some(at));
        active.not_yet_by = Set(Some(by));
        Some((facts, active))
    };
    write.record_metadata(
        WriteOperation::NotYetGoal,
        &caller.tenant_id,
        vec![object_refs("goal", ctx.goal.id, Some(ctx.goal.space_id))],
        [].into(),
    );
    let updated = if let Some((facts, active)) = columns {
        let latest = latest_row(write, ctx.goal.id).await?;
        apply_health(
            write,
            (ctx.goal, active, &facts),
            latest.as_ref(),
            health::now(write)?,
        )
        .await?
    } else {
        refresh_health(write, ctx.goal).await?
    };
    tell_pursuer_not_yet(write, caller, (ctx.goal.id, request_id, reason)).await?;
    Ok(updated)
}

/// Checks a keyed repeat against its decider and current relay access.
pub(crate) async fn authorize_decision_repeat(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    require_achievement_surface(state, caller, operation)?;
    let CallTarget::Object(TargetKind::Goal, id) = target else {
        return Err(SpaceAccessError::NotFound.into());
    };
    let row = GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(id)
        .await?
        .filter(|row| Some(row.tenant_id) == stored_id(&caller.tenant_id))
        .ok_or(SpaceAccessError::NotFound)?;
    let access = OperationAccess::Read(handle);
    let space = row.space_id.to_string();
    let authorized = check_space(access, caller, &space, READ_ROLES).await?;
    if matches!(
        operation,
        WriteOperation::AckGoal | WriteOperation::AnswerGoal | WriteOperation::AcceptGoal
    ) {
        return authorize_request_repeat(state, handle, caller, (&row, operation)).await;
    }
    if authorize_offer_repeat(state, handle, caller, (&row, &authorized, operation)).await? {
        return Ok(());
    }
    require_decider(handle, caller, operation, &authorized, &row).await?;
    if caller.is_agent() {
        let act = match operation {
            WriteOperation::ApproveGoal => RelayAct::ApproveGoal,
            WriteOperation::DeclineGoal => RelayAct::DeclineGoal,
            WriteOperation::ConfirmGoal => RelayAct::ConfirmGoal,
            _ => RelayAct::NotYetGoal,
        };
        let repo = PersonRequestRepository::builder()
            .connection(handle.transaction())
            .build();
        let request = if matches!(
            operation,
            WriteOperation::ApproveGoal | WriteOperation::DeclineGoal
        ) {
            repo.goal_proposals(&[row.id]).await?.into_iter().next()
        } else {
            repo.latest_achievements_for_goals(&[row.id])
                .await?
                .remove(&row.id)
        };
        let target = RelayTarget::Goal {
            goal: &row,
            request: request.as_ref(),
        };
        relay_gate_at((state, handle.transaction()), caller, target, (false, act))
            .await
            .map_err(repeat_relay_error)?;
    }
    Ok(())
}

fn require_achievement_surface(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
) -> Result<(), CallerError> {
    if matches!(
        operation,
        WriteOperation::ConfirmGoal | WriteOperation::NotYetGoal
    ) && caller.is_agent()
        && !state
            .settings()
            .released
            .contains(ACHIEVEMENT_REQUESTS_SURFACE)
    {
        return Err(CallerError::PersonRequired);
    }
    Ok(())
}

async fn authorize_offer_repeat(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (row, authorized, operation): (&space_goal::Model, &AuthorizedSpace, WriteOperation),
) -> Result<bool, SpaceError> {
    if operation == WriteOperation::DeclineGoal {
        let request = PersonRequestRepository::builder()
            .connection(handle.transaction())
            .build()
            .decision_for_goal(
                row.id,
                require_stored_id(caller.person_id())?,
                &["goal_proposal", "goal_change", "ownership"],
            )
            .await?;
        if request.is_none_or(|request| request.kind == "ownership") {
            authorize_request_repeat(state, handle, caller, (row, operation)).await?;
            return Ok(true);
        }
    }
    if operation == WriteOperation::OfferGoal {
        if !matches!(authorized.role, SpaceRole::Owner | SpaceRole::Admin) {
            require_decider(handle, caller, operation, authorized, row).await?;
        }
        relay_gate_at(
            (state, handle.transaction()),
            caller,
            RelayTarget::Goal {
                goal: row,
                request: None,
            },
            (false, RelayAct::OfferGoal),
        )
        .await
        .map_err(repeat_relay_error)?;
        return Ok(true);
    }
    Ok(false)
}

async fn authorize_request_repeat(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (row, operation): (&space_goal::Model, WriteOperation),
) -> Result<(), SpaceError> {
    let (kinds, act): (&[&str], _) = match operation {
        WriteOperation::AckGoal => (&["blocked_goal"], RelayAct::AckGoal),
        WriteOperation::AcceptGoal => (&["ownership"], RelayAct::AcceptGoal),
        WriteOperation::DeclineGoal => (&["ownership"], RelayAct::DeclineGoal),
        _ => (&["blocked_goal"], RelayAct::AnswerGoal),
    };
    let request = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .decision_for_goal(row.id, require_stored_id(caller.person_id())?, kinds)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    relay_gate_at(
        (state, handle.transaction()),
        caller,
        RelayTarget::Goal {
            goal: row,
            request: Some(&request),
        },
        (false, act),
    )
    .await
    .map_err(repeat_relay_error)?;
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ConfirmContext<'a> {
    space: &'a AuthorizedSpace,
    goal: &'a space_goal::Model,
    request: Option<space_person_request::Model>,
    columns: Option<ConfirmationColumns>,
    reopened: bool,
    repeated: bool,
}

async fn finish_confirmation(
    write: &mut Write<'_>,
    caller: &Caller,
    ctx: ConfirmContext<'_>,
    (input, open): (GoalConfirm, Vec<space_task::Model>),
) -> Result<ConfirmGoalOutcome, GoalError> {
    let (space, row, request) = (ctx.space, ctx.goal, ctx.request.as_ref());
    if request.is_none() && caller.channel != Some(ActorChannel::Web) {
        return wait_on_claims(write, caller, &ctx, None).await;
    }
    let checks =
        confirmation::standing_checks_for(write, row, &space.space.name, Some(caller.person_id()))
            .await?;
    let relay_target = RelayTarget::Goal { goal: row, request };
    let sign_in = authorize_confirmation(write, caller, &ctx, (&input, &checks)).await?;
    let claimed = claimed_summary(&checks);
    let web_preview = caller.channel == Some(crate::ActorChannel::Web)
        && !caller.is_agent()
        && step_up_served(write.state().settings())
        && !input.confirm;
    if web_preview || (claimed.is_none() && !input.confirm) {
        return Err(confirmation_preview(write, caller, (row, request), &checks).await?);
    }
    let mut stepped_up = false;
    if !ctx.repeated && claimed.is_some() && !caller.is_agent() {
        stepped_up = spend_goal_step_up(
            write,
            caller,
            (row.id, request.map(|request| request.id)),
            input.confirm,
        )
        .await?;
        if !stepped_up {
            let (statement, keys) = claimed.as_ref().ok_or(GoalError::NotFound)?;
            return wait_on_claims(write, caller, &ctx, Some((statement, keys))).await;
        }
    }
    if !ctx.repeated {
        require_passes(&checks, &input.passes)?;
    }
    let relay = relay_words(
        write,
        caller,
        relay_target,
        (sign_in, input.quote, RelayAct::ConfirmGoal),
    )
    .await
    .map_err(goal_relay_error)?;
    let updated = commit_confirmation(
        write,
        caller,
        ctx,
        (open, &checks, stepped_up),
        relay.as_ref(),
    )
    .await?;
    done(write, caller, updated, space).await
}

async fn authorize_confirmation(
    write: &Write<'_>,
    caller: &Caller,
    ctx: &ConfirmContext<'_>,
    (input, checks): (&GoalConfirm, &[StandingCheck]),
) -> Result<Option<crate::RelaySignIn>, GoalError> {
    let (row, request) = (ctx.goal, ctx.request.as_ref());
    if request.is_none() {
        require_revision(write, caller, (row, None), (input.revision, checks)).await?;
        return Ok(None);
    }
    let request = request.ok_or(GoalError::NotFound)?;
    let relay_target = RelayTarget::Goal {
        goal: row,
        request: Some(request),
    };
    let sign_in = relay_gate(
        write,
        caller,
        relay_target,
        (input.quote.is_some(), RelayAct::ConfirmGoal),
    )
    .await
    .map_err(goal_relay_error)?;
    require_revision(
        write,
        caller,
        (row, Some(request)),
        (input.revision, checks),
    )
    .await?;
    let claimed = claimed_summary(checks);
    if caller.is_agent() {
        kept_from_goal_relay(
            write,
            caller,
            (row, request),
            claimed.as_ref(),
            sign_in.as_ref(),
        )
        .await?;
    }
    Ok(sign_in)
}

async fn confirmation_preview(
    write: &Write<'_>,
    caller: &Caller,
    target: (&space_goal::Model, Option<&space_person_request::Model>),
    checks: &[StandingCheck],
) -> Result<GoalError, GoalError> {
    let (preview, effects) = preview(write, caller, target, checks).await?;
    Ok(GoalError::ConfirmPreview {
        goal: goal_key(target.0),
        preview,
        effects,
    })
}

async fn spend_goal_step_up(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (Uuid, Option<Uuid>),
    confirm: bool,
) -> Result<bool, GoalError> {
    Ok(confirm
        && step_up_served(write.state().settings())
        && spend_step_up(
            write.transaction(),
            caller,
            StepUpFor {
                request,
                goal: request.is_none().then_some(goal),
                target: StepUpTarget::Goal,
            },
        )
        .await
        .map_err(goal_relay_error)?)
}

async fn wait_on_claims(
    write: &mut Write<'_>,
    caller: &Caller,
    ctx: &ConfirmContext<'_>,
    claimed: Option<(&Message, &MessageValue)>,
) -> Result<ConfirmGoalOutcome, GoalError> {
    let wait = if let Some(request) = ctx.request.as_ref() {
        claimed_wait(
            write,
            caller,
            (ctx.goal, request),
            claimed.ok_or(GoalError::NotFound)?,
        )
        .await?
    } else {
        goal_wait(write, caller, ctx.goal, claimed).await?
    };
    if let Some(columns) = &ctx.columns {
        let (facts, active) = columns.apply(ctx.goal);
        let latest = latest_row(write, ctx.goal.id).await?;
        apply_health(
            write,
            (ctx.goal, active, &facts),
            latest.as_ref(),
            health::now(write)?,
        )
        .await?;
    } else if ctx.reopened {
        refresh_health(write, ctx.goal).await?;
    }
    write.finish_without_record();
    Ok(ConfirmGoalOutcome::Waiting(wait))
}

async fn goal_wait(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    claimed: Option<(&Message, &MessageValue)>,
) -> Result<StepUpWait, GoalError> {
    let short_link = short_link(
        write.state().settings(),
        crate::LinkKind::Goal,
        &goal.link_token,
    );
    let destination = short_link
        .clone()
        .filter(|_| step_up_served(write.state().settings()));
    let detail = match claimed {
        Some(claimed) => claimed_wait_detail(goal, destination.as_deref(), claimed),
        None => {
            let goal = MessageValue::Text(goal_key(goal));
            match &short_link {
                Some(link) => message!(
                    messages,
                    "goal-decision-wait",
                    goal = goal,
                    link = MessageValue::Text(link.clone())
                ),
                None => message!(messages, "goal-decision-wait-no-link", goal = goal),
            }
        }
    };
    let owner = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&caller.tenant_id, &goal.owner_person_id.to_string())
        .await?
        .ok_or(GoalError::NotFound)?;
    Ok(StepUpWait::builder()
        .waiting_on(owner.name)
        .request_id(None)
        .short_link(short_link)
        .destination(destination)
        .detail(detail)
        .build())
}

async fn commit_confirmation(
    write: &mut Write<'_>,
    caller: &Caller,
    ctx: ConfirmContext<'_>,
    (open, checks, stepped_up): (Vec<space_task::Model>, &[StandingCheck], bool),
    relay: Option<&RelayContext>,
) -> Result<space_goal::Model, GoalError> {
    if ctx.repeated {
        write.finish_without_record();
        return Ok(ctx.goal.clone());
    }
    record_claimed_passes(write, caller, ctx.goal, checks).await?;
    let updated = end_goal(write, caller, ctx.goal, (Ending::Achieved, open)).await?;
    if let Some(mut request) = ctx.request {
        if let Ok(mut stored) = confirmation::AchievementValues::read(&request)
            && stored.not_yet_check_id.is_some()
        {
            stored.not_yet_check_id = None;
            request.values = Some(json!(stored));
        }
        resolve(
            write,
            caller,
            (ctx.goal, request),
            (CONFIRMED, None, RelayAct::ConfirmGoal),
            (relay, stepped_up),
        )
        .await?;
    }
    Ok(updated)
}

fn require_passes(checks: &[StandingCheck], passes: &[String]) -> Result<(), GoalError> {
    let claimed: BTreeSet<_> = checks
        .iter()
        .filter(|check| check.claimant().is_some())
        .map(|check| check.check.key.as_str())
        .collect();
    let mut seen = BTreeSet::new();
    for key in passes {
        if !claimed.contains(key.as_str()) || !seen.insert(key.as_str()) {
            return Err(invalid(
                "passes",
                message!(
                    messages,
                    "goal-confirm-unclaimed",
                    check = MessageValue::Text(key.clone())
                ),
            ));
        }
    }
    let missing = claimed.len() - seen.len();
    if missing > 0 {
        return Err(invalid(
            "passes",
            message!(
                messages,
                "goal-confirm-to-check",
                count = MessageValue::Count(i64::try_from(missing).unwrap_or(i64::MAX))
            ),
        ));
    }
    Ok(())
}

async fn record_claimed_passes(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    checks: &[StandingCheck],
) -> Result<(), GoalError> {
    let worded = GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?;
    let mut items = Vec::new();
    for check in checks.iter().filter(|check| check.claimant().is_some()) {
        let finding = check.setter.as_ref().ok_or(GoalError::NotFound)?;
        let wording = worded
            .iter()
            .find(|wording| wording.check_id == check.check.id)
            .ok_or(GoalError::NotFound)?;
        let reading = finding.reading.as_ref().map(|reading| NewGoalReading {
            value: Some(reading.value),
            unit: Some(reading.unit.clone()),
        });
        let source = &finding.source;
        items.push(FindingInput {
            number: check
                .check
                .key
                .trim_start_matches("C-")
                .parse()
                .map_err(anyhow::Error::from)?,
            check: wording,
            input: NewFinding {
                verdict: reading.is_none().then_some(GoalVerdict::Pass),
                reading,
                evidence: finding
                    .evidence
                    .as_ref()
                    .and_then(|evidence| evidence.link.clone()),
                note: None,
                wording_version: Some(goal.terms_version),
            },
            round_id: None,
            evidence_agent_id: source.token.is_none().then_some(source.by.id),
            evidence_token: source
                .token
                .as_ref()
                .map(|token| (token.id, token.name.clone(), source.by.id)),
            evidence_version_id: check.evidence_version_id,
            evidence_file_id: None,
            has_file: false,
        });
    }
    insert_findings(
        write,
        caller,
        (goal, None, WriteOperation::ConfirmGoal),
        items,
    )
    .await
    .map_err(|(_, error)| error)?;
    Ok(())
}

/// Locks membership rows in ID order before the goal and its decision authorization.
pub(super) async fn lock_decided_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, space_goal::Model), GoalError> {
    let (space, locked) = lock_decided_goal_scope(write, caller, target, operation).await?;
    Ok((space, locked.goal))
}

pub(super) async fn lock_decided_goal_scope(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, LockedGoal), GoalError> {
    write
        .begin_operation(caller, operation, target.into())
        .await??;
    lock_goal_in(write, caller, target, operation).await
}

pub(super) async fn lock_goal_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, LockedGoal), GoalError> {
    require_achievement_surface(write.state(), caller, operation)?;
    let space = match target.path_space {
        Some(space) => space.to_owned(),
        None => GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(target.goal_id)
            .await?
            .filter(|row| Some(row.tenant_id) == stored_id(&caller.tenant_id))
            .ok_or(GoalError::NotFound)?
            .space_id
            .to_string(),
    };
    write.handle().check_live_tenant(&caller.tenant_id).await?;
    let (observed, _) = tenant_space(write.transaction(), caller, &space).await?;
    let space_id = observed.id.to_string();
    // Lock member rows in `id` order before reading either sponsor or agent role.
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space_id)
        .await?;
    let mut authorized =
        check_space_membership(write.access(), caller, &space_id, READ_ROLES, false).await?;
    let locked = lock_decision_goals(write, operation, authorized.space.id, target.goal_id).await?;
    lorebay_http::record_write_target_if_unset(Some(locked.goal.id));
    if owner_decision(operation) {
        require_decider(write.handle(), caller, operation, &authorized, &locked.goal).await?;
    }
    super::periods::hold_after_close(write, &locked.goal_ids()).await?;
    let entry = SpaceEntry::Target(authorized.role);
    authorized.space = open_space(write, authorized.space.id, entry).await?;
    Ok((authorized, locked))
}

async fn lock_decision_goals(
    write: &Write<'_>,
    operation: WriteOperation,
    space: Uuid,
    goal: &str,
) -> Result<LockedGoal, GoalError> {
    match operation {
        WriteOperation::ConfirmGoal | WriteOperation::ApproveGoal => {
            super::finish::lock_ending_goal(write, space, goal).await
        }
        WriteOperation::DeclineGoal => {
            super::finish::lock_goal_with_gate_tasks(write, space, goal).await
        }
        _ => {
            let row = GoalRepository::builder()
                .connection(write.transaction())
                .build()
                .lock_in_space(space, goal)
                .await?
                .ok_or(GoalError::NotFound)?;
            Ok(LockedGoal {
                goals: BTreeSet::from([row.id]),
                goal: row,
            })
        }
    }
}

fn owner_decision(operation: WriteOperation) -> bool {
    !matches!(
        operation,
        WriteOperation::AckGoal
            | WriteOperation::AnswerGoal
            | WriteOperation::BlockGoal
            | WriteOperation::ProposeGoalChange
            | WriteOperation::RevisePersonRequest
            | WriteOperation::OfferGoal
            | WriteOperation::AcceptGoal
            | WriteOperation::DeclineGoal
    )
}
pub(super) async fn require_decider(
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: WriteOperation,
    authorized: &AuthorizedSpace,
    row: &space_goal::Model,
) -> Result<(), SpaceAccessError> {
    if Some(row.owner_person_id) == stored_id(caller.person_id()) {
        if caller.is_agent() && authorized.role == SpaceRole::Viewer {
            let refusal = local_viewer_refusal(handle.transaction(), caller, &authorized.space)
                .await?
                .unwrap_or(SpaceAccessError::PermissionRequired);
            return Err(refusal);
        }
        return Ok(());
    }
    let owner = PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id, &row.owner_person_id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .name;
    let detail = if operation == WriteOperation::ConfirmGoal {
        message!(
            messages,
            "core-access-role-not-allowed-goal-confirm",
            goal = MessageValue::Text(goal_key(row)),
            owner = MessageValue::Text(owner),
        )
    } else {
        message!(
            messages,
            "core-access-role-not-allowed-goal-answer",
            owner = MessageValue::Text(owner),
        )
    };
    Err(SpaceAccessError::GoalDecisionOwnerRequired(detail))
}

fn require_confirmable(row: &space_goal::Model) -> Result<(), GoalError> {
    let goal = MessageValue::Text(goal_key(row));
    let detail = if row.kind != "finite" {
        message!(messages, "goal-state-invalid-confirm-repeats", goal = goal)
    } else {
        match row.state.as_str() {
            "active" => return Ok(()),
            "proposed" => message!(messages, "goal-state-invalid-confirm-proposed", goal = goal),
            "declined" => message!(messages, "goal-state-invalid-confirm-declined", goal = goal),
            "achieved" | "dropped" => message!(
                messages,
                "goal-state-invalid-confirm-ended",
                goal = goal,
                state = MessageValue::Text(row.state.clone())
            ),
            _ => return Err(anyhow::anyhow!("Invalid goal state").into()),
        }
    };
    Err(GoalError::StateInvalid(detail))
}

pub(super) fn reject_person_quote(caller: &Caller, quote: Option<&str>) -> Result<(), GoalError> {
    if !caller.is_agent() && quote.is_some() {
        return Err(invalid(
            "quote",
            message!(messages, "core-validation-failed-quote-agent-only"),
        ));
    }
    Ok(())
}

/// Resolves the request or goal-backed wait against which the owner decides.
async fn resolve_goal_request<'a>(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &'a AuthorizedSpace,
    goal: &'a mut space_goal::Model,
    (reference, answer): (Option<&str>, Answer<'_>),
) -> Result<ConfirmContext<'a>, GoalError> {
    let Some(reference) = reference else {
        require_confirmable(goal)?;
        return open_achievement(write, (caller, space), goal).await;
    };
    let context = |goal: &'a space_goal::Model, request, reopened, repeated| ConfirmContext {
        space,
        goal,
        request: Some(request),
        columns: None,
        reopened,
        repeated,
    };
    let mut row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            &goal.space_id.to_string(),
            ItemRef::parse(KeyKind::Request, reference),
        )
        .await?
        .filter(|row| row.kind == "achievement" && row.goal_id == Some(goal.id))
        .ok_or(GoalError::NotFound)?;
    let reopened = confirmation::settle_due_achievement_hold(write, &mut row).await?;
    let label = request_label(&row);
    match row.status.as_str() {
        "pending" => {
            require_confirmable(goal)?;
            Ok(context(goal, row, reopened, false))
        }
        "resolved" if answer.repeats(caller, &row) => Ok(context(goal, row, false, true)),
        "stale" => Err(stale_request_error(write, &label, &row)),
        "withdrawn" => Err(withdrawn(write, caller, &row).await?),
        _ => Err(decided(write, caller, &row).await?),
    }
}

async fn resolve_goal_wait<'a>(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &'a AuthorizedSpace,
    goal: &'a mut space_goal::Model,
) -> Result<ConfirmContext<'a>, GoalError> {
    require_confirmable(goal)?;
    let columns = if goal.confirmation_state.as_deref() != Some("waiting") {
        let synced = confirmation::sync(write, (caller, space), goal, Touched::Nothing).await?;
        if !synced.waiting {
            return Err(not_ready(write, space, goal).await?);
        }
        synced.columns
    } else {
        None
    };
    if let Some(columns) = &columns {
        *goal = columns.apply(goal).0;
    }
    Ok(ConfirmContext {
        space,
        goal,
        request: None,
        columns,
        reopened: false,
        repeated: false,
    })
}

pub(super) fn stale_request_error(
    write: &Write<'_>,
    label: &str,
    row: &space_person_request::Model,
) -> GoalError {
    stale_request_error_in(write.state(), label, row)
}

pub(super) fn stale_request_error_in(
    state: &crate::LibraryState,
    label: &str,
    row: &space_person_request::Model,
) -> GoalError {
    let Some(reason) = crate::StoredReason::request(row) else {
        return GoalError::RequestStale(message!(
            messages,
            "request-already-stale-gone",
            request = MessageValue::Text(label.into())
        ));
    };
    GoalError::RequestStale(message!(
        messages,
        "core-request-already-stale-reason",
        request = MessageValue::Text(label.into()),
        reason = MessageValue::Message(reason.message(&state.settings().catalogs))
    ))
}

pub(super) async fn withdrawn(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<GoalError, GoalError> {
    withdrawn_in((write.handle(), write.state(), caller), row).await
}

pub(super) async fn withdrawn_in(
    (handle, state, caller): (OperationHandle<'_>, &crate::LibraryState, &Caller),
    row: &space_person_request::Model,
) -> Result<GoalError, GoalError> {
    let refusal = withdrawn_error_in((handle, state), caller, row, row.decided_at)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(match refusal {
        PersonRequestError::Withdrawn(detail) => GoalError::RequestWithdrawn(detail),
        other => anyhow::Error::from(other).into(),
    })
}

pub(super) async fn decided(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<GoalError, GoalError> {
    decided_in((write.transaction(), write.state(), caller), row).await
}

pub(super) async fn decided_in(
    (tx, _state, caller): (&sea_orm::DatabaseTransaction, &crate::LibraryState, &Caller),
    row: &space_person_request::Model,
) -> Result<GoalError, GoalError> {
    let answer = MessageValue::Text(
        match row.resolution_decision.as_deref() {
            Some("accept_goal") => "accepted",
            Some("approve_goal") => "approved",
            Some("decline_goal") if row.reverses_decision.is_some() => "dismissed",
            Some("decline_goal") => "declined",
            Some(CONFIRMED) => "confirmed",
            Some("answer_goal") => "answer_goal",
            _ => "not_yet",
        }
        .to_owned(),
    );
    let request = named_request(row, "the");
    let detail = match row.decided_by {
        None => message!(
            messages,
            "request-already-decided-goal-unnamed",
            request = request,
            answer = answer,
        ),
        Some(by) => {
            let id = by.to_string();
            let names = people_names(tx, &caller.tenant_id, slice::from_ref(&id)).await?;
            match names.get(&id) {
                Some(name) => message!(
                    messages,
                    "request-already-decided-goal",
                    request = request,
                    answer = answer,
                    decider = MessageValue::Text(name.clone()),
                ),
                None => message!(
                    messages,
                    "request-already-decided-goal-former",
                    request = request,
                    answer = answer,
                ),
            }
        }
    };
    Ok(GoalError::RequestDecided(detail))
}

/// An open Achievement request remains authoritative even after its surface turns off.
async fn open_achievement<'a>(
    write: &mut Write<'_>,
    (caller, space): (&Caller, &'a AuthorizedSpace),
    goal: &'a mut space_goal::Model,
) -> Result<ConfirmContext<'a>, GoalError> {
    if let Some((request, reopened)) = pending_achievement(write, goal).await? {
        return Ok(ConfirmContext {
            space,
            goal,
            request: Some(request),
            columns: goal
                .confirmation_state
                .is_some()
                .then(ConfirmationColumns::default),
            reopened,
            repeated: false,
        });
    }
    if !write
        .state()
        .settings()
        .released
        .contains(ACHIEVEMENT_REQUESTS_SURFACE)
    {
        return resolve_goal_wait(write, caller, space, goal).await;
    }
    // Checks can pass with no request open: an archive withdrew it, or none was released yet.
    let synced = confirmation::sync(write, (caller, space), goal, Touched::Nothing).await?;
    if synced.waiting
        && let Some((row, _)) = pending_achievement(write, goal).await?
    {
        return Ok(ConfirmContext {
            space,
            goal,
            request: Some(row),
            columns: synced.columns,
            reopened: true,
            repeated: false,
        });
    }
    Err(not_ready(write, space, goal).await?)
}

async fn pending_achievement(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
) -> Result<Option<(space_person_request::Model, bool)>, GoalError> {
    let Some(mut row) = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_achievement(goal.id)
        .await?
    else {
        return Ok(None);
    };
    let reopened = confirmation::settle_due_achievement_hold(write, &mut row).await?;
    Ok((row.status == "pending").then_some((row, reopened)))
}

async fn not_ready(
    write: &Write<'_>,
    space: &AuthorizedSpace,
    goal: &space_goal::Model,
) -> Result<GoalError, GoalError> {
    let missing: Vec<String> = confirmation::standing_checks(write, goal, space)
        .await?
        .into_iter()
        .filter(|check| !check.passes())
        .map(|check| check.check.key)
        .collect();
    let goal_value = MessageValue::Text(goal_key(goal));
    let detail = if missing.is_empty() {
        message!(messages, "goal-not-ready-no-finding", goal = goal_value)
    } else {
        let count = MessageValue::Count(i64::try_from(missing.len()).unwrap_or(i64::MAX));
        let checks = MessageValue::List(missing.into_iter().map(MessageValue::Text).collect());
        message!(
            messages,
            "goal-not-ready-no-pass",
            goal = goal_value,
            checks = checks,
            count = count,
        )
    };
    Ok(GoalError::NotReady(detail))
}

async fn require_revision(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, Option<&space_person_request::Model>),
    (given, checks): (Option<i64>, &[StandingCheck]),
) -> Result<(), GoalError> {
    let Some(given) = given else {
        return Ok(());
    };
    if given > goal.revision {
        return Err(invalid(
            "revision",
            message!(messages, "core-validation-failed-goal-confirm-revision"),
        ));
    }
    if given
        >= request.map_or(
            goal.confirmation_version.unwrap_or(goal.revision),
            |request| request.target_version,
        )
    {
        return Ok(());
    }
    let (preview, effects) = preview(write, caller, (goal, request), checks).await?;
    Err(GoalError::ChecksChanged {
        goal: goal_key(goal),
        preview,
        effects,
    })
}

fn claimed_summary(checks: &[StandingCheck]) -> Option<(Message, MessageValue)> {
    let claimed: Vec<String> = checks
        .iter()
        .filter(|check| check.claimant().is_some())
        .map(|check| check.check.key.clone())
        .collect();
    if claimed.is_empty() {
        return None;
    }
    let names = confirmation::claimants(checks);
    let pass = MessageValue::Count(i64::try_from(claimed.len()).unwrap_or(i64::MAX));
    let keys = MessageValue::List(claimed.into_iter().map(MessageValue::Text).collect());
    let statement = match names.as_slice() {
        [agent] => message!(
            messages,
            "goal-confirm-claimed-one",
            agent = MessageValue::Text(agent.clone()),
            keys = keys.clone(),
            pass = pass,
        ),
        [_, _] => message!(
            messages,
            "goal-confirm-claimed-two",
            agents = MessageValue::List(names.into_iter().map(MessageValue::Text).collect()),
            keys = keys.clone(),
            pass = pass,
        ),
        many => message!(
            messages,
            "goal-confirm-claimed-many",
            kind = MessageValue::Text(confirmation::claimant_kind(checks).into()),
            count = MessageValue::Count(i64::try_from(many.len()).unwrap_or(i64::MAX)),
            keys = keys.clone(),
            pass = pass,
        ),
    };
    Some((statement, keys))
}

async fn kept_from_goal_relay(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, &space_person_request::Model),
    claimed: Option<&(Message, MessageValue)>,
    sign_in: Option<&crate::RelaySignIn>,
) -> Result<(), GoalError> {
    let pursuing = latest_row(write, goal.id).await?.is_some_and(|pursuit| {
        pursuit.ended_at.is_none() && Some(pursuit.agent_id) == caller.agent_id()
    });
    let asked = request.requester_agent_id == caller.agent_id();
    if claimed.is_none() && !pursuing && !asked {
        return Ok(());
    }
    let target = RelayTarget::Goal {
        goal,
        request: Some(request),
    };
    let words = refusal_words(write, caller, target, RelayAct::ConfirmGoal)
        .await
        .map_err(goal_relay_error)?;
    let detail = if let Some((statement, _)) = claimed {
        format!(
            "{} {}, so {} reviews its checks and confirms it{}.",
            words.prefix,
            statement.english(),
            words.person,
            words.at()
        )
    } else {
        let why = if pursuing { "works on it" } else { "raised it" };
        format!(
            "{} {} {why}, so {} confirms it{} or through another of their agents.",
            words.prefix,
            words.agent,
            words.person,
            words.at()
        )
    };
    if claimed.is_some() && step_up_served(write.state().settings()) {
        return Err(GoalError::StepUpRelay {
            request_id: request.id,
            tool_name: sign_in.ok_or(GoalError::NotFound)?.tool_name.clone(),
            detail: agent_only(detail),
        });
    }
    Err(GoalError::RelayNotAllowed(agent_only(detail)))
}

/// What the owner is told while a check has only an agent's claim.
async fn claimed_wait(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, &space_person_request::Model),
    (statement, keys): (&Message, &MessageValue),
) -> Result<StepUpWait, GoalError> {
    let waiting_on = waiting_person_name(write.transaction(), &caller.tenant_id, request, caller)
        .await
        .map_err(anyhow::Error::from)?;
    let short_link = request_short_link(write.state().settings(), &request.link_token);
    let destination = if step_up_served(write.state().settings()) {
        short_link.clone()
    } else {
        None
    };
    let detail = claimed_wait_detail(goal, destination.as_deref(), (statement, keys));
    Ok(StepUpWait::builder()
        .waiting_on(waiting_on)
        .request_id(Some(request.id.to_string()))
        .short_link(short_link)
        .destination(destination)
        .detail(detail)
        .build())
}

fn claimed_wait_detail(
    goal: &space_goal::Model,
    destination: Option<&str>,
    (statement, keys): (&Message, &MessageValue),
) -> Message {
    match destination {
        Some(link) => message!(
            messages,
            "goal-confirm-step-up-wait",
            statement = MessageValue::Message(statement.clone()),
            goal = MessageValue::Text(goal_key(goal)),
            link = MessageValue::Text(link.to_owned())
        ),
        None => message!(
            messages,
            "goal-confirm-wait",
            statement = MessageValue::Message(statement.clone()),
            keys = keys.clone(),
            goal = MessageValue::Text(goal_key(goal))
        ),
    }
}

/// What the owner reads before confirming.
async fn preview(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, Option<&space_person_request::Model>),
    checks: &[StandingCheck],
) -> Result<(BTreeMap<String, Value>, Vec<Message>), GoalError> {
    let pursuer = pursuer_name(write, caller, goal.id).await?;
    let open = preview_open_with_descendants(write.transaction(), goal.id).await?;
    let effects = ending_preview_lines(goal, pursuer.as_ref(), &open, PreviewCase::Joined);
    let effect_words: Vec<String> = effects.iter().map(Message::english).collect();
    let checks: Vec<_> = checks.iter().map(preview_check).collect();
    let record = BTreeMap::from([
        (
            "revision".to_owned(),
            json!(request.map_or(
                goal.confirmation_version.unwrap_or(goal.revision),
                |request| request.target_version
            )),
        ),
        ("checks".to_owned(), json!(checks)),
        ("effects".to_owned(), json!(effect_words)),
        (
            "decision_effects".to_owned(),
            json!(
                ending_preview_lines(goal, pursuer.as_ref(), &open, PreviewCase::ConfirmationCard)
                    .iter()
                    .map(|effect| {
                        json!({
                            "kind": if effect.id() == Some("goal-confirm-card-cancel") {
                                "cancel"
                            } else {
                                "other"
                            },
                            "words": effect.english(),
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        (
            "spend".to_owned(),
            json!(super::spend_words::preview(write, caller, goal).await?),
        ),
    ]);
    Ok((record, effects))
}

fn preview_check(check: &StandingCheck) -> PreviewCheck {
    PreviewCheck {
        key: check.check.key.clone(),
        wording: check.check.wording.clone(),
        state: check.check.state.clone(),
        state_line: check.check.state_line.clone(),
        source: check.reader_source(),
        evidence: check.evidence(),
        corroboration: check.corroboration.clone(),
    }
}

pub(super) async fn resolve(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, mut row): (&space_goal::Model, space_person_request::Model),
    (decision, text, act): (&str, Option<String>, RelayAct),
    (relay, from_step_up_page): (Option<&RelayContext>, bool),
) -> Result<(), GoalError> {
    let (channel, device, tool) = resolution_channel_and_tool(
        write.transaction(),
        caller,
        row.id,
        (relay.is_some(), from_step_up_page),
    )
    .await
    .map_err(goal_relay_error)?;
    let decision_id = primary_key();
    if let Some(relay) = relay {
        let target = RelayTarget::Goal {
            goal,
            request: Some(&row),
        };
        relay
            .record(write, caller, target, (None, decision_id, act, None, None))
            .await
            .map_err(goal_relay_error)?;
    }
    row.status = "resolved".into();
    row.decision_id = Some(decision_id);
    row.decided_by = Some(require_stored_id(caller.person_id())?);
    row.decided_at = Some(stored_time(write.now_millis()?)?);
    row.decided_channel = Some(channel.into());
    row.decided_device = device;
    row.decided_tool = tool;
    row.resolution_decision = Some(decision.into());
    row.resolution_text = text;
    confirmation::save(write, caller, &row, REQUEST_RESOLVED).await
}

pub(super) fn goal_relay_error(error: PersonRequestError) -> GoalError {
    match error {
        PersonRequestError::Caller(error) => GoalError::Caller(error),
        PersonRequestError::Database(error) => GoalError::Database(error),
        PersonRequestError::NotFound => GoalError::NotFound,
        PersonRequestError::NeedsClick(wait) => GoalError::NeedsClick(wait),
        PersonRequestError::RelayNotAllowed(detail) => GoalError::RelayNotAllowed(detail),
        PersonRequestError::Validation { field, detail } => GoalError::Validation {
            field: field.to_owned(),
            detail,
        },
        PersonRequestError::TooManyCharacters { field, .. } => GoalError::Validation {
            field: field.to_owned(),
            detail: error.message(),
        },
        other => GoalError::Internal(anyhow::anyhow!(other)),
    }
}

fn repeat_relay_error(error: PersonRequestError) -> SpaceError {
    match error {
        PersonRequestError::Caller(error) => SpaceError::Caller(error),
        PersonRequestError::Database(error) => SpaceError::Database(error),
        PersonRequestError::NotFound => SpaceAccessError::NotFound.into(),
        PersonRequestError::RelayNotAllowed(detail) => {
            SpaceAccessError::RelayNotAllowed(detail).into()
        }
        other => SpaceError::Internal(anyhow::anyhow!(other)),
    }
}

async fn refresh_health(
    write: &mut Write<'_>,
    row: &space_goal::Model,
) -> Result<space_goal::Model, GoalError> {
    let latest = latest_row(write, row.id).await?;
    let now = health::now(write)?;
    update_goal(write, row, latest.as_ref(), now).await
}

async fn tell_pursuer_not_yet(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, request, reason): (Uuid, Option<Uuid>, String),
) -> Result<(), GoalError> {
    let Some(pursuit) = latest_row(write, goal)
        .await?
        .filter(|pursuit| pursuit.ended_at.is_none())
    else {
        return Ok(());
    };
    let arrival = NewArrival::goal_not_yet(
        (pursuit.space_id, pursuit.agent_id),
        (pursuit.id, request, reason),
        require_stored_id(caller.person_id())?,
        stored_time(write.now_millis()?)?,
    );
    write.queue_arrival(pursuit.tenant_id, arrival);
    Ok(())
}

async fn render_goal(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    row: space_goal::Model,
) -> Result<GoalWrite, GoalError> {
    let at = (write.transaction(), write.state(), caller);
    render(at, row, space, None).await
}

async fn done(
    write: &Write<'_>,
    caller: &Caller,
    row: space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<ConfirmGoalOutcome, GoalError> {
    Ok(ConfirmGoalOutcome::Done(Box::new(
        render_goal(write, caller, space, row).await?,
    )))
}
