use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Catalogs, Value as MsgValue, message};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::former_person_name;
use super::export_build::{
    ExportPerson, build_export_people, live_tasks, load_export_people, md_code,
};
use super::export_tasks::load_agents;
use super::goals::collect_text_ids;
use super::key::{KeyKind, format_key};
use crate::entity::{
    space_goal as goal, space_goal_finding as finding, space_goal_period as period,
    space_goal_pursuit as pursuit, space_goal_spend_report as spend_report,
    space_goal_term_check as check, space_goal_terms as terms, space_goal_update as update,
    space_goal_verifier as verifier, space_person_request as request,
};
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalTermCheckRepository, GoalTermsRepository,
    GoalUpdateRepository, GoalUpdateResultRepository, RESULT_BATCH, unique_uuids,
};
use crate::{encode_task_id, messages};

macro_rules! msg {
    ($id:literal $(, $name:ident = $value:expr)* $(,)?) => {
        message!(messages, $id $(, $name = MsgValue::Text(($value).into()))*).english()
    };
}

mod periods;
mod plans;
mod proposals;
mod pursuits;
mod rounds;
mod spend;

use plans::ExportPlan;
use proposals::ExportProposal;
use rounds::ExportRound;

#[derive(Clone, Copy)]
enum TermsLevel {
    Committed,
    Proposed,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct GoalHistory {
    terms: Vec<terms::Model>,
    checks: BTreeMap<i64, Vec<check::Model>>,
    findings: Vec<finding::Model>,
    pursuits: Vec<pursuit::Model>,
    verifiers: Vec<verifier::Model>,
    periods: Vec<period::Model>,
    plans: Vec<ExportPlan>,
    proposals: Vec<ExportProposal>,
    rounds: Vec<ExportRound>,
    spend: Vec<spend_report::Model>,
    updates: Vec<update::Model>,
    blocked_requests: Vec<Uuid>,
    people: Vec<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct GoalExportBatch {
    history: HashMap<Uuid, GoalHistory>,
    check_keys: HashMap<Uuid, String>,
    people: HashMap<String, (String, bool)>,
    agents: HashMap<Uuid, String>,
    tasks: HashMap<Uuid, TaskRef>,
    results: HashMap<Uuid, Vec<UpdateResult>>,
    evidence: HashMap<Uuid, BTreeMap<u64, String>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskRef {
    task: String,
    key: String,
    task_id: Uuid,
    brief: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct UpdateResult {
    task: String,
    key: String,
    version: i64,
    #[serde(skip)]
    task_id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RenderedGoal {
    pub data: Vec<u8>,
    pub markdown: String,
    pub tasks: BTreeSet<Uuid>,
    pub requests: Vec<Uuid>,
    pub people: Vec<ExportPerson>,
}

impl GoalExportBatch {
    pub(super) async fn load(
        tx: &DatabaseTransaction,
        (tenant, space): (Uuid, Uuid),
        goals: &[goal::Model],
        file_paths: &HashMap<(Uuid, u64), String>,
    ) -> Result<Self> {
        let ids: Vec<_> = goals.iter().map(|goal| goal.id).collect();
        let mut history = load_history(tx, tenant, &ids).await?;
        for row in goals {
            let goal = history.entry(row.id).or_default();
            goal.people = person_ids(row, goal);
        }
        let people = load_export_people(
            tx,
            &tenant.to_string(),
            history
                .values()
                .flat_map(|goal| &goal.people)
                .copied()
                .collect(),
        )
        .await?;
        let (agents, _) = load_agents(tx, space).await?;
        let check_keys = GoalCheckRepository::builder()
            .connection(tx)
            .build()
            .for_goals(tenant, &ids)
            .await?
            .into_iter()
            .map(|row| (row.id, format_key(KeyKind::Check, row.number)))
            .collect();
        let (tasks, results) = load_tasks_and_results(tx, (tenant, space), &history).await?;
        let evidence = evidence_paths(&history, file_paths);
        Ok(Self {
            history,
            check_keys,
            people,
            agents,
            tasks,
            results,
            evidence,
        })
    }

    pub(super) fn render(
        &mut self,
        row: &goal::Model,
        key: &str,
        catalogs: &Catalogs,
    ) -> Result<RenderedGoal> {
        let history = self.history.remove(&row.id).unwrap_or_default();
        let (markdown, data) = self.render_goal_body(row, key, &history, catalogs)?;
        let mut tasks = plans::referenced_tasks(&history.plans, &self.tasks);
        tasks.extend(
            history
                .updates
                .iter()
                .filter_map(|row| self.results.get(&row.id))
                .flatten()
                .map(|result| result.task_id),
        );
        let requests: Vec<_> = history
            .proposals
            .iter()
            .map(|p| p.request.id)
            .chain(history.blocked_requests)
            .collect();
        let people = build_export_people(history.people, &self.people);
        Ok(RenderedGoal::builder()
            .data(serde_json::to_vec_pretty(&data)?)
            .markdown(markdown)
            .tasks(tasks)
            .requests(requests)
            .people(people)
            .build())
    }

    fn render_goal_body(
        &self,
        row: &goal::Model,
        key: &str,
        history: &GoalHistory,
        catalogs: &Catalogs,
    ) -> Result<(String, Value)> {
        let mut markdown = self.goal_header(row, key)?;
        let mut versions = Vec::with_capacity(history.terms.len());
        for version in &history.terms {
            let wordings = history
                .checks
                .get(&version.version)
                .map_or(&[][..], Vec::as_slice);
            self.write_terms(&mut markdown, version, wordings)?;
            versions.push(terms_data(version, wordings, &self.check_keys));
        }
        self.write_proposals(&mut markdown, &history.proposals)?;
        self.write_findings(&mut markdown, &history.findings)?;
        self.write_pursuits(&mut markdown, &history.pursuits, catalogs)?;
        self.write_verifiers(&mut markdown, &history.verifiers)?;
        self.write_periods(&mut markdown, &history.periods)?;
        self.write_plans(&mut markdown, &history.plans)?;
        self.write_rounds(&mut markdown, &history.rounds)?;
        self.write_spend_reports(&mut markdown, &history.spend, &history.rounds)?;
        self.write_updates(
            &mut markdown,
            &history.updates,
            &history.periods,
            &history.pursuits,
        )?;
        let people = build_export_people(history.people.iter().copied(), &self.people);
        let data = json!({
            "goal": goal_data(row, key),
            "terms": versions,
            "proposals": history.proposals.iter().map(|row| self.proposal_data(row)).collect::<Vec<_>>(),
            "findings": history.findings.iter().map(|row| self.finding_data(row)).collect::<Vec<_>>(),
            "pursuits": history.pursuits.iter().map(|row| self.pursuit_data(row, catalogs)).collect::<Vec<_>>(),
            "verifiers": history.verifiers.iter().map(|row| self.verifier_data(row)).collect::<Vec<_>>(),
            "periods": history.periods.iter().map(|row| self.period_data(row)).collect::<Vec<_>>(),
            "plans": history.plans.iter().map(|row| self.plan_data(row)).collect::<Vec<_>>(),
            "rounds": history.rounds.iter().map(|row| self.round_data(row)).collect::<Vec<_>>(),
            "spend_reports": history.spend.iter().map(|row| self.spend_data(row)).collect::<Vec<_>>(),
            "updates": history.updates.iter().map(|row| self.update_data(row)).collect::<Vec<_>>(),
            "people": people,
        });
        Ok((markdown, data))
    }

    fn person(&self, id: Uuid) -> String {
        self.people.get(&id.to_string()).map_or_else(
            || "a former member".to_owned(),
            |(name, former)| {
                if name == "a former member" {
                    name.clone()
                } else {
                    former_person_name(name, *former)
                }
            },
        )
    }

    fn agent(&self, id: Uuid) -> Option<&str> {
        self.agents.get(&id).map(String::as_str)
    }

    fn goal_header(&self, row: &goal::Model, key: &str) -> Result<String> {
        let state = msg!("export-goal-state", state = &row.state);
        let owner = msg!(
            "export-goal-owner",
            person = self.person(row.owner_person_id)
        );
        let mut md = format!("# {key} {}\n\n{state}\n{owner}\n", row.title);
        if let (Some(from), Some(cause), Some(at)) =
            (row.passed_from_person_id, &row.passed_cause, row.passed_at)
        {
            let to = self.person(row.owner_person_id);
            let from = self.person(from);
            let reason = msg!(
                "export-goal-passed-cause",
                cause = cause,
                to = to.clone(),
                from = from.clone()
            );
            writeln!(
                md,
                "{}",
                msg!(
                    "export-goal-passed-on",
                    to = to,
                    from = from,
                    at = at.to_rfc3339(),
                    reason = reason
                )
            )?;
        }
        if let Some(at) = row.finished_at {
            let at = at.to_rfc3339();
            let line = match row.finished_by_person_id {
                Some(id) => msg!("export-goal-finished-by", at = at, person = self.person(id)),
                None => msg!("export-goal-finished", at = at),
            };
            writeln!(md, "{line}")?;
        }
        if let Some(reason) = &row.drop_reason {
            writeln!(md, "\n{reason}")?;
        }
        self.write_not_yet(&mut md, row)?;
        Ok(md)
    }

    fn write_not_yet(&self, md: &mut String, row: &goal::Model) -> Result<()> {
        if row.not_yet_reason.is_none()
            && row.not_yet_at.is_none()
            && row.not_yet_by.is_none()
            && row.not_yet_check_id.is_none()
        {
            return Ok(());
        }
        let line = match (row.not_yet_at, row.not_yet_by) {
            (Some(at), Some(by)) => msg!(
                "export-goal-not-yet-by-at",
                person = self.person(by),
                at = at.to_rfc3339(),
            ),
            (Some(at), None) => msg!("export-goal-not-yet-at", at = at.to_rfc3339()),
            (None, Some(by)) => msg!("export-goal-not-yet-by", person = self.person(by)),
            (None, None) => msg!("export-goal-not-yet"),
        };
        writeln!(md, "\n{line}")?;
        if let Some(reason) = &row.not_yet_reason {
            writeln!(
                md,
                "{}",
                msg!("export-goal-not-yet-reason", reason = reason)
            )?;
        }
        Ok(())
    }
}

async fn load_history(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<HashMap<Uuid, GoalHistory>> {
    let mut history = HashMap::<_, GoalHistory>::new();
    for row in GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?
    {
        history.entry(row.goal_id).or_default().terms.push(row);
    }
    for row in GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?
    {
        history
            .entry(row.goal_id)
            .or_default()
            .checks
            .entry(row.version)
            .or_default()
            .push(row);
    }
    for row in GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?
    {
        history.entry(row.goal_id).or_default().findings.push(row);
    }
    for row in GoalUpdateRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?
    {
        history.entry(row.goal_id).or_default().updates.push(row);
    }
    load_activity(tx, tenant, goals, &mut history).await?;
    Ok(history)
}

async fn load_activity(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
    history: &mut HashMap<Uuid, GoalHistory>,
) -> Result<()> {
    for proposal in proposals::load(tx, tenant, goals).await? {
        if let Some(goal) = proposal.request.goal_id {
            history.entry(goal).or_default().proposals.push(proposal);
        }
    }
    for row in pursuits::load_pursuits(tx, tenant, goals).await? {
        history.entry(row.goal_id).or_default().pursuits.push(row);
    }
    for row in pursuits::load_verifiers(tx, tenant, goals).await? {
        history.entry(row.goal_id).or_default().verifiers.push(row);
    }
    for row in periods::load(tx, tenant, goals).await? {
        history.entry(row.goal_id).or_default().periods.push(row);
    }
    for plan in plans::load(tx, tenant, goals).await? {
        history
            .entry(plan.row.goal_id)
            .or_default()
            .plans
            .push(plan);
    }
    for round in rounds::load(tx, tenant, goals).await? {
        history
            .entry(round.row.goal_id)
            .or_default()
            .rounds
            .push(round);
    }
    for row in spend::load(tx, tenant, goals).await? {
        history.entry(row.goal_id).or_default().spend.push(row);
    }
    for (goal_id, req_id) in load_blocked_request_ids(tx, tenant, goals).await? {
        history
            .entry(goal_id)
            .or_default()
            .blocked_requests
            .push(req_id);
    }
    Ok(())
}

async fn load_blocked_request_ids(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>> {
    let mut rows = Vec::new();
    for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
        let batch_rows: Vec<(Option<Uuid>, Uuid)> = request::Entity::find()
            .select_only()
            .columns([request::Column::GoalId, request::Column::Id])
            .filter(request::Column::TenantId.eq(tenant))
            .filter(request::Column::GoalId.is_in(batch.iter().copied()))
            .filter(request::Column::Kind.eq("blocked_goal"))
            .into_tuple()
            .all(tx)
            .await?;
        rows.extend(batch_rows.into_iter().filter_map(|(g, id)| Some((g?, id))));
    }
    Ok(rows)
}

fn person_ids(row: &goal::Model, history: &GoalHistory) -> Vec<Uuid> {
    let mut ids = text_person_ids(history);
    ids.extend([row.owner_person_id]);
    ids.extend(row.passed_from_person_id);
    ids.extend(row.finished_by_person_id);
    ids.extend(row.not_yet_by);
    ids.extend(history.terms.iter().map(|terms| terms.made_by_person_id));
    ids.extend(
        history
            .checks
            .values()
            .flatten()
            .filter_map(|check| check.decider_person_id),
    );
    ids.extend(history.findings.iter().map(|finding| finding.person_id));
    ids.extend(history.pursuits.iter().map(|row| row.sponsor_person_id));
    ids.extend(history.verifiers.iter().map(|row| row.sponsor_person_id));
    ids.extend(
        history
            .periods
            .iter()
            .filter_map(|period| period.finished_by_person_id),
    );
    ids.extend(history.plans.iter().map(|plan| plan.row.person_id));
    ids.extend(history.plans.iter().flat_map(|p| p.contents.person_ids()));
    ids.extend(history.rounds.iter().map(|round| round.row.person_id));
    ids.extend(history.spend.iter().map(|row| row.sponsor_person_id));
    ids.extend(history.updates.iter().map(|row| row.sponsor_person_id));
    for version in history.proposals.iter().flat_map(|p| &p.versions) {
        ids.push(version.row.author_person_id);
        if let Some(draft) = &version.draft {
            ids.extend(
                draft
                    .checks
                    .iter()
                    .filter_map(|check| check.decider_person_id),
            );
        }
    }
    ids
}

fn text_person_ids(history: &GoalHistory) -> Vec<Uuid> {
    let mut ids = HashSet::new();
    let drafts = history
        .proposals
        .iter()
        .flat_map(|p| &p.versions)
        .filter_map(|v| v.draft.as_ref());
    for row in history.terms.iter().chain(drafts.clone().map(|d| &d.terms)) {
        collect_text_ids(&row.outcome, &mut ids);
        for value in [&row.constraints, &row.budget_words].into_iter().flatten() {
            collect_text_ids(value, &mut ids);
        }
        collect_text_ids(&row.gates, &mut ids);
    }
    for check in history
        .checks
        .values()
        .flatten()
        .chain(drafts.flat_map(|d| &d.checks))
    {
        collect_text_ids(&check.wording, &mut ids);
        if let Some(evidence) = &check.evidence_needed {
            collect_text_ids(evidence, &mut ids);
        }
    }
    ids.iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect()
}

async fn load_tasks_and_results(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    history: &HashMap<Uuid, GoalHistory>,
) -> Result<(HashMap<Uuid, TaskRef>, HashMap<Uuid, Vec<UpdateResult>>)> {
    let updates: Vec<_> = history
        .values()
        .flat_map(|goal| &goal.updates)
        .map(|row| row.id)
        .collect();
    let links = GoalUpdateResultRepository::builder()
        .connection(tx)
        .build()
        .for_updates(&updates)
        .await?;
    let plan_task_ids = history
        .values()
        .flat_map(|goal| &goal.plans)
        .flat_map(|plan| plan.contents.task_ids());
    let tasks = live_tasks(
        tx,
        links.iter().map(|link| link.task_id).chain(plan_task_ids),
    )
    .await?;
    let task_refs: HashMap<_, _> = tasks
        .into_values()
        .filter(|task| task.tenant_id == tenant && task.space_id == space)
        .map(|task| {
            (
                task.id,
                TaskRef {
                    task: encode_task_id(task.random_id),
                    key: format_key(KeyKind::Task, task.number),
                    task_id: task.id,
                    brief: task.brief,
                },
            )
        })
        .collect();
    let mut results = HashMap::<_, Vec<_>>::new();
    for link in links {
        if let Some(task) = task_refs.get(&link.task_id) {
            results
                .entry(link.update_id)
                .or_default()
                .push(UpdateResult {
                    task: task.task.clone(),
                    key: task.key.clone(),
                    version: link.version,
                    task_id: task.task_id,
                });
        }
    }
    Ok((task_refs, results))
}

fn evidence_paths(
    history: &HashMap<Uuid, GoalHistory>,
    file_paths: &HashMap<(Uuid, u64), String>,
) -> HashMap<Uuid, BTreeMap<u64, String>> {
    let files: HashSet<_> = history
        .values()
        .flat_map(|goal| &goal.findings)
        .filter_map(|finding| finding.evidence_file_id)
        .collect();
    let mut evidence = HashMap::<_, BTreeMap<_, _>>::new();
    for (&(id, version), path) in file_paths {
        if files.contains(&id) {
            evidence
                .entry(id)
                .or_default()
                .insert(version, path.clone());
        }
    }
    evidence
}

fn goal_data(row: &goal::Model, key: &str) -> Value {
    json!({
        "id": row.id,
        "key": key,
        "space_id": row.space_id,
        "title": row.title,
        "state": row.state,
        "kind": row.kind,
        "owner_id": row.owner_person_id,
        "passed_from": row.passed_from_person_id,
        "passed_cause": row.passed_cause,
        "passed_at": row.passed_at,
        "terms_version": row.terms_version,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "finished_at": row.finished_at,
        "finished_by": row.finished_by_person_id,
        "drop_reason": row.drop_reason,
        "confirmation_state": row.confirmation_state,
        "not_yet_reason": row.not_yet_reason,
        "not_yet_at": row.not_yet_at,
        "not_yet_by": row.not_yet_by,
        "not_yet_check_id": row.not_yet_check_id,
    })
}

fn terms_data(
    row: &terms::Model,
    wordings: &[check::Model],
    keys: &HashMap<Uuid, String>,
) -> Value {
    let mut data = terms_wording_data(row, wordings, keys);
    data["version"] = json!(row.version);
    data["made_by"] = json!(row.made_by_person_id);
    data["made_at"] = json!(row.made_at);
    data["made_channel"] = json!(row.made_channel);
    data
}

fn terms_wording_data(
    row: &terms::Model,
    wordings: &[check::Model],
    keys: &HashMap<Uuid, String>,
) -> Value {
    let checks: Vec<_> = wordings
        .iter()
        .map(|check| check_data(check, keys))
        .collect();
    json!({
        "title": row.title,
        "outcome": row.outcome,
        "constraints": row.constraints,
        "checks": checks,
        "deadline": row.deadline,
        "period": row.period,
        "cadence": row.cadence,
        "budget_amount": row.budget_amount,
        "budget_unit": row.budget_unit,
        "budget_words": row.budget_words,
        "gates": row.gates,
    })
}

fn check_data(row: &check::Model, keys: &HashMap<Uuid, String>) -> Value {
    json!({
        "id": row.check_id,
        "key": keys.get(&row.check_id),
        "wording": row.wording,
        "wording_version": row.wording_version,
        "evidence_needed": row.evidence_needed,
        "kind": row.kind,
        "target_name": row.target_name,
        "target_unit": row.target_unit,
        "target_direction": row.target_direction,
        "target_baseline": row.target_baseline,
        "target_value": row.target_value,
        "decider_id": row.decider_person_id,
    })
}

fn goal_words(text: &Value) -> String {
    text["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            part["quoted"]
                .as_str()
                .or_else(|| part["inferred"].as_str())
        })
        .collect()
}

impl GoalExportBatch {
    fn finding_data(&self, row: &finding::Model) -> Value {
        json!({
            "id": row.id,
            "check_id": row.check_id,
            "round_id": row.round_id,
            "wording_version": row.wording_version,
            "person_id": row.person_id,
            "agent_id": row.agent_id,
            "agent_name": row.agent_id.and_then(|id| self.agent(id)),
            "verdict": row.verdict,
            "independent": row.independent,
            "sets_state": row.sets_state,
            "reading_value": row.reading_value,
            "reading_unit": row.reading_unit,
            "evidence_link": row.evidence_link,
            "evidence_note": row.evidence_note,
            "evidence_file_id": row.evidence_file_id,
            "evidence_version_id": row.evidence_version_id,
            "evidence_agent_id": row.evidence_agent_id,
            "evidence_agent_name": row.evidence_agent_id.and_then(|id| self.agent(id)),
            "created_at": row.created_at,
        })
    }

    fn update_data(&self, row: &update::Model) -> Value {
        json!({
            "id": row.id,
            "pursuit_id": row.pursuit_id,
            "period_id": row.period_id,
            "spend_report_id": row.spend_report_id,
            "headline": row.headline,
            "health": row.health,
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "sponsor_id": row.sponsor_person_id,
            "plan": row.plan,
            "verified": row.verified,
            "remaining": row.remaining,
            "next": row.next,
            "done": row.done,
            "stopped": row.stopped_reason,
            "results": self.results.get(&row.id).map_or(&[][..], Vec::as_slice),
            "created_at": row.created_at,
        })
    }

    fn write_terms(
        &self,
        md: &mut String,
        row: &terms::Model,
        wordings: &[check::Model],
    ) -> Result<()> {
        let heading = msg!("export-goal-terms", version = row.version.to_string());
        let author = msg!(
            "export-goal-terms-author",
            person = self.person(row.made_by_person_id),
            at = row.made_at.to_rfc3339(),
        );
        writeln!(md, "\n{heading} · {}\n\n{author}\n", row.title)?;
        self.write_terms_body(md, (row, wordings), &self.check_keys, TermsLevel::Committed)
    }

    fn write_terms_body(
        &self,
        md: &mut String,
        (row, wordings): (&terms::Model, &[check::Model]),
        keys: &HashMap<Uuid, String>,
        level: TermsLevel,
    ) -> Result<()> {
        writeln!(md, "{}", goal_words(&row.outcome))?;
        if let Some(constraints) = &row.constraints {
            writeln!(
                md,
                "\n{}",
                msg!("export-goal-constraints", words = goal_words(constraints))
            )?;
        }
        writeln!(md)?;
        write_goal_schedule(md, row)?;
        self.write_gates(md, &row.gates, level)?;
        if !wordings.is_empty() {
            let heading = match level {
                TermsLevel::Committed => msg!("export-goal-checks"),
                TermsLevel::Proposed => msg!("export-goal-proposal-checks"),
            };
            writeln!(md, "\n{heading}\n")?;
            for check in wordings {
                self.write_check(md, check, keys)?;
            }
        }
        Ok(())
    }

    fn write_gates(&self, md: &mut String, gates: &Value, level: TermsLevel) -> Result<()> {
        let Some(gates) = gates.as_array().filter(|gates| !gates.is_empty()) else {
            return Ok(());
        };
        let heading = match level {
            TermsLevel::Committed => msg!("export-goal-gates"),
            TermsLevel::Proposed => msg!("export-goal-proposal-gates"),
        };
        writeln!(md, "\n{heading}\n")?;
        for gate in gates {
            let wording = goal_words(&gate["wording"]);
            let person = gate["person_id"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok());
            write!(md, "- {wording}")?;
            if let Some(id) = person {
                write!(
                    md,
                    " · {}",
                    msg!("export-goal-decider", person = self.person(id))
                )?;
            }
            writeln!(md)?;
        }
        Ok(())
    }

    fn write_check(
        &self,
        md: &mut String,
        row: &check::Model,
        keys: &HashMap<Uuid, String>,
    ) -> Result<()> {
        let key = keys.get(&row.check_id).map_or("", String::as_str);
        let kind = msg!("export-goal-check-kind", kind = &row.kind);
        writeln!(md, "- {key} {} ({kind})", goal_words(&row.wording))?;
        if let Some(person) = row.decider_person_id {
            writeln!(
                md,
                "  {}",
                msg!("export-goal-decider", person = self.person(person))
            )?;
        }
        if let Some(evidence) = &row.evidence_needed {
            writeln!(
                md,
                "  {}",
                msg!("export-goal-evidence-needed", words = goal_words(evidence))
            )?;
        }
        if let (Some(name), Some(unit), Some(direction), Some(baseline), Some(target)) = (
            &row.target_name,
            &row.target_unit,
            &row.target_direction,
            row.target_baseline,
            row.target_value,
        ) {
            let line = msg!(
                "export-goal-target",
                name = name,
                unit = unit,
                direction = direction.replace('_', " "),
                baseline = baseline.to_string(),
                target = target.to_string(),
            );
            writeln!(md, "  {line}")?;
        }
        Ok(())
    }

    fn write_findings(&self, md: &mut String, rows: &[finding::Model]) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-findings"))?;
        }
        for row in rows {
            let key = self
                .check_keys
                .get(&row.check_id)
                .map_or("", String::as_str);
            let at = row.created_at.to_rfc3339();
            let author = self.author(row.person_id, row.agent_id);
            writeln!(md, "- {key} · {} · {author} · {at}", row.verdict)?;
            if let (Some(value), Some(unit)) = (row.reading_value, &row.reading_unit) {
                writeln!(
                    md,
                    "  {}",
                    msg!(
                        "export-goal-reading",
                        value = value.to_string(),
                        unit = unit
                    )
                )?;
            }
            if let Some(id) = row.evidence_agent_id {
                let name = self
                    .agent(id)
                    .map_or_else(|| msg!("export-goal-former-agent"), str::to_owned);
                writeln!(md, "  {}", msg!("export-goal-evidence-by", agent = name))?;
            }
            for evidence in [&row.evidence_note, &row.evidence_link]
                .into_iter()
                .flatten()
            {
                writeln!(md, "  {evidence}")?;
            }
            if let Some(id) = row.evidence_file_id {
                self.write_evidence_paths(md, id)?;
            }
        }
        Ok(())
    }

    fn write_evidence_paths(&self, md: &mut String, id: Uuid) -> Result<()> {
        if let Some(paths) = self.evidence.get(&id) {
            for path in paths.values() {
                writeln!(
                    md,
                    "  {}",
                    msg!("export-goal-evidence-file", path = md_code(path))
                )?;
            }
        } else {
            writeln!(md, "  {}", msg!("export-goal-evidence-missing"))?;
        }
        Ok(())
    }

    fn author(&self, person: Uuid, agent: Option<Uuid>) -> String {
        let person = self.person(person);
        match agent {
            Some(id) => {
                let agent = self
                    .agent(id)
                    .map_or_else(|| msg!("export-goal-former-agent"), str::to_owned);
                msg!("export-goal-agent-author", agent = agent, person = person)
            }
            None => person,
        }
    }

    fn write_updates(
        &self,
        md: &mut String,
        rows: &[update::Model],
        periods: &[period::Model],
        pursuits: &[pursuit::Model],
    ) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-updates"))?;
        }
        for row in rows {
            let at = row.created_at.to_rfc3339();
            let health = msg!("export-goal-update-health", health = &row.health);
            let author = self.author(row.sponsor_person_id, Some(row.agent_id));
            let period = periods
                .iter()
                .find(|period| period.id == row.period_id)
                .map(|period| {
                    msg!(
                        "export-goal-period-heading",
                        number = period.number.to_string()
                    )
                });
            writeln!(md, "### {}\n", row.headline)?;
            if let Some(period) = period {
                write!(md, "{period} · ")?;
            }
            write!(md, "{health} · {author} · {at}")?;
            if let Some(pursuit) = pursuits.iter().find(|p| p.id == row.pursuit_id) {
                write!(
                    md,
                    " · {}",
                    msg!(
                        "export-goal-update-pursuit",
                        at = pursuit.started_at.to_rfc3339()
                    )
                )?;
            }
            writeln!(md)?;
            self.write_update_details(md, row)?;
        }
        Ok(())
    }

    fn write_update_details(&self, md: &mut String, row: &update::Model) -> Result<()> {
        for line in [
            row.done.then(|| msg!("export-goal-update-done")),
            row.plan
                .as_ref()
                .map(|text| msg!("export-goal-update-plan", text = text)),
            row.remaining
                .as_ref()
                .map(|text| msg!("export-goal-update-remaining", text = text)),
            row.next
                .as_ref()
                .map(|text| msg!("export-goal-update-next", text = text)),
            row.stopped_reason
                .as_ref()
                .map(|text| msg!("export-goal-update-stopped", text = text)),
        ]
        .into_iter()
        .flatten()
        {
            writeln!(md, "\n{line}")?;
        }
        for entry in row.verified.as_array().into_iter().flatten() {
            if let (Some(id), Some(text)) = (entry["check"].as_str(), entry["text"].as_str()) {
                let key = Uuid::parse_str(id)
                    .ok()
                    .and_then(|id| self.check_keys.get(&id))
                    .map_or(id, String::as_str);
                writeln!(
                    md,
                    "\n{}",
                    msg!("export-goal-update-verified", check = key, text = text)
                )?;
            }
        }
        for link in self.results.get(&row.id).into_iter().flatten() {
            writeln!(
                md,
                "\n{}",
                msg!(
                    "export-goal-update-result",
                    key = &link.key,
                    version = link.version.to_string()
                )
            )?;
        }
        writeln!(md)?;
        Ok(())
    }
}

fn write_goal_schedule(md: &mut String, row: &terms::Model) -> Result<()> {
    if let Some(deadline) = &row.deadline {
        writeln!(md, "{}", msg!("export-goal-deadline", date = deadline))?;
    }
    if let Some(period) = &row.period {
        writeln!(
            md,
            "{}",
            msg!("export-goal-period", period = period.replace('_', " "))
        )?;
    }
    writeln!(
        md,
        "{}",
        msg!(
            "export-goal-cadence",
            cadence = row.cadence.replace('_', " ")
        )
    )?;
    if let (Some(amount), Some(unit)) = (row.budget_amount, &row.budget_unit) {
        writeln!(
            md,
            "{}",
            msg!(
                "export-goal-budget",
                amount = amount.to_string(),
                unit = unit
            )
        )?;
        if let Some(words) = &row.budget_words {
            writeln!(md, "{}", goal_words(words))?;
        }
    }
    Ok(())
}
