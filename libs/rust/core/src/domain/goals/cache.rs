use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, Utc};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::chapters::Chapter;
use super::check_state::Absence;
use super::health_inputs::RuleInputs;
use super::periods::StandingClock;
use super::words::name_ids;
use super::{GoalAgent, GoalError};
use crate::domain::agent_names::{qualified_agent_name, qualifies_for_caller};
use crate::domain::agent_waiting::waiting_words_input;
use crate::domain::live::readable_live_tasks;
use crate::domain::people::people_with_former;
use crate::domain::person_request_list::{computed_requests, project_picks};
use crate::domain::request_decide::live_database_now;
use crate::domain::request_reads::conceals_request_details;
use crate::domain::space_access::read_operation_allowed;
use crate::domain::space_hold::EffectivePick;
use crate::domain::stored::{require_stored_id, stored_id};
use crate::domain::task_snapshot;
use crate::entity::{
    member, space_goal, space_goal_check, space_goal_finding, space_goal_period, space_goal_plan,
    space_goal_pursuit, space_goal_spend_report, space_goal_term_check, space_goal_terms,
    space_goal_update, space_goal_verifier, space_person_request, space_request_hold, space_task,
};
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPeriodRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalSpendReportRepository, GoalTermCheckRepository, GoalTermsRepository,
    GoalUpdateRepository, MemberRepository, PersonRequestRepository, TaskRepository, unique_uuids,
};
use crate::{
    AgentVendorMark, CallTarget, Caller, CallerError, LibraryState, RequestAudience,
    ServerWordsInput, SpaceRole,
};

/// Goal-wide rows loaded once per call and shared across goal rendering, plan, bearings, and outline.
pub(in crate::domain::goals) struct GoalCache {
    pub goal_id: Uuid,
    pub db_now: DateTime<Utc>,
    pub read_time: DateTime<Utc>,
    pub terms: Vec<space_goal_terms::Model>,
    pub periods: Vec<space_goal_period::Model>,
    pub identities: Vec<space_goal_check::Model>,
    pub term_checks: Vec<space_goal_term_check::Model>,
    pub findings: Vec<space_goal_finding::Model>,
    pub pursuits: Vec<space_goal_pursuit::Model>,
    pub updates: Vec<space_goal_update::Model>,
    pub spend_reports: Vec<space_goal_spend_report::Model>,
    pub plans: Vec<space_goal_plan::Model>,
    pub members: Vec<member::Model>,
    pub raw_requests: Vec<space_person_request::Model>,
    pub holds: Vec<space_request_hold::Model>,
    pub picks: HashMap<Uuid, EffectivePick>,
    pub effective_requests: Vec<space_person_request::Model>,
    pub tasks: Vec<space_task::Model>,
    pub readable_task_ids: HashSet<Uuid>,
    pub people: HashMap<String, (String, bool)>,
    pub agent_vendor_marks: HashMap<Uuid, AgentVendorMark>,
    pub queried_vendor_agents: HashSet<Uuid>,
    pub owner_time_zone: Option<String>,
    pub request_audience: RequestAudience,
    pub conceals_request_details: bool,
    pub request_words: Option<ServerWordsInput>,
    pub can_get_request: bool,
    pub rule_inputs: RuleInputs,
}

struct CachedGoalTables {
    terms: Vec<space_goal_terms::Model>,
    periods: Vec<space_goal_period::Model>,
    identities: Vec<space_goal_check::Model>,
    term_checks: Vec<space_goal_term_check::Model>,
    findings: Vec<space_goal_finding::Model>,
    pursuits: Vec<space_goal_pursuit::Model>,
    updates: Vec<space_goal_update::Model>,
    spend_reports: Vec<space_goal_spend_report::Model>,
    plans: Vec<space_goal_plan::Model>,
}

struct CachedWorkTables {
    members: Vec<member::Model>,
    raw_requests: Vec<space_person_request::Model>,
    holds: Vec<space_request_hold::Model>,
    picks: HashMap<Uuid, EffectivePick>,
    effective_requests: Vec<space_person_request::Model>,
    tasks: Vec<space_task::Model>,
    readable_task_ids: HashSet<Uuid>,
}

struct CachedCallerContext {
    request_audience: RequestAudience,
    conceals_request_details: bool,
    request_words: Option<ServerWordsInput>,
    can_get_request: bool,
    owner_time_zone: Option<String>,
}

impl GoalCache {
    pub(super) async fn load(
        context @ (tx, state, _): (&DatabaseTransaction, &LibraryState, &Caller),
        goal: &space_goal::Model,
    ) -> Result<Self, GoalError> {
        let db_now = live_database_now(tx).await?;
        let read_time = state.read_time();
        let tables = Self::load_goal_tables(tx, goal).await?;
        let work = Self::load_work_tables(context, goal, db_now).await?;
        let access = Self::load_caller_context(context, goal).await?;
        let (agent_vendor_marks, queried_vendor_agents, people) =
            Self::load_actor_names(context, goal, (&tables, &work), read_time).await?;
        let mut cache = Self {
            goal_id: goal.id,
            db_now,
            read_time,
            terms: tables.terms,
            periods: tables.periods,
            identities: tables.identities,
            term_checks: tables.term_checks,
            findings: tables.findings,
            pursuits: tables.pursuits,
            updates: tables.updates,
            spend_reports: tables.spend_reports,
            plans: tables.plans,
            members: work.members,
            raw_requests: work.raw_requests,
            holds: work.holds,
            picks: work.picks,
            effective_requests: work.effective_requests,
            tasks: work.tasks,
            readable_task_ids: work.readable_task_ids,
            people,
            agent_vendor_marks,
            queried_vendor_agents,
            owner_time_zone: access.owner_time_zone,
            request_audience: access.request_audience,
            conceals_request_details: access.conceals_request_details,
            request_words: access.request_words,
            can_get_request: access.can_get_request,
            rule_inputs: RuleInputs::default(),
        };
        cache.rule_inputs = RuleInputs::load_cached((tx, state), goal, &cache).await?;
        Ok(cache)
    }

    async fn load_actor_names(
        (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
        goal: &space_goal::Model,
        (tables, work): (&CachedGoalTables, &CachedWorkTables),
        read_time: DateTime<Utc>,
    ) -> Result<
        (
            HashMap<Uuid, AgentVendorMark>,
            HashSet<Uuid>,
            HashMap<String, (String, bool)>,
        ),
        GoalError,
    > {
        let agent_ids = collect_agent_ids(
            (&work.members, &tables.pursuits, &tables.findings),
            (&tables.spend_reports, &tables.plans, &work.tasks),
            (&work.raw_requests, &tables.updates),
        );
        let queried: HashSet<_> = agent_ids.iter().copied().collect();
        let marks = if agent_ids.is_empty() {
            HashMap::new()
        } else {
            state
                .agent_vendor_marks(tx, goal.tenant_id, &agent_ids, read_time)
                .await?
        };
        let person_ids = collect_person_ids(
            (goal, &work.members, &tables.terms, &tables.term_checks),
            (&tables.findings, &tables.pursuits, &tables.updates),
            (
                &tables.spend_reports,
                &work.raw_requests,
                &work.effective_requests,
            ),
        );
        let people = people_with_former(tx, &caller.tenant_id, &person_ids).await?;
        Ok((marks, queried, people))
    }

    async fn load_goal_tables(
        tx: &DatabaseTransaction,
        goal: &space_goal::Model,
    ) -> Result<CachedGoalTables, GoalError> {
        let tenant_id = goal.tenant_id;
        Ok(CachedGoalTables {
            terms: GoalTermsRepository::builder()
                .connection(tx)
                .build()
                .history_through(tenant_id, goal.id, None)
                .await?,
            periods: GoalPeriodRepository::builder()
                .connection(tx)
                .build()
                .for_goals(&[goal.id])
                .await?,
            identities: GoalCheckRepository::builder()
                .connection(tx)
                .build()
                .for_goal(goal.id)
                .await?,
            term_checks: GoalTermCheckRepository::builder()
                .connection(tx)
                .build()
                .for_goals(tenant_id, &[goal.id])
                .await?,
            findings: GoalFindingRepository::builder()
                .connection(tx)
                .build()
                .history_through(tenant_id, goal.id, None)
                .await?,
            pursuits: GoalPursuitRepository::builder()
                .connection(tx)
                .build()
                .for_goal(goal.id)
                .await?,
            updates: GoalUpdateRepository::builder()
                .connection(tx)
                .build()
                .for_goals(tenant_id, &[goal.id])
                .await?,
            spend_reports: GoalSpendReportRepository::builder()
                .connection(tx)
                .build()
                .for_goals(tenant_id, &[goal.id])
                .await?,
            plans: GoalPlanRepository::builder()
                .connection(tx)
                .build()
                .history_through(tenant_id, goal.id, None)
                .await?,
        })
    }

    async fn load_work_tables(
        (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
        goal: &space_goal::Model,
        db_now: DateTime<Utc>,
    ) -> Result<CachedWorkTables, GoalError> {
        let tenant_id = goal.tenant_id;
        let members = MemberRepository::builder()
            .connection(tx)
            .build()
            .for_space(tenant_id, goal.space_id)
            .await?;
        let raw_requests = PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .outline_for_goal(goal.id)
            .await?;
        let (holds, picks, effective_requests) = if raw_requests.is_empty() {
            (Vec::new(), HashMap::new(), Vec::new())
        } else {
            let request_ids: Vec<_> = raw_requests.iter().map(|r| r.id).collect();
            let (holds, picks) = project_picks(tx, &request_ids, db_now).await?;
            let effective_requests = computed_requests(tx, &raw_requests, &holds, &picks).await?;
            (holds, picks, effective_requests)
        };
        let snapshot = task_snapshot::for_goals(
            tx,
            (tenant_id, &[goal.id]),
            db_now,
            state.settings().core.tasks.claim_lease,
        )
        .await?;
        let tasks = TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build()
            .under_goal(goal.id)
            .await?;
        let readable_task_ids = readable_live_tasks(state, tx, Some(caller), &tasks).await?;
        Ok(CachedWorkTables {
            members,
            raw_requests,
            holds,
            picks,
            effective_requests,
            tasks,
            readable_task_ids,
        })
    }

    async fn load_caller_context(
        (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
        goal: &space_goal::Model,
    ) -> Result<CachedCallerContext, GoalError> {
        let request_audience = state
            .request_audience(tx, caller)
            .await
            .map_err(caller_error)?;
        let conceals_request_details = conceals_request_details(state, tx, caller).await?;
        let request_words = if conceals_request_details {
            Some(
                waiting_words_input(state.settings(), tx, caller, "")
                    .await
                    .map_err(anyhow::Error::from)?,
            )
        } else {
            None
        };
        let can_get_request = read_operation_allowed(
            tx,
            state,
            caller,
            CallTarget::Space(&goal.space_id.to_string()),
            "get_request",
        )
        .await?;
        let owner_time_zone = state
            .person_time_zone(tx, goal.tenant_id, goal.owner_person_id)
            .await?;
        Ok(CachedCallerContext {
            request_audience,
            conceals_request_details,
            request_words,
            can_get_request,
            owner_time_zone,
        })
    }

    pub(super) fn chapters(&self, goal: &space_goal::Model) -> Result<Vec<Chapter>, GoalError> {
        super::history::chapters_from_parts(
            goal,
            &self.periods,
            &self.terms,
            self.owner_time_zone.as_deref(),
            self.read_time,
        )
    }

    pub(super) fn terms_at(&self, version: i64) -> Option<&space_goal_terms::Model> {
        self.terms.iter().find(|t| t.version == version)
    }

    pub(super) fn standing_clock_at(&self, at: DateTime<Utc>) -> Option<StandingClock> {
        let mut standing: Vec<_> = self.terms.iter().filter(|t| t.period.is_some()).collect();
        standing.sort_by_key(|t| t.version);
        let mut clock: Option<StandingClock> = None;
        for terms in standing {
            if let Some(clock) = &mut clock {
                clock.terms.push((*terms).clone());
                continue;
            }
            if let Ok(Some(mut found)) = super::periods::standing_clock(terms, &self.periods, at) {
                found.terms.push((*terms).clone());
                clock = Some(found);
            }
        }
        clock
    }

    pub(super) fn finding_bound_at(
        &self,
        at: DateTime<Utc>,
    ) -> Option<(DateTime<FixedOffset>, DateTime<FixedOffset>)> {
        self.standing_clock_at(at)
            .map(|c| (c.current.starts_at, c.current.due_at))
    }

    pub(super) fn reopened_versions(&self, checks: &[space_goal_term_check::Model]) -> Vec<i64> {
        let set_at: HashSet<i64> = checks.iter().map(|c| c.wording_version).collect();
        self.terms
            .iter()
            .filter(|t| set_at.contains(&t.version) && t.reopened_from_achieved)
            .map(|t| t.version)
            .collect()
    }

    pub(super) fn check_reset_at(&self, version: i64) -> Option<DateTime<FixedOffset>> {
        let max_wording = self
            .term_checks
            .iter()
            .filter(|c| c.version <= version)
            .map(|c| c.wording_version)
            .max()?;
        self.terms_at(max_wording).map(|t| t.made_at)
    }

    pub(super) fn agent_names(&self) -> HashMap<Uuid, String> {
        self.members
            .iter()
            .filter_map(|row| Some((row.agent_id?, row.agent_name.clone()?)))
            .collect()
    }

    pub(super) fn agent_names_for(&self, reader_person: &str) -> HashMap<Uuid, String> {
        let reader = stored_id(reader_person);
        self.members
            .iter()
            .filter_map(|row| {
                let id = row.agent_id?;
                let name = row.agent_name.as_deref()?;
                let person = (Some(row.account_id) != reader)
                    .then(|| {
                        self.people
                            .get(&row.account_id.to_string())
                            .map(|(n, _)| n.as_str())
                    })
                    .flatten();
                Some((id, qualified_agent_name(name, person)))
            })
            .collect()
    }

    pub(super) fn agent_names_for_reader(&self, caller: Option<&Caller>) -> HashMap<Uuid, String> {
        match caller {
            Some(caller) if qualifies_for_caller(caller) => {
                self.agent_names_for(caller.person_id())
            }
            _ => self.agent_names(),
        }
    }

    pub(super) fn named_agents_in_memory(
        &self,
        reader: Option<&Caller>,
        agents: &[Uuid],
    ) -> Result<HashMap<Uuid, GoalAgent>, GoalError> {
        if agents.is_empty() {
            return Ok(HashMap::new());
        }
        let names = self.agent_names_for_reader(reader);
        agents
            .iter()
            .map(|&id| {
                let name = names.get(&id).cloned().ok_or_else(|| {
                    sea_orm::DbErr::Type("Missing agent membership display name".into())
                })?;
                let vendor = self
                    .agent_vendor_marks
                    .get(&id)
                    .map(|mark| mark.vendor_name.clone())
                    .unwrap_or_default();
                Ok((id, GoalAgent { id, name, vendor }))
            })
            .collect()
    }

    pub(super) async fn named_agents_and_sponsors(
        &self,
        (tx, state): (&DatabaseTransaction, &LibraryState),
        tenant: &str,
        agents: &[Uuid],
        reader: Option<&Caller>,
    ) -> Result<(HashMap<Uuid, GoalAgent>, HashMap<Uuid, Uuid>), GoalError> {
        if agents.is_empty() {
            return Ok((HashMap::new(), HashMap::new()));
        }
        let missing: Vec<_> = agents
            .iter()
            .copied()
            .filter(|id| !self.queried_vendor_agents.contains(id))
            .collect();
        let mut marks = self.agent_vendor_marks.clone();
        if !missing.is_empty() {
            marks.extend(
                state
                    .agent_vendor_marks(tx, require_stored_id(tenant)?, &missing, self.read_time)
                    .await?,
            );
        }
        let names = self.agent_names_for_reader(reader);
        let mut sponsors: HashMap<Uuid, Uuid> = marks
            .iter()
            .map(|(&id, mark)| (id, mark.sponsor_id))
            .collect();
        for member in self.members.iter().filter(|m| m.agent_id.is_some()) {
            if let Some(id) = member.agent_id {
                sponsors.entry(id).or_insert(member.account_id);
            }
        }
        let out = agents
            .iter()
            .map(|&id| {
                let name = names.get(&id).cloned().ok_or_else(|| {
                    sea_orm::DbErr::Type("Missing agent membership display name".into())
                })?;
                let vendor = marks
                    .get(&id)
                    .map(|mark| mark.vendor_name.clone())
                    .unwrap_or_default();
                Ok((id, GoalAgent { id, name, vendor }))
            })
            .collect::<Result<_, GoalError>>()?;
        Ok((out, sponsors))
    }

    pub(super) fn absent_deciders(&self, named: &[Uuid]) -> HashMap<Uuid, Absence> {
        unique_uuids(named)
            .into_iter()
            .filter_map(|person| {
                let member = self.members.iter().find(|m| {
                    m.account_id == person && m.agent_id.is_none() && m.state == "active"
                });
                match member {
                    None => Some((person, Absence::Left)),
                    Some(m) if m.role == SpaceRole::Viewer.as_str() => {
                        Some((person, Absence::Viewer))
                    }
                    Some(_) => None,
                }
            })
            .collect()
    }

    pub(super) fn retain_writing_verifiers(&self, rows: &mut Vec<space_goal_verifier::Model>) {
        let viewer = SpaceRole::Viewer.as_str();
        rows.retain(|row| {
            self.members.iter().any(|m| {
                m.agent_id == Some(row.agent_id) && m.state == "active" && m.role != viewer
            }) && self.members.iter().any(|m| {
                m.agent_id.is_none()
                    && m.account_id == row.sponsor_person_id
                    && m.state == "active"
                    && m.role != viewer
            })
        });
    }

    pub(super) fn active_agents_for_sponsor(&self, sponsor: Uuid) -> Vec<&member::Model> {
        self.members
            .iter()
            .filter(|m| m.account_id == sponsor && m.agent_id.is_some() && m.state == "active")
            .collect()
    }

    pub(super) async fn people_with_former(
        &self,
        tx: &DatabaseTransaction,
        tenant: &str,
        ids: &[String],
    ) -> Result<HashMap<String, (String, bool)>, GoalError> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            if let Some(entry) = self.people.get(id) {
                out.insert(id.clone(), entry.clone());
            } else {
                missing.push(id.clone());
            }
        }
        if !missing.is_empty() {
            out.extend(people_with_former(tx, tenant, &missing).await?);
        }
        Ok(out)
    }

    pub(super) async fn people_names(
        &self,
        tx: &DatabaseTransaction,
        tenant: &str,
        ids: &[String],
    ) -> Result<HashMap<String, String>, GoalError> {
        Ok(self
            .people_with_former(tx, tenant, ids)
            .await?
            .into_iter()
            .map(|(id, (name, _))| (id, name))
            .collect())
    }

    pub(super) fn latest_pursuit_row(&self) -> Option<&space_goal_pursuit::Model> {
        self.pursuits
            .iter()
            .max_by_key(|p| (p.ended_at.is_none(), p.ended_at, p.started_at, p.id))
    }

    pub(super) fn latest_two_pursuit_rows(&self) -> Vec<space_goal_pursuit::Model> {
        let mut rows = self.pursuits.clone();
        rows.sort_by(|a, b| {
            (b.ended_at.is_none(), b.started_at, b.id).cmp(&(
                a.ended_at.is_none(),
                a.started_at,
                a.id,
            ))
        });
        rows.truncate(2);
        rows
    }

    pub(super) fn latest_pursuit_at(&self, at: DateTime<Utc>) -> Option<space_goal_pursuit::Model> {
        self.pursuits
            .iter()
            .filter(|p| p.started_at <= at)
            .cloned()
            .map(|mut p| {
                p.ended_at = p.ended_at.filter(|end| *end <= at);
                p
            })
            .max_by_key(|p| (p.ended_at.is_none(), p.ended_at, p.started_at, p.id))
    }

    pub(super) async fn latest_achievement_with_names(
        &self,
        tx: &DatabaseTransaction,
        tenant: &str,
        names: &mut HashMap<String, (String, bool)>,
    ) -> Result<Option<&space_person_request::Model>, GoalError> {
        let Some(req) = self
            .raw_requests
            .iter()
            .filter(|r| {
                r.goal_id == Some(self.goal_id)
                    && r.kind == "achievement"
                    && matches!(r.status.as_str(), "pending" | "resolved")
            })
            .max_by_key(|r| (r.created_at, r.id))
        else {
            return Ok(None);
        };
        let ids: Vec<_> = [req.decided_by, req.waits_on]
            .into_iter()
            .flatten()
            .map(|id| id.to_string())
            .collect();
        names.extend(self.people_with_former(tx, tenant, &ids).await?);
        Ok(Some(req))
    }

    pub(super) fn gate_approvals_to_stale(&self) -> Vec<space_person_request::Model> {
        let held_not_me: HashSet<Uuid> = self
            .holds
            .iter()
            .filter(|h| h.kind == "not_me" && h.state == "held")
            .map(|h| h.request_id)
            .collect();
        let mut rows: Vec<_> = self
            .raw_requests
            .iter()
            .filter(|r| {
                r.goal_id == Some(self.goal_id)
                    && r.kind == "approval"
                    && r.gate.is_some()
                    && (r.status == "pending" || held_not_me.contains(&r.id))
            })
            .filter_map(|r| {
                self.effective_requests
                    .iter()
                    .find(|eff| eff.id == r.id)
                    .cloned()
            })
            .collect();
        rows.sort_by_key(|r| r.id);
        rows
    }

    pub(super) fn approved_gate_approvals(&self) -> Vec<space_person_request::Model> {
        let mut rows: Vec<_> = self
            .raw_requests
            .iter()
            .filter(|r| {
                r.goal_id == Some(self.goal_id)
                    && r.kind == "approval"
                    && r.gate.is_some()
                    && r.status == "resolved"
                    && r.resolution_decision.as_deref() == Some("approve_request")
            })
            .cloned()
            .collect();
        rows.sort_by_key(|a| Reverse((a.decided_at, a.id)));
        rows
    }

    pub(super) fn proposal_requests(&self) -> Vec<space_person_request::Model> {
        let mut rows: Vec<_> = self
            .raw_requests
            .iter()
            .filter(|r| {
                r.goal_id == Some(self.goal_id)
                    && matches!(r.kind.as_str(), "goal_proposal" | "goal_change")
            })
            .cloned()
            .collect();
        rows.sort_by_key(|a| Reverse((a.created_at, a.id)));
        rows
    }

    pub(super) fn effective_matching(
        &self,
        rows: &[space_person_request::Model],
    ) -> Vec<space_person_request::Model> {
        let by_id: HashMap<Uuid, &space_person_request::Model> =
            self.effective_requests.iter().map(|r| (r.id, r)).collect();
        rows.iter()
            .map(|r| by_id.get(&r.id).copied().unwrap_or(r).clone())
            .collect()
    }

    pub(super) fn latest_plan(&self) -> Option<&space_goal_plan::Model> {
        self.plans.iter().max_by_key(|p| p.number)
    }

    pub(super) fn plan_at_number(&self, number: i64) -> Option<&space_goal_plan::Model> {
        self.plans.iter().find(|p| p.number == number)
    }
}

fn caller_error(error: anyhow::Error) -> GoalError {
    error
        .downcast::<CallerError>()
        .map_or_else(GoalError::Internal, GoalError::Caller)
}

fn collect_agent_ids(
    (members, pursuits, findings): (
        &[member::Model],
        &[space_goal_pursuit::Model],
        &[space_goal_finding::Model],
    ),
    (spend_reports, plans, tasks): (
        &[space_goal_spend_report::Model],
        &[space_goal_plan::Model],
        &[space_task::Model],
    ),
    (requests, updates): (&[space_person_request::Model], &[space_goal_update::Model]),
) -> Vec<Uuid> {
    let ids: Vec<_> = members
        .iter()
        .filter_map(|m| m.agent_id)
        .chain(pursuits.iter().map(|p| p.agent_id))
        .chain(
            findings
                .iter()
                .flat_map(|f| f.agent_id.into_iter().chain(f.evidence_agent_id)),
        )
        .chain(spend_reports.iter().map(|r| r.agent_id))
        .chain(plans.iter().map(|p| p.agent_id))
        .chain(tasks.iter().filter_map(|t| t.planner_agent_id))
        .chain(requests.iter().filter_map(|r| r.requester_agent_id))
        .chain(updates.iter().map(|u| u.agent_id))
        .collect();
    unique_uuids(&ids)
}

fn collect_person_ids(
    (goal, members, terms, term_checks): (
        &space_goal::Model,
        &[member::Model],
        &[space_goal_terms::Model],
        &[space_goal_term_check::Model],
    ),
    (findings, pursuits, updates): (
        &[space_goal_finding::Model],
        &[space_goal_pursuit::Model],
        &[space_goal_update::Model],
    ),
    (spend_reports, raw_requests, effective_requests): (
        &[space_goal_spend_report::Model],
        &[space_person_request::Model],
        &[space_person_request::Model],
    ),
) -> Vec<String> {
    let mut ids: BTreeSet<String> = name_ids((from_ref(goal), findings.iter()), terms, term_checks)
        .into_iter()
        .collect();
    ids.extend(members.iter().map(|m| m.account_id.to_string()));
    ids.extend(pursuits.iter().map(|p| p.sponsor_person_id.to_string()));
    ids.extend(updates.iter().map(|u| u.sponsor_person_id.to_string()));
    ids.extend(
        spend_reports
            .iter()
            .map(|r| r.sponsor_person_id.to_string()),
    );
    for r in raw_requests.iter().chain(effective_requests) {
        ids.insert(r.requested_by.to_string());
        ids.extend(r.waits_on.map(|id| id.to_string()));
        ids.extend(r.decided_by.map(|id| id.to_string()));
        ids.extend(
            r.values
                .as_ref()
                .and_then(|v| v["previous_owner"].as_str())
                .and_then(stored_id)
                .map(|id| id.to_string()),
        );
    }
    ids.into_iter().collect()
}
