use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;

use lorebay_messages::{Message, Value, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel};
use serde_json::json;
use uuid::Uuid;

use super::change::{
    Draft, check_index, draft, goal_key, named_check, preserve_check, require_state, text_words,
};
use super::check_state::{
    Board, FAILED, NOT_CHECKED, PASSED, absent_deciders, advance, deciding, has_evidence,
};
use super::confirmation::{self, Touched};
use super::health;
use super::input::{TEXT_LIMIT, UNIT_LIMIT, clean, invalid};
use super::pursuit::{PursuitTarget, enter, latest_row, named_agents, update_goal};
use super::verifying::verifies;
use super::words::{self, Names};
use super::{GoalAgent, GoalError, GoalVerdict, NewFinding, NewGoalReading, RecordedFinding};
use crate::domain::agent_file_links::LinkAddress;
use crate::domain::id::primary_key;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::live::readable_live_tasks;
use crate::domain::pins::target::Resolver;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::domain::stored::{require_stored_id, stored_id};
use crate::entity::{
    space_goal, space_goal_check, space_goal_finding, space_goal_pursuit, space_goal_term_check,
    space_goal_verifier,
};
use crate::operation::object_refs;
use crate::repository::{
    AgentFileVersionRepository, GoalCheckRepository, GoalFindingRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRepository, GoalTermCheckRepository, GoalTermsRepository,
    GoalVerifierRepository, unique_uuids,
};
use crate::{
    CallTarget, Caller, FINDING_ADDED, LibraryState, OperationAccess, OperationHandle, TargetKind,
    Write, WriteOperation, messages,
};
use crate::{PersonRequestError, PinError, PinTargetKind, TaskError};

/// Records one finding on a check, from a person or an agent that pursues or verifies the goal.
///
/// A person must give the wording version they read and a link or a note.
pub async fn add_finding(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    check: &str,
    input: NewFinding,
) -> Result<RecordedFinding, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::AddFinding).await?;
    require_state(write, &row).await?;
    let pursuit = latest_row(write, row.id).await?;
    let pursuer = pursuit
        .as_ref()
        .filter(|pursuit| pursuit.ended_at.is_none());
    require_role(write, caller, &row, pursuer).await?;
    let draft = draft(write, &row).await?;
    let identities = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    // The check is part of the address, so an unknown one is a missing record.
    let (number, worded) = check_by_reference(&row, &draft, &identities, check, "check")
        .map_err(|_| GoalError::NotFound)?;
    let mut findings = record_findings(
        write,
        (caller, &space),
        (&row, pursuer, WriteOperation::AddFinding),
        vec![FindingInput {
            number,
            check: worded,
            evidence_version_id: evidence_version(write, caller, &space, input.evidence.as_deref())
                .await?,
            input,
            round_id: None,
            evidence_agent_id: None,
        }],
    )
    .await
    .map_err(|(_, err)| err)?;
    let finding = findings.pop().ok_or(GoalError::NotFound)?;
    let updated = update_goal(write, &row, pursuit.as_ref(), health::now(write)?).await?;
    let at = (write.transaction(), write.state());
    recorded(at, caller, updated, &space, finding).await
}

pub(super) struct FindingInput<'a> {
    pub number: i64,
    pub check: &'a space_goal_term_check::Model,
    pub input: NewFinding,
    pub round_id: Option<Uuid>,
    pub evidence_agent_id: Option<Uuid>,
    pub evidence_version_id: Option<Uuid>,
}

struct ValidatedFinding<'a> {
    check: &'a space_goal_term_check::Model,
    round_id: Option<Uuid>,
    evidence_agent_id: Option<Uuid>,
    evidence_version_id: Option<Uuid>,
    verdict: &'static str,
    reading: Option<(f64, String)>,
    evidence_link: Option<String>,
    evidence_note: Option<String>,
}

/// What tells a reopening from a rewording, for findings that name an older wording version.
#[derive(Default)]
struct OlderWordings {
    reopened_versions: HashSet<i64>,
    read: Vec<space_goal_term_check::Model>,
}

/// Checks the findings in order, so a refusal names the first one refused.
async fn validate_findings<'a>(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    items: Vec<FindingInput<'a>>,
) -> Result<Vec<ValidatedFinding<'a>>, (Option<usize>, GoalError)> {
    let older = load_older_wordings(write, &items)
        .await
        .map_err(|err| (None, err))?;
    items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            validate_finding(caller, row, &older, item).map_err(|err| (Some(idx), err))
        })
        .collect()
}

async fn load_older_wordings(
    write: &Write<'_>,
    items: &[FindingInput<'_>],
) -> Result<OlderWordings, GoalError> {
    let older: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let given = item.input.wording_version?;
            (1..item.check.wording_version)
                .contains(&given)
                .then_some((item.check, given))
        })
        .collect();
    if older.is_empty() {
        return Ok(OlderWordings::default());
    }
    let mut current: Vec<_> = older
        .iter()
        .map(|(check, _)| (check.goal_id, check.wording_version))
        .collect();
    current.sort_unstable();
    current.dedup();
    let reopened_versions: HashSet<_> = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .current_for(&current)
        .await?
        .into_iter()
        .filter(|terms| terms.reopened_from_achieved)
        .map(|terms| terms.version)
        .collect();
    let mut given: Vec<_> = older
        .iter()
        .filter(|(check, _)| reopened_versions.contains(&check.wording_version))
        .map(|&(check, given)| (check.goal_id, given))
        .collect();
    given.sort_unstable();
    given.dedup();
    let read = if given.is_empty() {
        Vec::new()
    } else {
        GoalTermCheckRepository::builder()
            .connection(write.transaction())
            .build()
            .for_versions(&given)
            .await?
    };
    Ok(OlderWordings {
        reopened_versions,
        read,
    })
}

fn validate_finding<'a>(
    caller: &Caller,
    row: &space_goal::Model,
    older: &OlderWordings,
    item: FindingInput<'a>,
) -> Result<ValidatedFinding<'a>, GoalError> {
    require_wording(
        caller,
        row,
        older,
        (item.number, item.check),
        item.input.wording_version,
    )?;
    let (verdict, reading) = judge(
        item.number,
        item.check,
        item.input.verdict,
        item.input.reading,
    )?;
    let (evidence_link, evidence_note) = evidence(caller, item.input.evidence, item.input.note)?;
    Ok(ValidatedFinding {
        check: item.check,
        round_id: item.round_id,
        evidence_agent_id: item.evidence_agent_id,
        evidence_version_id: item.evidence_version_id,
        verdict,
        reading,
        evidence_link,
        evidence_note,
    })
}

struct FindingWriteContext {
    person_id: Uuid,
    now: chrono::DateTime<chrono::FixedOffset>,
    pursuit_independent: bool,
    served_checks: HashSet<Uuid>,
    absent: HashMap<Uuid, super::check_state::Absence>,
    latest_by_check: HashMap<Uuid, space_goal_finding::Model>,
}

async fn load_write_context(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    validated: &[ValidatedFinding<'_>],
) -> Result<FindingWriteContext, GoalError> {
    let person_id = require_stored_id(caller.person_id())?;
    let now = health::now(write)?.fixed_offset();
    let pursuit_independent = independent(write, caller, row.id).await?;
    let served_checks = if pursuit_independent && let Some(agent) = caller.agent_id() {
        let pairs: Vec<_> = validated
            .iter()
            .map(|item| (agent, item.check.check_id))
            .collect();
        GoalPlanRepository::builder()
            .connection(write.transaction())
            .build()
            .claim_serving_tasks(row.id, &pairs)
            .await?
            .into_keys()
            .map(|(_, check_id)| check_id)
            .collect()
    } else {
        HashSet::new()
    };
    let decider_checks: Vec<_> = validated
        .iter()
        .filter_map(|item| item.check.decider_person_id.map(|_| item.check.clone()))
        .collect();
    let absent = if caller.is_agent() || decider_checks.is_empty() {
        HashMap::new()
    } else {
        // No member lock: it would turn the lock order around after the goal lock.
        absent_deciders(write.transaction(), row.space_id, &decider_checks).await?
    };
    let latest_rows = GoalFindingRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_by_wording(row.id)
        .await?;
    let mut latest_by_check: HashMap<Uuid, space_goal_finding::Model> = HashMap::new();
    for existing in latest_rows {
        latest_by_check
            .entry(existing.check_id)
            .and_modify(|current| {
                if existing.number > current.number {
                    *current = existing.clone();
                }
            })
            .or_insert(existing);
    }
    Ok(FindingWriteContext {
        person_id,
        now,
        pursuit_independent,
        served_checks,
        absent,
        latest_by_check,
    })
}

fn build_finding_row(
    caller: &Caller,
    row: &space_goal::Model,
    context: &mut FindingWriteContext,
    item: &ValidatedFinding<'_>,
) -> (space_goal_finding::Model, String) {
    let sets_state = match item.check.decider_person_id {
        None => true,
        Some(_) if caller.is_agent() => false,
        Some(named) => {
            Some(deciding(named, row.owner_person_id, &context.absent))
                == stored_id(caller.person_id())
        }
    };
    let (reading_value, reading_unit) = item.reading.clone().unzip();
    let mut finding = space_goal_finding::Model {
        id: primary_key(),
        tenant_id: row.tenant_id,
        goal_id: row.id,
        check_id: item.check.check_id,
        number: 0,
        wording_version: item.check.wording_version,
        person_id: context.person_id,
        agent_id: caller.agent_id(),
        independent: context.pursuit_independent
            && !context.served_checks.contains(&item.check.check_id),
        sets_state,
        verdict: item.verdict.into(),
        reading_value,
        reading_unit,
        evidence_link: item.evidence_link.clone(),
        evidence_note: item.evidence_note.clone(),
        state: NOT_CHECKED.into(),
        state_finding_id: None,
        failures: 0,
        failing_since: None,
        round_id: item.round_id,
        evidence_agent_id: item.evidence_agent_id,
        evidence_version_id: item.evidence_version_id,
        created_at: context.now,
    };
    let last = context.latest_by_check.get(&finding.check_id).cloned();
    finding.number = last.as_ref().map_or(0, |last| last.number) + 1;
    let previous = last.filter(|last| last.wording_version == finding.wording_version);
    advance(previous.as_ref(), &mut finding);
    let before = previous.map_or_else(|| NOT_CHECKED.into(), |previous| previous.state);
    context
        .latest_by_check
        .insert(finding.check_id, finding.clone());
    (finding, before)
}

/// Validates, inserts and records findings in bulk; callers run `update_goal` once afterwards.
pub(super) async fn record_findings(
    write: &mut Write<'_>,
    (caller, space): (&Caller, &AuthorizedSpace),
    (row, pursuer, operation): (
        &space_goal::Model,
        Option<&space_goal_pursuit::Model>,
        WriteOperation,
    ),
    items: Vec<FindingInput<'_>>,
) -> Result<Vec<space_goal_finding::Model>, (Option<usize>, GoalError)> {
    let findings = insert_findings(write, caller, (row, pursuer, operation), items).await?;
    if !findings.is_empty() {
        confirmation::sync(
            write,
            (caller, space),
            row,
            Touched::Finding(row.revision + 1),
        )
        .await
        .map_err(|err| (None, err))?;
    }
    Ok(findings)
}

pub(super) async fn insert_findings(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuer, operation): (
        &space_goal::Model,
        Option<&space_goal_pursuit::Model>,
        WriteOperation,
    ),
    items: Vec<FindingInput<'_>>,
) -> Result<Vec<space_goal_finding::Model>, (Option<usize>, GoalError)> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let validated = validate_findings(write, caller, row, items).await?;
    if operation != WriteOperation::ConfirmGoal {
        let ids = unique_uuids(
            &validated
                .iter()
                .filter_map(|item| item.evidence_version_id)
                .collect::<Vec<_>>(),
        );
        AgentFileVersionRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_ids(ids)
            .await
            .map_err(|err| (None, err.into()))?;
    }
    let mut context = load_write_context(write, caller, row, &validated)
        .await
        .map_err(|err| (None, err))?;
    let mut findings = Vec::with_capacity(validated.len());
    let mut befores = Vec::with_capacity(validated.len());
    for item in &validated {
        let (finding, before) = build_finding_row(caller, row, &mut context, item);
        findings.push(finding);
        befores.push(before);
    }
    GoalFindingRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(
            findings
                .iter()
                .cloned()
                .map(IntoActiveModel::into_active_model)
                .collect(),
        )
        .await
        .map_err(|err| (None, err.into()))?;
    for ((finding, item), before) in findings.iter().zip(&validated).zip(&befores) {
        record(write, caller, row, (finding, item.check, before), operation);
        if before != &finding.state
            && let Some(pursuit) = pursuer.filter(|p| caller.agent_id() != Some(p.agent_id))
        {
            let arrival = NewArrival::check_flipped(
                (pursuit.space_id, pursuit.agent_id),
                finding.id,
                finding.person_id,
                finding.created_at,
            );
            write.queue_arrival(row.tenant_id, arrival);
        }
    }
    Ok(findings)
}

/// Reads a recorded finding with its check as it stands, as a repeated write answers.
pub async fn read_finding(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    finding: Uuid,
) -> Result<RecordedFinding, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, space) = readable_goal(handle, caller, goal).await?;
                let finding = GoalFindingRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(&[finding])
                    .await?
                    .pop()
                    .filter(|finding| finding.goal_id == row.id)
                    .ok_or(GoalError::NotFound)?;
                recorded((tx, state), caller, row, &space, finding).await
            },
        )
        .await
}

/// The ID of the check a key or ID names on a goal, removed checks included.
pub async fn goal_check_id(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    check: &str,
) -> Result<Uuid, GoalError> {
    let target = CallTarget::Object(TargetKind::Goal, goal);
    state
        .run_read(caller, "get_goal", target, async |handle| {
            let tx = handle.transaction();
            let (row, _) = readable_goal(handle, caller, goal).await?;
            let identities = GoalCheckRepository::builder()
                .connection(tx)
                .build()
                .for_goal(row.id)
                .await?;
            named_check(&identities, check)
                .map(|identity| identity.id)
                .ok_or(GoalError::NotFound)
        })
        .await
}

pub(super) async fn readable_goal(
    handle: OperationHandle<'_>,
    caller: &Caller,
    goal: &str,
) -> Result<(space_goal::Model, AuthorizedSpace), GoalError> {
    let row = GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(goal)
        .await?
        .ok_or(GoalError::NotFound)?;
    let space = check_space(
        OperationAccess::Read(handle),
        caller,
        &row.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    Ok((row, space))
}

/// `passed` or `failed`, with the value and unit of the reading it came from.
type Judged = (&'static str, Option<(f64, String)>);

/// Refuses an agent with no role on the goal.
async fn require_role(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    pursuer: Option<&space_goal_pursuit::Model>,
) -> Result<(), GoalError> {
    if !caller.is_agent() || pursuer.is_some_and(|p| caller.agent_id() == Some(p.agent_id)) {
        return Ok(());
    }
    if verifies(write, row.id, require_stored_id(caller.agent()?)?).await? {
        return Ok(());
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "agent-only refusal stays English"
    )]
    let detail = Message::verbatim(format!(
        "Join {} as verifying before you record a finding on it.",
        goal_key(row)
    ));
    Err(GoalError::NotJoined(detail))
}

/// A person's finding is independent; an agent's only outside every pursuer's party.
async fn independent(write: &Write<'_>, caller: &Caller, goal: Uuid) -> Result<bool, GoalError> {
    let Some(agent) = caller.agent_id() else {
        return Ok(true);
    };
    let sponsor = require_stored_id(caller.person_id())?;
    let pursuits = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal)
        .await?;
    Ok(!pursuits
        .iter()
        .any(|pursuit| pursuit.agent_id == agent || pursuit.sponsor_person_id == sponsor))
}

/// The current check a key or ID names, with its number.
pub(super) fn check_by_reference<'a>(
    row: &space_goal::Model,
    draft: &'a Draft,
    identities: &[space_goal_check::Model],
    reference: &str,
    field: &'static str,
) -> Result<(i64, &'a space_goal_term_check::Model), GoalError> {
    let index = check_index(row, draft, identities, reference, field)?;
    let check = &draft.checks[index];
    let number = identities
        .iter()
        .find(|identity| identity.id == check.check_id)
        .ok_or_else(|| {
            invalid(
                field,
                message!(
                    messages,
                    "core-validation-failed-goal-no-check",
                    goal = Value::Text(goal_key(row)),
                    reference = Value::Text(reference.to_owned())
                ),
            )
        })?
        .number;
    Ok((number, check))
}

fn require_wording(
    caller: &Caller,
    row: &space_goal::Model,
    older: &OlderWordings,
    (number, check): (i64, &space_goal_term_check::Model),
    given: Option<i64>,
) -> Result<(), GoalError> {
    let Some(given) = given else {
        if caller.is_agent() {
            return Ok(());
        }
        return Err(invalid(
            "wording_version",
            message!(
                messages,
                "core-validation-failed-goal-wording-version-required"
            ),
        ));
    };
    if given < 1 || given > row.terms_version {
        return Err(invalid(
            "wording_version",
            message!(
                messages,
                "core-validation-failed-goal-wording-version-range",
                goal = Value::Text(goal_key(row)),
                max = Value::Count(row.terms_version)
            ),
        ));
    }
    if given >= check.wording_version || only_reopened(older, check, given)? {
        return Ok(());
    }
    let kind = if check.kind == "target" {
        "target"
    } else {
        "other"
    };
    Err(GoalError::CheckChanged(message!(
        messages,
        "goal-check-changed-finding",
        kind = Value::Text(kind.to_owned()),
        check = Value::Text(format_key(KeyKind::Check, number)),
        version = Value::Count(check.wording_version),
        wording = Value::Text(text_words(&check.wording)?)
    )))
}

/// Whether reopening alone moved the check past the version given, so its words still hold.
fn only_reopened(
    older: &OlderWordings,
    check: &space_goal_term_check::Model,
    given: i64,
) -> Result<bool, GoalError> {
    if !older.reopened_versions.contains(&check.wording_version) {
        return Ok(false);
    }
    let read = older
        .read
        .iter()
        .find(|read| read.version == given && read.check_id == check.check_id);
    let Some(read) = read else {
        return Ok(false);
    };
    let mut kept = check.clone();
    kept.wording_version = 0;
    preserve_check(read, &mut kept, &None)?;
    Ok(kept.wording_version == read.wording_version)
}

/// The verdict the input gives, with the reading it came from on a target check.
fn judge(
    number: i64,
    check: &space_goal_term_check::Model,
    verdict: Option<GoalVerdict>,
    reading: Option<NewGoalReading>,
) -> Result<Judged, GoalError> {
    if verdict.is_some() && reading.is_some() {
        return Err(invalid(
            "verdict",
            message!(messages, "core-validation-failed-goal-verdict-or-reading"),
        ));
    }
    if check.kind != "target" {
        if reading.is_some() {
            return Err(GoalError::NotTargetCheck { check: number });
        }
        return match verdict {
            Some(GoalVerdict::Fail) => Ok((FAILED, None)),
            Some(GoalVerdict::Pass) => Ok((PASSED, None)),
            None => Err(invalid(
                "verdict",
                message!(messages, "core-validation-failed-goal-verdict-required"),
            )),
        };
    }
    judge_reading(number, check, reading)
}

fn judge_reading(
    number: i64,
    check: &space_goal_term_check::Model,
    reading: Option<NewGoalReading>,
) -> Result<Judged, GoalError> {
    let (Some(expected), Some(target), Some(direction)) = (
        &check.target_unit,
        check.target_value,
        &check.target_direction,
    ) else {
        return Err(anyhow::anyhow!("Missing goal target fields").into());
    };
    let Some(NewGoalReading {
        value: Some(value),
        unit: Some(mut unit),
    }) = reading
    else {
        return Err(invalid(
            "reading",
            message!(
                messages,
                "core-validation-failed-goal-reading-required",
                check = Value::Text(format_key(KeyKind::Check, number)),
                expected = Value::Text(expected.clone())
            ),
        ));
    };
    if !value.is_finite() {
        return Err(invalid(
            "reading.value",
            message!(messages, "core-validation-failed-goal-reading-finite"),
        ));
    }
    clean(&mut unit, "reading.unit", UNIT_LIMIT)?;
    if &unit != expected {
        return Err(GoalError::ReadingUnit {
            check: number,
            given: unit,
            expected: expected.clone(),
        });
    }
    let met = if direction == "at_most" {
        value <= target
    } else {
        value >= target
    };
    Ok((if met { PASSED } else { FAILED }, Some((value, unit))))
}

/// The cleaned link and note; a person needs one of them.
fn evidence(
    caller: &Caller,
    link: Option<String>,
    note: Option<String>,
) -> Result<(Option<String>, Option<String>), GoalError> {
    if caller.is_agent() && note.is_some() {
        #[expect(
            clippy::disallowed_methods,
            reason = "agent-only refusal stays English"
        )]
        let detail = Message::verbatim("Only a person can add a note.");
        return Err(invalid("note", detail));
    }
    let link = link
        .map(|link| {
            LinkAddress::try_from(link)
                .map(String::from)
                .map_err(|error| invalid("evidence", error.message()))
        })
        .transpose()?;
    let note = note
        .map(|mut note| clean(&mut note, "note", TEXT_LIMIT).map(|()| note))
        .transpose()?;
    if !caller.is_agent() && link.is_none() && note.is_none() {
        return Err(invalid(
            "evidence",
            message!(messages, "core-validation-failed-goal-evidence-required"),
        ));
    }
    Ok((link, note))
}

fn record(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (finding, check, before): (
        &space_goal_finding::Model,
        &space_goal_term_check::Model,
        &str,
    ),
    operation: WriteOperation,
) {
    let mut metadata = BTreeMap::from([
        ("finding_id".into(), json!(finding.id)),
        ("check_id".into(), json!(finding.check_id)),
        ("kind".into(), json!(check.kind)),
        ("wording_version".into(), json!(finding.wording_version)),
        ("verdict".into(), json!(finding.verdict)),
        ("independent".into(), json!(finding.independent)),
        ("from".into(), json!(before)),
        ("to".into(), json!(finding.state)),
    ]);
    if let Some(value) = finding.reading_value {
        metadata.insert("reading_value".into(), json!(value));
    }
    write.record_kind_metadata(
        operation,
        FINDING_ADDED,
        &caller.tenant_id,
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            metadata,
        ),
    );
}

/// Renders a stored finding, its check and the sentence about it.
pub(super) async fn recorded(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    row: space_goal::Model,
    space: &AuthorizedSpace,
    finding: space_goal_finding::Model,
) -> Result<RecordedFinding, GoalError> {
    recorded_many((tx, state), caller, row, space, vec![finding])
        .await?
        .pop()
        .ok_or(GoalError::NotFound)
}

/// Renders a batch of stored findings on one goal, loading shared check and name state once.
pub(super) async fn recorded_many(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    row: space_goal::Model,
    space: &AuthorizedSpace,
    findings: Vec<space_goal_finding::Model>,
) -> Result<Vec<RecordedFinding>, GoalError> {
    if findings.is_empty() {
        return Ok(Vec::new());
    }
    let selected = resolve_finding_checks(tx, &row, &findings).await?;
    let unique_checks = unique_term_checks(&selected);
    let identities = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(row.id)
        .await?;
    let numbers: HashMap<_, _> = identities.iter().map(|id| (id.id, id.number)).collect();
    let board = Board::load(
        (tx, state, Some(caller)),
        &row,
        &space.space.name,
        (&unique_checks, row.terms_version),
        &findings,
    )
    .await?;
    let all_checks = [unique_checks.as_slice(), &board.worded].concat();
    let names = words::names(
        tx,
        &caller.tenant_id,
        (from_ref(&row), board.findings().chain(findings.iter())),
        &[],
        &all_checks,
    )
    .await?;
    let built = words::checks(&identities, &unique_checks, &names, &board)?;
    let checks_by_key: HashMap<_, _> = unique_checks
        .iter()
        .zip(built)
        .map(|(check, built)| ((check.check_id, check.version), built))
        .collect();
    let claims = load_claim_context((tx, state, caller), &row, &findings, &board).await?;
    findings
        .into_iter()
        .zip(selected)
        .map(|(finding, term_check)| {
            let number = *numbers.get(&finding.check_id).ok_or(GoalError::NotFound)?;
            let check = checks_by_key
                .get(&(finding.check_id, term_check.version))
                .cloned()
                .ok_or(GoalError::NotFound)?;
            let reason = claim_reason(&claims, &row, &finding, (&board, &names), number)?;
            Ok(RecordedFinding {
                finding: board.finding(&finding, &names)?,
                check,
                say: say(&board, &names, &row, (number, &finding), reason)?,
            })
        })
        .collect()
}

async fn resolve_finding_checks(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    findings: &[space_goal_finding::Model],
) -> Result<Vec<space_goal_term_check::Model>, GoalError> {
    let repository = GoalTermCheckRepository::builder().connection(tx).build();
    let current = repository.at_version(row.id, row.terms_version).await?;
    let mut missing: Vec<_> = findings
        .iter()
        .filter(|finding| {
            !current
                .iter()
                .any(|check| check.check_id == finding.check_id)
        })
        .map(|finding| (row.id, finding.wording_version))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    let archived = if missing.is_empty() {
        Vec::new()
    } else {
        repository.for_versions(&missing).await?
    };
    findings
        .iter()
        .map(|finding| {
            current
                .iter()
                .find(|check| check.check_id == finding.check_id)
                .or_else(|| {
                    archived.iter().find(|check| {
                        check.check_id == finding.check_id
                            && check.version == finding.wording_version
                    })
                })
                .cloned()
                .ok_or(GoalError::NotFound)
        })
        .collect()
}

fn unique_term_checks(
    checks: &[space_goal_term_check::Model],
) -> Vec<space_goal_term_check::Model> {
    let mut seen = HashSet::new();
    checks
        .iter()
        .filter(|check| seen.insert((check.check_id, check.version)))
        .cloned()
        .collect()
}

#[derive(Default)]
struct ClaimContext {
    verifiers: HashMap<Uuid, space_goal_verifier::Model>,
    pursuits: Vec<space_goal_pursuit::Model>,
    agents: HashMap<Uuid, GoalAgent>,
    served_tasks: HashMap<(Uuid, Uuid), i64>,
}

async fn load_claim_context(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    findings: &[space_goal_finding::Model],
    board: &Board,
) -> Result<ClaimContext, GoalError> {
    let claim_pairs = pass_claim_pairs(findings, board)?;
    if claim_pairs.is_empty() {
        return Ok(ClaimContext::default());
    }
    let verifiers: HashMap<_, _> = GoalVerifierRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .map(|row| (row.agent_id, row))
        .collect();
    let joined_pairs = joined_claim_pairs(findings, &verifiers, &claim_pairs);
    if joined_pairs.is_empty() {
        return Ok(ClaimContext {
            verifiers,
            ..ClaimContext::default()
        });
    }
    let pursuits = GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?;
    let shared_agents: Vec<_> = pursuits.iter().map(|pursuit| pursuit.agent_id).collect();
    let tenant = goal.tenant_id.to_string();
    let agents = named_agents(
        (tx, state),
        &tenant,
        &[goal.space_id],
        &unique_uuids(&shared_agents),
        Some(caller),
    )
    .await?;
    let served_tasks = named_serving_tasks((tx, state, caller), goal.id, &joined_pairs).await?;
    Ok(ClaimContext {
        verifiers,
        pursuits,
        agents,
        served_tasks,
    })
}

/// The task numbers that claim reasons may name; a task the caller can't read is never named.
async fn named_serving_tasks(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal_id: Uuid,
    pairs: &[(Uuid, Uuid)],
) -> Result<HashMap<(Uuid, Uuid), i64>, GoalError> {
    let serving = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .claim_serving_tasks(goal_id, pairs)
        .await?;
    let tasks: Vec<_> = serving.values().cloned().collect();
    let readable = readable_live_tasks(state, tx, Some(caller), &tasks).await?;
    Ok(serving
        .into_iter()
        .filter(|(_, task)| readable.contains(&task.id))
        .map(|(pair, task)| (pair, task.number))
        .collect())
}

fn pass_claim_pairs(
    findings: &[space_goal_finding::Model],
    board: &Board,
) -> Result<Vec<(Uuid, Uuid)>, GoalError> {
    let mut pairs = Vec::new();
    for finding in findings {
        let pass_claim = !finding.independent
            && finding.verdict != FAILED
            && has_evidence(finding)
            && board.worded(finding)?.kind != "judgment";
        if let Some(agent) = finding.agent_id.filter(|_| pass_claim) {
            pairs.push((agent, finding.check_id));
        }
    }
    Ok(pairs)
}

fn joined_claim_pairs(
    findings: &[space_goal_finding::Model],
    verifiers: &HashMap<Uuid, space_goal_verifier::Model>,
    claim_pairs: &[(Uuid, Uuid)],
) -> Vec<(Uuid, Uuid)> {
    findings
        .iter()
        .filter_map(|finding| {
            let agent = finding.agent_id?;
            let joined = verifiers
                .get(&agent)
                .is_some_and(|row| row.created_at <= finding.created_at);
            (joined && claim_pairs.contains(&(agent, finding.check_id)))
                .then_some((agent, finding.check_id))
        })
        .collect()
}

/// Why a verifying agent's pass is only a claim; the pursuing agent's needs no reason.
fn claim_reason(
    claims: &ClaimContext,
    goal: &space_goal::Model,
    finding: &space_goal_finding::Model,
    (board, names): (&Board, &Names),
    check_number: i64,
) -> Result<Option<String>, GoalError> {
    // Only an evidenced pass on a check an agent can set says why it is a claim.
    let pass_claim = !finding.independent
        && finding.verdict != FAILED
        && has_evidence(finding)
        && board.worded(finding)?.kind != "judgment";
    let Some(agent) = finding.agent_id.filter(|_| pass_claim) else {
        return Ok(None);
    };
    // A verifier can't pursue, so a finding from before it joined was the pursuing agent's.
    if claims
        .verifiers
        .get(&agent)
        .is_none_or(|row| row.created_at > finding.created_at)
    {
        return Ok(None);
    }
    let author = board.author(finding, names)?;
    if claims
        .pursuits
        .iter()
        .any(|pursuit| pursuit.agent_id == agent)
    {
        return Ok(Some(format!(
            "{author} worked on {} earlier",
            goal_key(goal)
        )));
    }
    if let Some(shared) = claims
        .pursuits
        .iter()
        .filter(|pursuit| pursuit.sponsor_person_id == finding.person_id)
        .max_by_key(|pursuit| (pursuit.ended_at.is_none(), pursuit.started_at))
        .map(|pursuit| pursuit.agent_id)
    {
        let pursuer = claims
            .agents
            .get(&shared)
            .ok_or_else(|| anyhow::anyhow!("Missing pursuit agent"))?;
        return Ok(Some(format!(
            "{} runs {author} and {}",
            words::person(names, finding.person_id)?.name,
            pursuer.name
        )));
    }
    Ok(claims
        .served_tasks
        .get(&(agent, finding.check_id))
        .map(|&task_number| {
            format!(
                "{author} worked {}, which serves {}",
                format_key(KeyKind::Task, task_number),
                format_key(KeyKind::Check, check_number)
            )
        }))
}

/// What a finding means to the one who recorded it.
fn say(
    board: &Board,
    names: &Names,
    goal: &space_goal::Model,
    (number, finding): (i64, &space_goal_finding::Model),
    reason: Option<String>,
) -> Result<String, GoalError> {
    let key = format_key(KeyKind::Check, number);
    let worded = board.worded(finding)?;
    let judgment = worded.kind == "judgment";
    if finding.agent_id.is_none() {
        let mut say = format!("{key} · {}", board.entry_words(finding, names)?);
        if judgment && !finding.sets_state {
            let decider = board.deciding_name(worded, names)?;
            say = format!("{say} · {decider} decides");
        }
        return Ok(say);
    }
    let author = board.author(finding, names)?;
    let needs = match &worded.evidence_needed {
        Some(words) => text_words(words)?.trim_end_matches('.').to_owned(),
        None => "a link".into(),
    };
    let evidenced = has_evidence(finding);
    let failed = finding.verdict == FAILED;
    let reading = finding
        .reading_value
        .zip(finding.reading_unit.as_ref())
        .map(|(value, unit)| format!("{value} {unit}"));
    let claim = match (&reading, failed) {
        (Some(reading), _) => format!("{author} reports {reading} on {key}"),
        (None, true) => format!("{author} says {key} fails"),
        (None, false) => format!("{author} says {key} passes"),
    };
    let say = if judgment {
        let is = if failed { "isn't" } else { "is" };
        let decider = board.deciding_name(worded, names)?;
        format!(
            "Recorded as evidence: {author} says {key} {is} ready. Only {decider} decides {key}."
        )
    } else if failed {
        let goal = goal_key(goal);
        let (misses, passes) = match reading {
            Some(_) => (", which misses its target", "measures it within the target"),
            None => ("", "passes it"),
        };
        format!("Recorded: {claim}{misses}. {goal} is Off track until someone else {passes}.")
    } else if !evidenced {
        return Ok(format!(
            "Recorded: {claim}, with no evidence linked, so it counts as no pass. {key} needs {needs}."
        ));
    } else if finding.independent {
        format!(
            "Recorded: {key} passed. {}",
            board.entry_words(finding, names)?
        )
    } else {
        claimed(&claim, reason, reading.is_some())
    };
    Ok(if evidenced {
        say
    } else {
        format!("{say} No evidence is linked: {key} needs {needs}.")
    })
}

/// What an agent reads on a pass that someone else has yet to confirm.
fn claimed(claim: &str, reason: Option<String>, reading: bool) -> String {
    let counts = reason.map_or_else(|| "It counts".into(), |why| format!("{why}, so it counts"));
    let checks = if reading { "measures" } else { "checks" };
    format!("Recorded: {claim}. {counts} once someone else {checks} it.")
}

/// Resolves same-server evidence without refusing a finding for an unavailable target.
pub(super) async fn evidence_version(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    link: Option<&str>,
) -> Result<Option<Uuid>, GoalError> {
    let Some(link) = link else { return Ok(None) };
    let base = write.state().settings().web_base.trim_end_matches('/');
    if link
        .strip_prefix(base)
        .filter(|path| path.starts_with('/'))
        .is_none()
    {
        return Ok(None);
    }
    let space_ref = space.space.id.to_string();
    let resolver = Resolver {
        handle: write.handle(),
        state: write.state(),
        caller,
        space,
        space_ref: &space_ref,
    };
    match resolver.add(link, None).await {
        Ok(target) if target.kind == PinTargetKind::File => Ok(target.version),
        Err(PinError::Database(error)) => Err(error.into()),
        Err(PinError::Access(error)) if error.code() == "server.internal" => Err(error.into()),
        Err(PinError::Internal(error)) => {
            let unavailable = error
                .downcast_ref::<TaskError>()
                .is_some_and(|error| error.code() != "server.internal")
                || error
                    .downcast_ref::<PersonRequestError>()
                    .is_some_and(|error| error.code() != "server.internal");
            if unavailable {
                Ok(None)
            } else {
                Err(error.into())
            }
        }
        _ => Ok(None),
    }
}
