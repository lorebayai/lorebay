use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;
use std::time::SystemTime;

use futures_util::FutureExt;
use lorebay_messages::{Message, Value, message};
use lorebay_storage::{PurgeClass, StorageError, covering_tombstones};
use sea_orm::{DatabaseTransaction, IntoActiveModel};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change::{
    Draft, check_index, draft, goal_key, named_check, preserve_check, require_state,
    state_invalid_message, text_words,
};
use super::check_state::{
    Board, FAILED, NOT_CHECKED, PASSED, absent_deciders, advance, deciding, has_evidence,
};
use super::confirmation::{self, Touched};
use super::health;
use super::input::{clean, clean_changed, invalid};
use super::pursuit::{
    PursuitTarget, begin_goal_operation, enter, latest_row, lock_and_authorize_goal, named_agents,
    update_goal,
};
use super::verifying::verifies;
use super::words::{self, Names};
use super::{
    AttachFindingInput, FindingFileCheck, FindingStartResult, GoalAgent, GoalError, GoalVerdict,
    NewFinding, NewGoalReading, RecordedFinding,
};
use crate::domain::agent_file_links::LinkAddress;
use crate::domain::agent_file_stores::{
    ExtractFence, PreparedVersion, check_extract_fence, check_scopes, check_store_owner_pub,
    create_attachment_store, end_store, ended_store_error, goal_store_answer, part_open,
    preflight_store_hold, publish_goal_file, queue_version_bytes_for_deletion, received,
    version_scopes,
};
use crate::domain::agent_files::{AttachmentParent, numbered_file_name};
use crate::domain::id::primary_key;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::live::readable_live_tasks;
use crate::domain::pins::target::Resolver;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::domain::stored::{require_stored_id, stored_id};
use crate::domain::suggestions::next_unread_back_suggestion;
use crate::entity::{
    space_agent_file, space_agent_file_version, space_goal, space_goal_check, space_goal_finding,
    space_goal_pursuit, space_goal_term_check, space_goal_verifier,
};
use crate::operation::object_refs;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalCheckRepository, GoalFindingRepository,
    GoalPlanRepository, GoalPursuitRepository, GoalRepository, GoalTermCheckRepository,
    GoalTermsRepository, GoalVerifierRepository, unique_uuids,
};
use crate::{
    AgentFileError, AgentFileStore, CallTarget, Caller, FINDING_ADDED, FileStreams, LibraryState,
    OperationAccess, OperationHandle, TargetKind, Write, WriteOperation, messages,
};
use crate::{PersonRequestError, PinError, PinTargetKind, TaskError};

/// Records one finding on a check, from a person or an agent that pursues or verifies the goal.
///
/// A person must give the wording version they read and a link, note or attached file.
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
    let draft = draft(write.transaction(), &row).await?;
    let identities = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    // The check is part of the address, so an unknown one is a missing record.
    let (number, worded) = check_by_reference(&row, &draft, &identities, check, "check")
        .map_err(|_| GoalError::NotFound)?;
    let (mut findings, synced) = record_findings(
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
            evidence_token: None,
            evidence_file_id: None,
            has_file: false,
        }],
    )
    .await
    .map_err(|(_, err)| err)?;
    let finding = findings.pop().ok_or(GoalError::NotFound)?;
    let updated = finish_finding_goal(write, &row, synced, pursuit.as_ref()).await?;
    let at = (write.transaction(), write.state());
    recorded(at, caller, updated, &space, finding).await
}

async fn finish_finding_goal(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    synced: confirmation::Synced,
    pursuit: Option<&space_goal_pursuit::Model>,
) -> Result<space_goal::Model, GoalError> {
    let now = health::now(write)?;
    if let Some(columns) = synced.columns {
        let (facts, active) = columns.apply(row);
        return super::pursuit::apply_health(write, (row, active, &facts), pursuit, now).await;
    }
    update_goal(write, row, pursuit, now).await
}

pub(super) struct FindingInput<'a> {
    pub number: i64,
    pub check: &'a space_goal_term_check::Model,
    pub input: NewFinding,
    pub round_id: Option<Uuid>,
    pub evidence_agent_id: Option<Uuid>,
    pub evidence_token: Option<(Uuid, String, Uuid)>,
    pub evidence_version_id: Option<Uuid>,
    pub evidence_file_id: Option<Uuid>,
    pub has_file: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct StoredAttachCall {
    pub check_id: Uuid,
    pub check_number: i64,
    pub verdict: Option<GoalVerdict>,
    pub reading: Option<NewGoalReading>,
    pub evidence: Option<String>,
    pub note: Option<String>,
    pub wording_version: Option<i64>,
}

struct ValidatedFinding<'a> {
    check: &'a space_goal_term_check::Model,
    round_id: Option<Uuid>,
    evidence_agent_id: Option<Uuid>,
    evidence_token: Option<(Uuid, String, Uuid)>,
    evidence_version_id: Option<Uuid>,
    evidence_file_id: Option<Uuid>,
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
            validate_finding(
                caller,
                row,
                &older,
                item,
                &write.state().settings().core.texts,
            )
            .map_err(|err| (Some(idx), err))
        })
        .collect()
}

async fn load_older_wordings(
    write: &Write<'_>,
    items: &[FindingInput<'_>],
) -> Result<OlderWordings, GoalError> {
    let pairs: Vec<_> = items
        .iter()
        .map(|item| (item.check, item.input.wording_version))
        .collect();
    load_older_wordings_tx(write.transaction(), &pairs).await
}

fn validate_finding<'a>(
    caller: &Caller,
    row: &space_goal::Model,
    older: &OlderWordings,
    item: FindingInput<'a>,
    limits: &crate::TextSettings,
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
        limits.unit,
    )?;
    let (evidence_link, evidence_note) = evidence(
        caller,
        item.input.evidence,
        item.input.note,
        item.has_file,
        limits,
    )?;
    Ok(ValidatedFinding {
        check: item.check,
        round_id: item.round_id,
        evidence_agent_id: item.evidence_agent_id,
        evidence_token: item.evidence_token,
        evidence_version_id: item.evidence_version_id,
        evidence_file_id: item.evidence_file_id,
        verdict,
        reading,
        evidence_link,
        evidence_note,
    })
}

struct FindingWriteContext {
    person_id: Uuid,
    now: chrono::DateTime<chrono::FixedOffset>,
    from: Option<chrono::DateTime<chrono::FixedOffset>>,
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
    let bounds =
        super::periods::finding_bounds(write.transaction(), &[row.id], health::now(write)?).await?;
    let from = bounds.get(&row.id).map(|(from, _)| *from);
    let now = health::now(write)?.fixed_offset();
    let now = from.map_or(now, |from| from.max(now));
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
        .filter_map(|item| item.check.decider_person_id)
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
        .latest_by_wording(row.id, None)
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
        from,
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
        Some(_) if caller.is_agent() || caller.token.is_some() => false,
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
        evidence_file_id: item.evidence_file_id,
        state: NOT_CHECKED.into(),
        state_finding_id: None,
        failures: 0,
        failing_since: None,
        round_id: item.round_id,
        evidence_agent_id: item.evidence_agent_id,
        token_id: caller.token.as_ref().and_then(|token| stored_id(&token.id)),
        token_name: caller.token.as_ref().map(|token| token.name.clone()),
        evidence_token_id: item.evidence_token.as_ref().map(|token| token.0),
        evidence_token_name: item.evidence_token.as_ref().map(|token| token.1.clone()),
        evidence_token_person_id: item.evidence_token.as_ref().map(|token| token.2),
        evidence_version_id: item.evidence_version_id,
        created_at: context.now,
    };
    let last = context.latest_by_check.get(&finding.check_id).cloned();
    finding.number = last.as_ref().map_or(0, |last| last.number) + 1;
    let previous = last.filter(|last| {
        last.wording_version == finding.wording_version
            && context.from.is_none_or(|from| last.created_at >= from)
    });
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
) -> Result<(Vec<space_goal_finding::Model>, confirmation::Synced), (Option<usize>, GoalError)> {
    let findings = insert_findings(write, caller, (row, pursuer, operation), items).await?;
    let synced = if findings.is_empty() {
        confirmation::Synced::default()
    } else {
        confirmation::sync(
            write,
            (caller, space),
            row,
            Touched::Finding(row.revision + 1),
        )
        .await
        .map_err(|err| (None, err))?
    };
    Ok((findings, synced))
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
    let mut validated = validate_findings(write, caller, row, items).await?;
    if operation != WriteOperation::ConfirmGoal {
        keep_live_evidence_versions(write.transaction(), &mut validated)
            .await
            .map_err(|err| (None, err))?;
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

async fn keep_live_evidence_versions(
    tx: &DatabaseTransaction,
    validated: &mut [ValidatedFinding<'_>],
) -> Result<(), GoalError> {
    let ids = unique_uuids(
        &validated
            .iter()
            .filter_map(|item| item.evidence_version_id)
            .collect::<Vec<_>>(),
    );
    if ids.is_empty() {
        return Ok(());
    }
    let locked = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .lock_ids(ids)
        .await?;
    let live_ids = live_version_ids(tx, locked).await?;
    for item in validated {
        if item
            .evidence_version_id
            .is_some_and(|id| !live_ids.contains(&id))
        {
            item.evidence_version_id = None;
        }
    }
    Ok(())
}

async fn live_version_ids(
    tx: &DatabaseTransaction,
    versions: Vec<space_agent_file_version::Model>,
) -> Result<HashSet<Uuid>, GoalError> {
    let candidates: Vec<_> = versions
        .into_iter()
        .filter(|version| {
            version.completed_at.is_some()
                && version.refused_at.is_none()
                && version.erased_at.is_none()
        })
        .collect();
    if candidates.is_empty() {
        return Ok(HashSet::new());
    }
    let scopes: Vec<_> = candidates
        .iter()
        .flat_map(version_scopes)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let covered: HashSet<_> = covering_tombstones(tx, &scopes)
        .await
        .map_err(AgentFileError::from)?
        .into_iter()
        .map(|tombstone| tombstone.scope)
        .collect();
    Ok(candidates
        .into_iter()
        .filter(|version| {
            version_scopes(version)
                .into_iter()
                .all(|scope| !covered.contains(&scope))
        })
        .map(|version| version.id)
        .collect())
}

/// Renders an already-loaded finding inside an existing read transaction (avoids nested SQLite reads).
pub(in crate::domain) async fn read_finding_in_tx(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    finding: space_goal_finding::Model,
) -> Result<RecordedFinding, GoalError> {
    let tx = handle.transaction();
    let (row, space) = readable_goal(handle, caller, &finding.goal_id.to_string()).await?;
    recorded((tx, state), caller, row, &space, finding).await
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
    if caller.token.is_some() {
        return Ok(false);
    }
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
    limit: usize,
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
    judge_reading(number, check, reading, limit)
}

fn judge_reading(
    number: i64,
    check: &space_goal_term_check::Model,
    reading: Option<NewGoalReading>,
    limit: usize,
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
    clean_changed(&mut unit, "reading.unit", limit, Some(expected))?;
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

/// The cleaned link and note; a person needs one of link, note or file.
fn evidence(
    caller: &Caller,
    link: Option<String>,
    note: Option<String>,
    has_file: bool,
    limits: &crate::TextSettings,
) -> Result<(Option<String>, Option<String>), GoalError> {
    if caller.is_agent() && has_file {
        #[expect(
            clippy::disallowed_methods,
            reason = "agent-only refusal stays English"
        )]
        let detail = Message::verbatim("Only a person can attach a file.");
        return Err(invalid("file", detail));
    }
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
            let parsed = LinkAddress::try_from(link)
                .map_err(|error| invalid("evidence", error.message()))?;
            crate::check_bytes(parsed.as_str(), limits.link_address).map_err(|over| {
                invalid(
                    "evidence",
                    super::super::AgentFileTextError::TooManyBytes(over).message(),
                )
            })?;
            Ok::<_, GoalError>(String::from(parsed))
        })
        .transpose()?;
    let note = note
        .map(|mut note| clean(&mut note, "note", limits.reason).map(|()| note))
        .transpose()?;
    if !caller.is_agent() && link.is_none() && note.is_none() && !has_file {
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
    let next = next_unread_back_suggestion(state, tx, caller, &row).await?;
    let mut recorded = recorded_many((tx, state), caller, row, space, vec![finding])
        .await?
        .pop()
        .ok_or(GoalError::NotFound)?;
    recorded.next = next;
    Ok(recorded)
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
        (&unique_checks, row.terms_version, Vec::new()),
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
                next: None,
                namespace_id: finding.evidence_file_id.map(|_| row.tenant_id),
                space_id: finding.evidence_file_id.map(|_| row.space_id),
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
    match resolver.add(link, None).boxed().await {
        Ok(target) if target.kind == PinTargetKind::File => Ok(target.version),
        Ok(target) if target.kind == PinTargetKind::Link => {
            link_capture_version(write.transaction(), target.id).await
        }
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

async fn link_capture_version(
    tx: &DatabaseTransaction,
    link_id: Uuid,
) -> Result<Option<Uuid>, GoalError> {
    let Some(link) = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_id(link_id)
        .await?
    else {
        return Ok(None);
    };
    let Some(version_id) = link.link_capture_version_id else {
        return Ok(None);
    };
    let Some(version) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(version_id, false)
        .await?
    else {
        return Ok(None);
    };
    let live = live_version_ids(tx, vec![version]).await?;
    Ok(live.contains(&version_id).then_some(version_id))
}

/// Starts a person's file upload attached as evidence on a check.
///
/// The finding is created only when the store's report commits.
pub async fn start_finding_file(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    target_check: FindingFileCheck<'_>,
    input: AttachFindingInput,
) -> Result<AgentFileStore, GoalError> {
    if caller.is_agent() {
        #[expect(
            clippy::disallowed_methods,
            reason = "agent-only refusal stays English"
        )]
        let detail = Message::verbatim("Only a person can attach a file.");
        return Err(invalid("file", detail));
    }
    let limit = write.state().settings().core.files.largest_file;
    if input.file.size > limit {
        return Err(AgentFileError::FileTooLarge {
            name: String::from(input.file.name),
            size: input.file.size,
            limit,
        }
        .into());
    }
    let store_id = Uuid::now_v7();
    // Run caller policy first, then reserve quota, then acquire membership and goal locks.
    begin_goal_operation(
        write,
        caller,
        target_check.target,
        WriteOperation::AddFinding,
    )
    .await?;
    write
        .check_store(caller, store_id, input.file.size)
        .await?
        .map_err(crate::SpaceAccessError::from)?;
    let (_space, row) = lock_and_authorize_goal(
        write,
        caller,
        target_check.target,
        WriteOperation::AddFinding,
    )
    .await?;
    let (number, worded) =
        validate_attach_start(write, caller, &row, target_check.check, &input.finding).await?;
    let attach_json = build_attach_call_json(worded.check_id, number, input.finding)?;
    let parent = AttachmentParent::Check {
        goal: row.id,
        check: worded.check_id,
    };
    let (file, version) = create_attachment_store(
        write,
        streams,
        caller,
        (row.space_id, parent, store_id),
        (input.file.name, input.file.size, attach_json, None),
    )
    .await?;
    goal_store_answer(write.handle(), caller, write.state(), (&file, &version))
        .await
        .map_err(Into::into)
}

fn build_attach_call_json(
    check_id: Uuid,
    check_number: i64,
    finding: NewFinding,
) -> Result<serde_json::Value, GoalError> {
    let attach_call = StoredAttachCall::builder()
        .check_id(check_id)
        .check_number(check_number)
        .verdict(finding.verdict)
        .reading(finding.reading)
        .evidence(finding.evidence)
        .note(finding.note)
        .wording_version(finding.wording_version)
        .build();
    serde_json::to_value(&attach_call)
        .map_err(anyhow::Error::from)
        .map_err(Into::into)
}

async fn validate_attach_start(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    check: &str,
    finding: &NewFinding,
) -> Result<(i64, space_goal_term_check::Model), GoalError> {
    require_state(write, row).await?;
    let pursuit = latest_row(write, row.id).await?;
    let pursuer = pursuit
        .as_ref()
        .filter(|pursuit| pursuit.ended_at.is_none());
    require_role(write, caller, row, pursuer).await?;
    let draft = draft(write.transaction(), row).await?;
    let identities = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    let (number, worded) = check_by_reference(row, &draft, &identities, check, "check")
        .map_err(|_| GoalError::NotFound)?;
    let wording = worded.clone();
    let _ = validate_findings(
        write,
        caller,
        row,
        vec![FindingInput {
            number,
            check: worded,
            input: finding.clone(),
            round_id: None,
            evidence_agent_id: None,
            evidence_token: None,
            evidence_version_id: None,
            evidence_file_id: None,
            has_file: true,
        }],
    )
    .await
    .map_err(|(_, err)| err)?;
    Ok((number, wording))
}

/// Verifies a goal attachment store can still land before reading or scanning its bytes.
pub(in crate::domain) async fn preflight_goal_file_report(
    (library, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    parent: &space_agent_file::Model,
    version: &space_agent_file_version::Model,
) -> Result<(), GoalError> {
    let goal_id = parent.goal_id.ok_or(GoalError::NotFound)?;
    let row = GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .ok_or(GoalError::NotFound)?;
    let call: StoredAttachCall = serde_json::from_value(
        version
            .attach_call
            .clone()
            .ok_or(AgentFileError::StoreEnded)?,
    )
    .map_err(anyhow::Error::from)?;
    if row.state != "active" {
        let key = goal_key(&row);
        return Err(GoalError::StateInvalid(state_invalid_message(
            &key,
            &row.state,
            Some(WriteOperation::AddFinding),
        )?));
    }
    let term_checks = GoalTermCheckRepository::builder()
        .connection(handle.transaction())
        .build()
        .at_version(row.id, row.terms_version)
        .await?;
    let worded = term_checks
        .iter()
        .find(|check| check.check_id == call.check_id)
        .ok_or(GoalError::NotFound)?;
    let older =
        load_older_wordings_tx(handle.transaction(), &[(worded, call.wording_version)]).await?;
    validate_finding(
        caller,
        &row,
        &older,
        preflight_finding_input(parent.id, worded, call),
        &library.settings().core.texts,
    )?;
    Ok(())
}

fn preflight_finding_input(
    file_id: Uuid,
    check: &space_goal_term_check::Model,
    call: StoredAttachCall,
) -> FindingInput<'_> {
    FindingInput {
        number: call.check_number,
        check,
        input: NewFinding {
            verdict: call.verdict,
            reading: call.reading,
            evidence: call.evidence,
            note: call.note,
            wording_version: call.wording_version,
        },
        round_id: None,
        evidence_agent_id: None,
        evidence_token: None,
        evidence_version_id: None,
        evidence_file_id: Some(file_id),
        has_file: true,
    }
}

async fn load_older_wordings_tx(
    tx: &DatabaseTransaction,
    items: &[(&space_goal_term_check::Model, Option<i64>)],
) -> Result<OlderWordings, GoalError> {
    let older: Vec<_> = items
        .iter()
        .filter_map(|&(check, given)| {
            let given = given?;
            (1..check.wording_version)
                .contains(&given)
                .then_some((check, given))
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
        .connection(tx)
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
            .connection(tx)
            .build()
            .for_versions(&given)
            .await?
    };
    Ok(OlderWordings {
        reopened_versions,
        read,
    })
}

/// Outcome of committing a goal check file report inside a write transaction.
pub enum GoalFileCommit {
    Committed(Box<RecordedFinding>),
    Refused(GoalError),
}

/// Commits a prepared goal check file store, recording its finding atomically under the goal lock.
///
/// On terminal goal refusal, ends the store, clears `attach_call`, releases its reservation and
/// returns `GoalFileCommit::Refused` so the caller commits the cleanup before answering the error.
pub(in crate::domain) async fn complete_goal_file(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal_id, file_id, store_id): (Uuid, Uuid, Uuid),
    (reported_at, content): (i64, Option<PreparedVersion>),
) -> Result<GoalFileCommit, GoalError> {
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id.to_string(),
    };
    let (space, row) = enter(write, caller, target, WriteOperation::AddFinding).await?;
    complete_goal_file_body(
        write,
        caller,
        (space, row),
        (file_id, store_id),
        (reported_at, content, None),
    )
    .await
}

/// Fenced variant of `complete_goal_file` for person `extract` settlement after `begin_fenced_person_settlement`.
pub(in crate::domain) async fn complete_goal_file_fenced(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal_id, file_id, store_id): (Uuid, Uuid, Uuid),
    (reported_at, content, fence): (i64, Option<PreparedVersion>, Option<ExtractFence>),
) -> Result<GoalFileCommit, GoalError> {
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id.to_string(),
    };
    let (space, row) =
        lock_and_authorize_goal(write, caller, target, WriteOperation::AddFinding).await?;
    complete_goal_file_body(
        write,
        caller,
        (space, row),
        (file_id, store_id),
        (reported_at, content, fence),
    )
    .await
}

async fn complete_goal_file_body(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, row): (AuthorizedSpace, space_goal::Model),
    (file_id, store_id): (Uuid, Uuid),
    (reported_at, content, fence): (i64, Option<PreparedVersion>, Option<ExtractFence>),
) -> Result<GoalFileCommit, GoalError> {
    let (parent, version) = lock_goal_store(write, caller, &row, (file_id, store_id)).await?;
    if version.completed_at.is_some() {
        write.finish_without_record();
        let finding = GoalFindingRepository::builder()
            .connection(write.transaction())
            .build()
            .by_evidence_file(row.tenant_id, parent.id)
            .await?
            .ok_or(GoalError::NotFound)?;
        let at = (write.transaction(), write.state());
        return Ok(GoalFileCommit::Committed(Box::new(
            recorded(at, caller, row, &space, finding).await?,
        )));
    }
    if version.refused_at.is_some() {
        return Err(ended_store_error(&version, caller, &write.state().settings().catalogs).into());
    }
    part_open(&version, received(&version)?)?;
    let call = stored_attach_call(&version)?;
    let wording = match check_goal_commit_ready(write, caller, &row, &call).await {
        Ok(wording) => wording,
        Err(refusal) if goal_refusal_code(&refusal).is_some() => {
            if let Some(fence) = fence
                && !check_extract_fence(write, version.id, fence).await?
            {
                return Err(AgentFileError::StoreEnded.into());
            }
            return refuse_goal_store(write, caller, &version, refusal).await;
        }
        Err(error) => return Err(error),
    };
    let content = content.ok_or(AgentFileError::Storage(StorageError::Corrupt))?;
    commit_goal_finding(
        write,
        caller,
        (&space, &row),
        (parent, version),
        (&call, &wording, reported_at, content, fence),
    )
    .await
}

async fn lock_goal_store(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (file_id, store_id): (Uuid, Uuid),
) -> Result<(space_agent_file::Model, space_agent_file_version::Model), GoalError> {
    let parent = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(file_id)
        .await?
        .ok_or(GoalError::NotFound)?;
    let version = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(store_id, true)
        .await?
        .ok_or(GoalError::NotFound)?;
    if parent.goal_id != Some(row.id) || version.file_id != parent.id {
        return Err(GoalError::NotFound);
    }
    check_store_owner_pub(caller, &version)?;
    check_scopes(write.transaction(), &version).await?;
    Ok((parent, version))
}

fn stored_attach_call(
    version: &space_agent_file_version::Model,
) -> Result<StoredAttachCall, GoalError> {
    version
        .attach_call
        .clone()
        .ok_or(AgentFileError::StoreEnded)
        .and_then(|value| {
            serde_json::from_value(value).map_err(|err| AgentFileError::Internal(err.into()))
        })
        .map_err(Into::into)
}

/// Ends a pending goal check store if its wording or state refusal still stands under the goal lock.
pub(in crate::domain) async fn refuse_goal_store_if_pending(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal_id, file_id, store_id): (Uuid, Uuid, Uuid),
) -> Result<Option<GoalError>, GoalError> {
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id.to_string(),
    };
    let (_space, row) = enter(write, caller, target, WriteOperation::AddFinding).await?;
    let (_parent, version) = lock_goal_store(write, caller, &row, (file_id, store_id)).await?;
    if version.completed_at.is_some() || version.refused_at.is_some() {
        write.finish_without_record();
        return Ok(None);
    }
    let call = stored_attach_call(&version)?;
    match check_goal_commit_ready(write, caller, &row, &call).await {
        Ok(_) => {
            write.finish_without_record();
            Ok(None)
        }
        Err(refusal) if goal_refusal_code(&refusal).is_some() => {
            match refuse_goal_store(write, caller, &version, refusal).await? {
                GoalFileCommit::Refused(error) => Ok(Some(error)),
                GoalFileCommit::Committed(_) => Ok(None),
            }
        }
        Err(error) => Err(error),
    }
}

async fn refuse_goal_store(
    write: &mut Write<'_>,
    caller: &Caller,
    version: &space_agent_file_version::Model,
    refusal: GoalError,
) -> Result<GoalFileCommit, GoalError> {
    let code =
        goal_refusal_code(&refusal).ok_or_else(|| anyhow::anyhow!("Non-terminal refusal"))?;
    let values = json!({ "detail": refusal.message().english() });
    // Queue bytes without settling here; `end_store` settles the reservation once.
    queue_version_bytes_for_deletion(
        write.transaction(),
        from_ref(version),
        PurgeClass::Hour,
        SystemTime::now(),
    )
    .await?;
    end_store(
        write,
        version,
        &caller.tenant_id,
        (code, Some(values)),
        WriteOperation::RefuseAgentFile,
    )
    .await?;
    Ok(GoalFileCommit::Refused(refusal))
}

async fn commit_goal_finding(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, row): (&AuthorizedSpace, &space_goal::Model),
    (parent, version): (space_agent_file::Model, space_agent_file_version::Model),
    (call, wording, reported_at, content, fence): (
        &StoredAttachCall,
        &space_goal_term_check::Model,
        i64,
        PreparedVersion,
        Option<ExtractFence>,
    ),
) -> Result<GoalFileCommit, GoalError> {
    let check_id = parent.check_id.ok_or(GoalError::NotFound)?;
    let existing_names: HashSet<String> = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .check_file_names((row.tenant_id, check_id))
        .await?
        .into_iter()
        .collect();
    let requested = parent
        .file_name
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Missing attached file name"))?;
    let check_name = numbered_file_name(&existing_names, requested)?;
    let (parent, _version) = publish_goal_file(
        write,
        caller,
        (parent, version),
        (check_name, reported_at, content, fence),
    )
    .await?;
    let pursuit = latest_row(write, row.id).await?;
    let pursuer = pursuit
        .as_ref()
        .filter(|pursuit| pursuit.ended_at.is_none());
    let (mut findings, synced) = record_findings(
        write,
        (caller, space),
        (row, pursuer, WriteOperation::AddFinding),
        vec![FindingInput {
            number: call.check_number,
            check: wording,
            input: NewFinding {
                verdict: call.verdict,
                reading: call.reading.clone(),
                evidence: call.evidence.clone(),
                note: call.note.clone(),
                wording_version: call.wording_version,
            },
            round_id: None,
            evidence_agent_id: None,
            evidence_token: None,
            evidence_version_id: evidence_version(write, caller, space, call.evidence.as_deref())
                .await?,
            evidence_file_id: Some(parent.id),
            has_file: true,
        }],
    )
    .await
    .map_err(|(_, err)| err)?;
    let finding = findings.pop().ok_or(GoalError::NotFound)?;
    let updated = finish_finding_goal(write, row, synced, pursuit.as_ref()).await?;
    let at = (write.transaction(), write.state());
    Ok(GoalFileCommit::Committed(Box::new(
        recorded(at, caller, updated, space, finding).await?,
    )))
}

async fn check_goal_commit_ready(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    call: &StoredAttachCall,
) -> Result<space_goal_term_check::Model, GoalError> {
    require_state(write, row).await?;
    let draft = draft(write.transaction(), row).await?;
    let worded = draft
        .checks
        .into_iter()
        .find(|check| check.check_id == call.check_id)
        .ok_or(GoalError::NotFound)?;
    let _ = validate_findings(
        write,
        caller,
        row,
        vec![FindingInput {
            number: call.check_number,
            check: &worded,
            input: NewFinding {
                verdict: call.verdict,
                reading: call.reading.clone(),
                evidence: call.evidence.clone(),
                note: call.note.clone(),
                wording_version: call.wording_version,
            },
            round_id: None,
            evidence_agent_id: None,
            evidence_token: None,
            evidence_version_id: None,
            evidence_file_id: None,
            has_file: true,
        }],
    )
    .await
    .map_err(|(_, err)| err)?;
    Ok(worded)
}

fn goal_refusal_code(error: &GoalError) -> Option<&'static str> {
    match error {
        GoalError::CheckChanged(_) => Some("goal.check_changed"),
        GoalError::StateInvalid(_) => Some("goal.state_invalid"),
        GoalError::Validation { .. } => Some("validation.failed"),
        GoalError::RoleNotAllowed(_) => Some("access.role_not_allowed"),
        GoalError::NotFound => Some("not_found.generic"),
        _ => None,
    }
}

/// Reads either a recorded finding or an attachment store started on `goal`, for keyed retries.
pub async fn read_finding_or_store(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    id: Uuid,
) -> Result<super::FindingStartResult, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, space) = readable_goal(handle, caller, goal).await?;
                if let Some(finding) = GoalFindingRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(&[id])
                    .await?
                    .pop()
                    .filter(|finding| finding.goal_id == row.id)
                {
                    return Ok(super::FindingStartResult::Finding(Box::new(
                        recorded((tx, state), caller, row, &space, finding).await?,
                    )));
                }
                read_goal_store_for_retry(handle, state, caller, (row, &space, id)).await
            },
        )
        .await
}

async fn read_goal_store_for_retry(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    (row, space, id): (space_goal::Model, &AuthorizedSpace, Uuid),
) -> Result<FindingStartResult, GoalError> {
    let tx = handle.transaction();
    let version = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await?
        .filter(|v| v.tenant_id == row.tenant_id && v.goal_id == Some(row.id))
        .ok_or(GoalError::NotFound)?;
    let parent = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_id(version.file_id)
        .await?
        .ok_or(GoalError::NotFound)?;
    if version.completed_at.is_some() || version.version_number.is_some() {
        let finding = GoalFindingRepository::builder()
            .connection(tx)
            .build()
            .by_evidence_file(row.tenant_id, parent.id)
            .await?
            .ok_or(GoalError::NotFound)?;
        return Ok(FindingStartResult::Finding(Box::new(
            recorded((tx, state), caller, row, space, finding).await?,
        )));
    }
    if version.refused_at.is_some() {
        return Err(ended_store_error(&version, caller, &state.settings().catalogs).into());
    }
    check_store_owner_pub(caller, &version)?;
    check_scopes(tx, &version).await?;
    preflight_store_hold(handle, &version).await?;
    part_open(&version, received(&version)?)?;
    Ok(FindingStartResult::Store(
        goal_store_answer(handle, caller, state, (&parent, &version)).await?,
    ))
}
