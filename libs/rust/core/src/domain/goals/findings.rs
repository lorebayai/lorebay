use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;

use sea_orm::{DatabaseTransaction, IntoActiveModel};
use serde_json::json;
use uuid::Uuid;

use super::change::{Draft, check_index, draft, goal_key, named_check, require_state, text_words};
use super::check_state::{
    Board, FAILED, NOT_CHECKED, PASSED, absent_deciders, advance, deciding, has_evidence,
};
use super::health;
use super::input::{TEXT_LIMIT, UNIT_LIMIT, clean, invalid};
use super::pursuit::{PursuitTarget, enter, latest_row, named_agents, update_goal};
use super::verifying::verifies;
use super::words::{self, Names};
use super::{GoalAgent, GoalError, GoalVerdict, NewFinding, NewGoalReading, RecordedFinding};
use crate::domain::agent_file_links::LinkAddress;
use crate::domain::id::primary_key;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::domain::stored::{require_stored_id, stored_id};
use crate::entity::{
    space_goal, space_goal_check, space_goal_finding, space_goal_pursuit, space_goal_term_check,
    space_goal_verifier,
};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPursuitRepository, GoalRepository,
    GoalTermCheckRepository, GoalVerifierRepository, unique_uuids,
};
use crate::{
    CallTarget, Caller, FINDING_ADDED, LibraryState, OperationAccess, OperationHandle, TargetKind,
    Write, WriteOperation,
};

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
    let finding = record_finding(
        write,
        caller,
        (&row, pursuer, WriteOperation::AddFinding),
        (number, worded),
        (input, None),
    )
    .await?;
    let updated = update_goal(write, &row, pursuit.as_ref(), health::now(write)?).await?;
    let at = (write.transaction(), write.state());
    recorded(at, caller, updated, &space, finding).await
}

/// Validates, inserts and records one finding; callers run `update_goal` once after all findings.
pub(super) async fn record_finding(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuer, operation): (
        &space_goal::Model,
        Option<&space_goal_pursuit::Model>,
        WriteOperation,
    ),
    (number, worded): (i64, &space_goal_term_check::Model),
    (input, round_id): (NewFinding, Option<Uuid>),
) -> Result<space_goal_finding::Model, GoalError> {
    require_wording(caller, row, (number, worded), input.wording_version)?;
    let finding = new_finding(write, caller, (row, number, worded), (input, round_id)).await?;
    let (finding, before) = insert_finding(write, finding).await?;
    record(write, caller, row, (&finding, worded, &before), operation);
    if before != finding.state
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
    Ok(finding)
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
    Err(GoalError::NotJoined(format!(
        "Join {} as verifying before you record a finding on it.",
        goal_key(row)
    )))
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
        .ok_or_else(|| invalid(field, format!("{} has no {reference}.", goal_key(row))))?
        .number;
    Ok((number, check))
}

fn require_wording(
    caller: &Caller,
    row: &space_goal::Model,
    (number, check): (i64, &space_goal_term_check::Model),
    given: Option<i64>,
) -> Result<(), GoalError> {
    let Some(given) = given else {
        if caller.is_agent() {
            return Ok(());
        }
        return Err(invalid(
            "wording_version",
            "Give the wording version you read.",
        ));
    };
    if given < 1 || given > row.terms_version {
        return Err(invalid(
            "wording_version",
            format!(
                "Give a terms version of {} from 1 to {}.",
                goal_key(row),
                row.terms_version
            ),
        ));
    }
    if given >= check.wording_version {
        return Ok(());
    }
    let again = if check.kind == "target" {
        "a reading"
    } else {
        "a pass or a fail"
    };
    Err(GoalError::CheckChanged(format!(
        "{} changed since you read it. At version {} it reads: '{}'. Read it, then record {again} again.",
        format_key(KeyKind::Check, number),
        check.wording_version,
        text_words(&check.wording)?
    )))
}

/// The verdict the input gives, with the reading it came from on a target check.
fn judge(
    number: i64,
    check: &space_goal_term_check::Model,
    verdict: Option<GoalVerdict>,
    reading: Option<NewGoalReading>,
) -> Result<Judged, GoalError> {
    if verdict.is_some() && reading.is_some() {
        return Err(invalid("verdict", "Give a verdict or a reading, not both."));
    }
    if check.kind != "target" {
        if reading.is_some() {
            return Err(GoalError::NotTargetCheck { check: number });
        }
        return match verdict {
            Some(GoalVerdict::Fail) => Ok((FAILED, None)),
            Some(GoalVerdict::Pass) => Ok((PASSED, None)),
            None => Err(invalid("verdict", "Give pass or fail.")),
        };
    }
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
            format!(
                "Not recorded: a reading on {} needs a value in {expected}.",
                format_key(KeyKind::Check, number)
            ),
        ));
    };
    if !value.is_finite() {
        return Err(invalid("reading.value", "Give a finite number."));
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
        return Err(invalid("note", "Only a person can add a note."));
    }
    let link = link
        .map(|link| {
            LinkAddress::try_from(link)
                .map(String::from)
                .map_err(|error| invalid("evidence", error.to_string()))
        })
        .transpose()?;
    let note = note
        .map(|mut note| clean(&mut note, "note", TEXT_LIMIT).map(|()| note))
        .transpose()?;
    if !caller.is_agent() && link.is_none() && note.is_none() {
        return Err(invalid("evidence", "Give a link or a note."));
    }
    Ok((link, note))
}

/// Whether the author's finding on this check counts toward its state.
async fn sets_state(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_goal::Model,
    check: &space_goal_term_check::Model,
) -> Result<bool, GoalError> {
    let Some(named) = check.decider_person_id else {
        return Ok(true);
    };
    if caller.is_agent() {
        return Ok(false);
    }
    // No member lock: it would turn the lock order around after the goal lock.
    let absent = absent_deciders(tx, row.space_id, from_ref(check)).await?;
    Ok(Some(deciding(named, row.owner_person_id, &absent)) == stored_id(caller.person_id()))
}

/// The finding as input gives it, before its number and state.
async fn new_finding(
    write: &Write<'_>,
    caller: &Caller,
    (row, number, check): (&space_goal::Model, i64, &space_goal_term_check::Model),
    (input, round_id): (NewFinding, Option<Uuid>),
) -> Result<space_goal_finding::Model, GoalError> {
    let (verdict, reading) = judge(number, check, input.verdict, input.reading)?;
    let (evidence_link, evidence_note) = evidence(caller, input.evidence, input.note)?;
    let (reading_value, reading_unit) = reading.unzip();
    Ok(space_goal_finding::Model {
        id: primary_key(),
        tenant_id: row.tenant_id,
        goal_id: row.id,
        check_id: check.check_id,
        number: 0,
        wording_version: check.wording_version,
        person_id: require_stored_id(caller.person_id())?,
        agent_id: caller.agent_id(),
        independent: independent(write, caller, row.id).await?,
        sets_state: sets_state(write.transaction(), caller, row, check).await?,
        verdict: verdict.into(),
        reading_value,
        reading_unit,
        evidence_link,
        evidence_note,
        state: NOT_CHECKED.into(),
        state_finding_id: None,
        failures: 0,
        failing_since: None,
        round_id,
        created_at: health::now(write)?.fixed_offset(),
    })
}

/// Numbers and stores the finding, returning the state its check had before.
async fn insert_finding(
    write: &Write<'_>,
    mut finding: space_goal_finding::Model,
) -> Result<(space_goal_finding::Model, String), GoalError> {
    let repository = GoalFindingRepository::builder()
        .connection(write.transaction())
        .build();
    let last = repository
        .latest_by_wording(finding.goal_id)
        .await?
        .into_iter()
        .filter(|row| row.check_id == finding.check_id)
        .max_by_key(|row| row.number);
    finding.number = last.as_ref().map_or(0, |last| last.number) + 1;
    let previous = last.filter(|last| last.wording_version == finding.wording_version);
    advance(previous.as_ref(), &mut finding);
    let before = previous.map_or_else(|| NOT_CHECKED.into(), |previous| previous.state);
    let finding = repository.insert(finding.into_active_model()).await?;
    Ok((finding, before))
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
        (tx, state),
        &row,
        space,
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
    let claims = load_claim_context((tx, state), &row, &findings, &board).await?;
    findings
        .into_iter()
        .zip(selected)
        .map(|(finding, term_check)| {
            let number = *numbers.get(&finding.check_id).ok_or(GoalError::NotFound)?;
            let check = checks_by_key
                .get(&(finding.check_id, term_check.version))
                .cloned()
                .ok_or(GoalError::NotFound)?;
            let reason = claim_reason(&claims, &row, &finding, (&board, &names))?;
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
}

async fn load_claim_context(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goal: &space_goal::Model,
    findings: &[space_goal_finding::Model],
    board: &Board,
) -> Result<ClaimContext, GoalError> {
    let mut pass_agents = Vec::new();
    for finding in findings {
        let pass_claim = !finding.independent
            && finding.verdict != FAILED
            && has_evidence(finding)
            && board.worded(finding)?.kind != "judgment";
        if let Some(agent) = finding.agent_id.filter(|_| pass_claim) {
            pass_agents.push(agent);
        }
    }
    if pass_agents.is_empty() {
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
    let has_joined = findings.iter().any(|finding| {
        finding.agent_id.is_some_and(|agent| {
            pass_agents.contains(&agent)
                && verifiers
                    .get(&agent)
                    .is_some_and(|row| row.created_at <= finding.created_at)
        })
    });
    if !has_joined {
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
    )
    .await?;
    Ok(ClaimContext {
        verifiers,
        pursuits,
        agents,
    })
}

/// Why a verifying agent's pass is only a claim; the pursuing agent's needs no reason.
fn claim_reason(
    claims: &ClaimContext,
    goal: &space_goal::Model,
    finding: &space_goal_finding::Model,
    (board, names): (&Board, &Names),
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
    let shared = claims
        .pursuits
        .iter()
        .filter(|pursuit| pursuit.sponsor_person_id == finding.person_id)
        .max_by_key(|pursuit| (pursuit.ended_at.is_none(), pursuit.started_at))
        .ok_or_else(|| anyhow::anyhow!("Missing the pursuit behind a claim"))?
        .agent_id;
    let pursuer = claims
        .agents
        .get(&shared)
        .ok_or_else(|| anyhow::anyhow!("Missing pursuit agent"))?;
    Ok(Some(format!(
        "{} runs {author} and {}",
        words::person(names, finding.person_id)?.name,
        pursuer.name
    )))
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
