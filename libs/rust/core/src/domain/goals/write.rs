use chrono::Utc;
use lorebay_messages::message;
use sea_orm::{Set, prelude::DateTimeWithTimeZone};
use serde_json::{Value, json};
use uuid::Uuid;

use super::input::{deciding_person, invalid, is_target_sentence, validate};
use super::propose::{ProposedGoal, ProposedGoalCheck};
use super::read::render;
use super::{GoalCheckKind, GoalError, GoalOffer, GoalWrite, NewGoal};
use super::{GoalState, NewGoalCheck};
use crate::domain::id::primary_key;
use crate::domain::request_decide::channel;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space_membership};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space, space_goal, space_goal_check, space_goal_term_check, space_goal_terms};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalRepository, GoalTermCheckRepository, GoalTermsRepository,
    MemberRepository, SpaceRepository,
};
use crate::{
    CallTarget, Caller, LinkKind, SpaceAccessError, SpaceEntry, SpaceRole, Write, WriteOperation,
    messages, open_space, reserve_link_token,
};

/// Sets a goal, holding its owner's effective membership through commit.
pub async fn set_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    mut input: NewGoal,
) -> Result<GoalWrite, GoalError> {
    write
        .begin_operation(caller, WriteOperation::SetGoal, CallTarget::Space(space))
        .await??;
    let authorized = authorize_setting(write, caller, space, input.offer_to.is_some()).await?;
    let now = stored_time(write.now_millis()?)?;
    validate(
        &mut input,
        now.with_timezone(&Utc).date_naive(),
        &write.state().settings().core.texts,
    )?;
    let (deciders, gates) = resolve_people(write, caller, &authorized, &input).await?;
    let row = insert_goal(
        write,
        caller,
        authorized.space.id,
        &input,
        (now, GoalState::Active),
    )
    .await?;
    insert_terms(write, caller, &row, (&input, None), (gates, now)).await?;
    insert_checks(write, caller, &row, (&input, None), (&deciders, now)).await?;
    let row = super::periods::initialize(write, row).await?;
    write.record_metadata(
        WriteOperation::SetGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [("version".into(), json!(1))].into(),
    );
    if let Some(to) = input.offer_to {
        super::offer::open_offer(
            write,
            caller,
            (&authorized, &row),
            GoalOffer { to, quote: None },
        )
        .await?;
    }
    render(
        (write.transaction(), write.state(), caller),
        row,
        &authorized,
        None,
    )
    .await
}

async fn authorize_setting(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    offering: bool,
) -> Result<AuthorizedSpace, GoalError> {
    let mut authorized =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    caller.person()?;
    if offering {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&authorized.space.id.to_string())
            .await?;
    }
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let member = if offering {
        members
            .by_space_and_account(&authorized.space.id.to_string(), caller.person_id())
            .await?
    } else {
        members
            .share_person(authorized.space.id, caller.person_id())
            .await?
    }
    .ok_or(GoalError::NotFound)?;
    authorized.role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    if authorized.role == SpaceRole::Viewer {
        return Err(SpaceAccessError::GoalRoleRequired {
            space: authorized.space.name.clone(),
        }
        .into());
    }
    authorized.space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    Ok(authorized)
}

pub(super) async fn resolve_people(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    input: &NewGoal,
) -> Result<(Vec<Option<Uuid>>, Value), GoalError> {
    let mut deciders = Vec::new();
    // Each check and gate names a possibly distinct person whose live role must be checked.
    for check in &input.checks {
        deciders.push(if check.kind == Some(GoalCheckKind::Judgment) {
            Some(
                deciding_person(write.transaction(), caller, space, check.decider.as_deref())
                    .await?,
            )
        } else {
            None
        });
    }
    let mut gates = Vec::new();
    for gate in &input.gates {
        let person = deciding_person(write.transaction(), caller, space, Some(&gate.person))
            .await
            .map_err(|error| match error {
                GoalError::DeciderNotAllowed(refusal) => invalid("gates.person", refusal.message()),
                error => error,
            })?;
        gates.push(json!({"id": primary_key(), "wording": quoted(&gate.wording, caller), "person_id": person}));
    }
    Ok((deciders, json!(gates)))
}

pub(super) async fn insert_goal(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
    input: &NewGoal,
    (now, state): (DateTimeWithTimeZone, GoalState),
) -> Result<space_goal::Model, GoalError> {
    let tx = write.transaction();
    let stored_state = enum_text(state)?;
    let number = SpaceRepository::builder()
        .connection(tx)
        .build()
        .take_number(&space.to_string(), space::Column::NextGoalNumber)
        .await?;
    Ok(GoalRepository::builder()
        .connection(tx)
        .build()
        .insert(space_goal::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            space_id: Set(space),
            number: Set(number),
            link_token: Set(reserve_link_token(
                tx,
                LinkKind::Goal,
                write.state().settings().core.short_link_tries,
            )
            .await?),
            title: Set(input.title.clone()),
            state: Set(stored_state.clone()),
            kind: Set(if input.period.is_some() {
                "standing"
            } else {
                "finite"
            }
            .into()),
            owner_person_id: Set(require_stored_id(caller.person_id())?),
            terms_version: Set(1),
            revision: Set(1),
            next_check_number: Set(i64::try_from(input.checks.len())
                .map_err(anyhow::Error::from)?
                + 1),
            health: Set(None),
            health_rules: Set(None),
            health_due_at: Set(None),
            finished_at: Set(None),
            finished_by_person_id: Set(None),
            drop_reason: Set(None),
            active_since: Set(now),
            passed_from_person_id: Set(None),
            passed_cause: Set(None),
            passed_at: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        })
        .await?)
}

pub(super) async fn insert_terms(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (input, proposed): (&NewGoal, Option<&ProposedGoal>),
    (gates, now): (Value, DateTimeWithTimeZone),
) -> Result<(), GoalError> {
    let budget = input.budget.as_ref();
    GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_terms::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            goal_id: Set(row.id),
            version: Set(1),
            title: Set(input.title.clone()),
            outcome: Set(proposed.map_or_else(
                || quoted(&input.outcome, caller),
                |p| p.outcome.marked(caller),
            )),
            constraints: Set(input.constraints.as_deref().map(|text| {
                proposed
                    .and_then(|p| p.constraints.as_ref())
                    .map_or_else(|| quoted(text, caller), |t| t.marked(caller))
            })),
            deadline: Set(input.period.is_none().then(|| input.due.clone())),
            period: Set(input.period.clone()),
            cadence: Set(input
                .period
                .as_deref()
                .map(super::standing::cadence)
                .transpose()?
                .map_or_else(
                    || input.cadence.clone().unwrap_or_else(|| "weekly".into()),
                    str::to_owned,
                )),
            budget_amount: Set(budget.map(|b| b.amount)),
            budget_unit: Set(budget.map(|b| b.unit.clone())),
            budget_words: Set(budget_words(input, proposed, caller)),
            gates: Set(gates),
            reopened_from_achieved: Set(false),
            made_by_person_id: Set(require_stored_id(caller.person_id())?),
            decision_id: Set(None),
            edited: Set(false),
            takes_back_decision_id: Set(None),
            made_channel: Set(channel(caller).into()),
            made_at: Set(now),
            created_at: Set(now),
        })
        .await?;
    Ok(())
}

pub(super) async fn insert_checks(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (input, proposed): (&NewGoal, Option<&ProposedGoal>),
    (deciders, now): (&[Option<Uuid>], DateTimeWithTimeZone),
) -> Result<(), GoalError> {
    let mut identities = Vec::new();
    let mut terms = Vec::new();
    for (position, (check, decider)) in input.checks.iter().zip(deciders).enumerate() {
        let id = primary_key();
        let number = i64::try_from(position + 1).map_err(anyhow::Error::from)?;
        identities.push(space_goal_check::ActiveModel {
            id: Set(id),
            tenant_id: Set(row.tenant_id),
            goal_id: Set(row.id),
            number: Set(number),
            created_at: Set(now),
        });
        let target = check.target.as_ref();
        terms.push(space_goal_term_check::ActiveModel {
            goal_id: Set(row.id),
            version: Set(1),
            check_id: Set(id),
            tenant_id: Set(row.tenant_id),
            position: Set(i32::try_from(position).map_err(anyhow::Error::from)?),
            wording: Set(check_wording(
                check,
                proposed.map(|p| &p.checks[position]),
                caller,
            )?),
            wording_version: Set(1),
            evidence_needed: Set(check.evidence_needed.as_deref().map(|text| {
                proposed
                    .and_then(|p| p.checks[position].evidence_needed.as_ref())
                    .map_or_else(|| quoted(text, caller), |t| t.marked(caller))
            })),
            kind: Set(enum_text(check.kind.unwrap_or(GoalCheckKind::PassFail))?),
            target_name: Set(target.map(|t| t.name.clone())),
            target_unit: Set(target.map(|t| t.unit.clone())),
            target_direction: Set(target.map(|t| enum_text(t.direction)).transpose()?),
            target_baseline: Set(target.map(|t| t.baseline)),
            target_value: Set(target.map(|t| t.target)),
            decider_person_id: Set(*decider),
        });
    }
    let tx = write.transaction();
    GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .insert_many(identities)
        .await?;
    GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .insert_many(terms)
        .await?;
    Ok(())
}

pub(super) fn enum_text(value: impl serde::Serialize) -> Result<String, GoalError> {
    serde_json::to_value(value)
        .map_err(anyhow::Error::from)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow::anyhow!("Goal enum must be a string").into())
}

pub(super) fn quoted(text: &str, caller: &Caller) -> Value {
    json!({"parts": [{"quoted": text, "by": caller.person_id()}]})
}

fn check_wording(
    check: &NewGoalCheck,
    proposed: Option<&ProposedGoalCheck>,
    caller: &Caller,
) -> Result<Value, GoalError> {
    let wording = check.wording.as_deref().ok_or_else(|| {
        invalid(
            "checks.wording",
            message!(messages, "core-validation-failed-goal-words-required"),
        )
    })?;
    Ok(match proposed {
        None => check_words(check, wording, caller),
        Some(check) => check
            .wording
            .as_ref()
            .map_or_else(|| inferred(wording), |text| text.marked(caller)),
    })
}

/// Quotes a person's words; Lorebay's own target sentence is never theirs.
pub(super) fn check_words(check: &NewGoalCheck, wording: &str, caller: &Caller) -> Value {
    if is_target_sentence(check) {
        inferred(wording)
    } else {
        quoted(wording, caller)
    }
}

fn inferred(text: &str) -> Value {
    json!({"parts": [{"inferred": text}]})
}

fn budget_words(
    input: &NewGoal,
    proposed: Option<&ProposedGoal>,
    caller: &Caller,
) -> Option<Value> {
    let words = input.budget.as_ref()?.words.as_deref()?;
    Some(proposed.map_or_else(
        || quoted(words, caller),
        |proposal| {
            proposal
                .budget
                .as_ref()
                .and_then(|b| b.words.as_ref())
                .map_or_else(
                    || json!({"parts":[{"inferred":words}]}),
                    |text| text.marked(caller),
                )
        },
    ))
}
