use super::*;
use crate::{DecisionTarget, NotMe, NotMeRead, read_not_me_states};

use super::super::agent_names::agent_names_by_space;
use super::super::goals::check_counts;
use super::super::knowledge::display_name_or_derived;
use super::super::live::{ReadRecord, allowed_records};
use super::super::request_decide::{live_database_now, option_label};
use crate::entity::{
    space_knowledge as entry, space_knowledge_mark as mark, space_knowledge_proposal as proposal,
    space_request_relay as relay, space_task_result as result, space_task_verdict as verdict,
};

const OFFER_GOAL: &str = "offer_goal";

mod list;
pub use list::{
    RelayedDecisionItem, RelayedDecisionTarget, RelayedDecisionsPage, list_relayed_decisions,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RelayTargets {
    requests: HashMap<Uuid, request::Model>,
    proposals: HashMap<Uuid, proposal::Model>,
    entries: HashMap<Uuid, entry::Model>,
    marks: HashMap<Uuid, mark::Model>,
    results: HashMap<Uuid, result::Model>,
    tasks: HashMap<Uuid, space_task::Model>,
    goals: HashMap<Uuid, space_goal::Model>,
    /// Passed and total checks of each offered goal.
    checks: HashMap<Uuid, (usize, usize)>,
    names: ReadTargets,
    erased: HashSet<Uuid>,
}

pub(super) async fn read_relays(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    (web_base, settings): (&Url, &LibrarySettings),
    ids: &[Uuid],
) -> Result<HashMap<Uuid, DecisionNotificationRead>> {
    let mut reads = HashMap::new();
    for chunk in ids.chunks(READ_BATCH) {
        reads.extend(read_relay_batch(tx, caller, policy, (web_base, settings), chunk).await?);
    }
    Ok(reads)
}

pub(super) async fn relay_not_me(
    tx: &DatabaseTransaction,
    (tenant, person): (Uuid, Uuid),
    rows: &[relay::Model],
    settings: &LibrarySettings,
    results: Option<&HashMap<Uuid, result::Model>>,
) -> Result<HashMap<Uuid, NotMe>> {
    let loaded;
    let results = match results {
        Some(results) => results,
        None => {
            loaded = verdict_results(tx, tenant, rows).await?;
            &loaded
        }
    };
    let targets: HashMap<_, _> = rows
        .iter()
        .filter_map(|row| {
            let target = match row.operation.as_str() {
                "approve_knowledge" => DecisionTarget::Knowledge {
                    entry_id: row.knowledge_id?,
                    version: row.version?,
                },
                "up_to_date_knowledge" => DecisionTarget::KnowledgeMark { mark_id: row.id },
                _ if row.request_id.is_none() => DecisionTarget::Task {
                    task_id: results.get(&row.id)?.task_id,
                    decision_id: row.id,
                },
                _ => DecisionTarget::Request {
                    request_id: row.request_id?,
                    decision_id: row.id,
                },
            };
            Some((row.id, target))
        })
        .collect();
    let states = Box::pin(read_not_me_states(
        tx,
        tenant,
        person,
        &targets.values().copied().collect::<Vec<_>>(),
        settings,
    ))
    .await?;
    Ok(targets
        .into_iter()
        .filter_map(|(id, target)| match states.get(&target) {
            Some(NotMeRead::State(state)) => Some((id, (**state).clone())),
            _ => None,
        })
        .collect())
}

async fn read_relay_batch(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    (web_base, settings): (&Url, &LibrarySettings),
    ids: &[Uuid],
) -> Result<HashMap<Uuid, DecisionNotificationRead>> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let events = relay_events(tx, tenant, person, ids).await?;
    if events.is_empty() {
        return Ok(HashMap::new());
    }
    let mut rows = relay::Entity::find()
        .filter(relay::Column::TenantId.eq(tenant))
        .filter(relay::Column::PersonId.eq(person))
        .filter(relay::Column::Id.is_in(events.values().copied()))
        .all(tx)
        .await?;
    let spaces = unique_ids(&rows.iter().map(|row| row.space_id).collect::<Vec<_>>());
    let places = relay_spaces(tx, caller, (tenant, person), Some(&spaces)).await?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let mut targets =
        read_relay_targets(tx, (caller, policy), (tenant, person), &places, &mut rows).await?;
    targets.load_names(tx, tenant, &rows).await?;
    let owner = (tenant, person);
    let not_me = relay_not_me(tx, owner, &rows, settings, Some(&targets.results)).await?;
    let agents = relay_agent_names(tx, &caller.tenant_id, &rows, &targets.requests).await?;
    let rows: HashMap<_, _> = rows.into_iter().map(|row| (row.id, row)).collect();
    Ok(events
        .into_iter()
        .filter_map(|(event, decision)| {
            let row = rows.get(&decision)?;
            let read = relay_read(
                (row, not_me.get(&decision)),
                &targets,
                &places,
                &agents,
                (&caller.tenant_id, web_base, &settings.catalogs),
            );
            Some((event, read))
        })
        .collect())
}

async fn relay_spaces(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant, person): (Uuid, Uuid),
    spaces: Option<&[Uuid]>,
) -> Result<HashMap<Uuid, InboxSpace>> {
    let mut places = inbox_spaces(tx, tenant, person, spaces).await?;
    let ids: Vec<_> = places.keys().copied().collect();
    let roles = readable_space_roles(tx, caller, &ids).await?;
    let scopes: Vec<_> = ids
        .iter()
        .map(|id| Scope::builder().kind(Space).id(*id).build())
        .collect();
    let erased = tombstoned_ids(tx, &scopes).await?;
    places.retain(|id, _| roles.contains_key(id) && !erased.contains(id));
    Ok(places)
}

async fn relay_events(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    person: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(READ_BATCH) {
        let rows = event::Entity::find()
            .filter(event::Column::TenantId.eq(tenant))
            .filter(event::Column::Id.is_in(chunk.iter().copied()))
            .filter(event::Column::SchemaVersion.eq(1))
            .all(tx)
            .await?;
        for row in rows {
            let recorded = row
                .metadata
                .get("recorded_for")
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse::<Uuid>().ok());
            if recorded == Some(person)
                && let Some(decision) = row
                    .metadata
                    .get("decision")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.parse().ok())
            {
                out.insert(row.id, decision);
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RelayErasedTargets<'a> {
    requests: &'a [request::Model],
    proposals: &'a [proposal::Model],
    entries: &'a [entry::Model],
    task_ids: &'a [Uuid],
    goal_ids: &'a [Uuid],
}

async fn read_relay_targets(
    tx: &DatabaseTransaction,
    (caller, policy): (&Caller, &dyn CallerPolicy),
    (tenant, person): (Uuid, Uuid),
    places: &HashMap<Uuid, InboxSpace>,
    rows: &mut Vec<relay::Model>,
) -> Result<RelayTargets> {
    rows.retain(|row| {
        row.tenant_id == tenant && row.person_id == person && places.contains_key(&row.space_id)
    });
    let request_ids: BTreeSet<_> = rows.iter().filter_map(|row| row.request_id).collect();
    let mut requests = request::Entity::find()
        .filter(request::Column::TenantId.eq(tenant))
        .filter(request::Column::Id.is_in(request_ids))
        .all(tx)
        .await?;
    let allowed = request_access(tx, caller, policy, &requests).await?;
    requests.retain(|row| allowed.contains(&row.id));
    let (proposals, entries, marks) = relay_knowledge(tx, tenant, rows).await?;
    let results = verdict_results(tx, tenant, rows).await?;
    let mut task_ids: Vec<_> = requests.iter().filter_map(|row| row.from_task_id).collect();
    task_ids.extend(results.values().map(|result| result.task_id));
    let goal_ids: Vec<_> = requests.iter().filter_map(|row| row.goal_id).collect();
    let tasks = load_tasks(tx, tenant, &task_ids).await?;
    let goals = load_goals(tx, tenant, &goal_ids).await?;
    let (task_names, goal_names) =
        target_names(tx, (policy, caller), tasks.clone(), goals.clone()).await?;
    let erased_targets = RelayErasedTargets::builder()
        .requests(requests.as_slice())
        .proposals(proposals.as_slice())
        .entries(entries.as_slice())
        .task_ids(task_ids.as_slice())
        .goal_ids(goal_ids.as_slice())
        .build();
    let erased = relay_erased_ids(tx, (caller, policy), erased_targets).await?;
    let checks = offered_checks(tx, rows, &requests, &goals).await?;
    let targets = RelayTargets {
        requests: requests.into_iter().map(|row| (row.id, row)).collect(),
        proposals: proposals.into_iter().map(|row| (row.id, row)).collect(),
        entries: entries.into_iter().map(|row| (row.id, row)).collect(),
        marks,
        results,
        tasks: tasks.into_iter().map(|row| (row.id, row)).collect(),
        goals: goals.into_iter().map(|row| (row.id, row)).collect(),
        checks,
        names: ReadTargets {
            tasks: task_names,
            goals: goal_names,
            people: HashMap::new(),
            tenant_name: None,
            namespace: String::new(),
        },
        erased,
    };
    rows.retain(|row| targets.allows(row));
    Ok(targets)
}

impl RelayTargets {
    async fn load_names(
        &mut self,
        tx: &DatabaseTransaction,
        tenant: Uuid,
        rows: &[relay::Model],
    ) -> Result<()> {
        self.names.namespace = namespace_slugs_in(tx, &[tenant])
            .await?
            .remove(&tenant)
            .unwrap_or_default();
        let ids: Vec<_> = rows
            .iter()
            .filter_map(|row| self.requests.get(&row.request_id?))
            .map(|request| request.requested_by)
            .chain(rows.iter().map(|row| row.person_id))
            .chain(rows.iter().filter_map(|row| row.voided_by))
            .chain(rows.iter().filter_map(|row| self.offered_to(row)))
            .collect();
        let erased = erased_people_ids(tx, &ids).await?;
        self.names.people = load_people(tx, tenant, &ids, &erased).await?;
        self.names.tenant_name = tenant::Entity::find_by_id(tenant)
            .select_only()
            .column(tenant::Column::Name)
            .into_tuple::<String>()
            .one(tx)
            .await?;
        Ok(())
    }

    /// Who a recorded offer asks; the offer's request stops waiting once they answer.
    fn offered_to(&self, row: &relay::Model) -> Option<Uuid> {
        if row.operation != OFFER_GOAL {
            return None;
        }
        let request = self.requests.get(&row.request_id?)?;
        request
            .waits_on
            .or(request.decided_by.filter(|id| *id != row.person_id))
    }

    fn allows(&self, row: &relay::Model) -> bool {
        let request = row.request_id.and_then(|id| self.requests.get(&id));
        if let Some(id) = row.request_id
            && (self.erased.contains(&id)
                || request.and_then(|request| request.space_id) != Some(row.space_id))
        {
            return false;
        }
        match row.operation.as_str() {
            "up_to_date_knowledge" | "approve_knowledge" | "decline_knowledge" => {
                self.entry(row).is_some()
            }
            "accept_task" | "return_task" | "decline_task" => {
                let task_id = self.results.get(&row.id).map(|result| result.task_id);
                task_id
                    .and_then(|id| self.tasks.get(&id))
                    .is_some_and(|task| task.space_id == row.space_id)
                    && task_id.is_some_and(|id| {
                        !self.erased.contains(&id)
                            && self
                                .names
                                .tasks
                                .get(&id)
                                .is_some_and(|(_, title)| title.is_some())
                    })
            }
            "accept_goal" | "ack_goal" | "answer_goal" | "approve_goal" | "decline_goal"
            | "confirm_goal" | "not_yet_goal" | "offer_goal" => request.is_some_and(|r| {
                r.goal_id.is_none_or(|id| {
                    !self.erased.contains(&id)
                        && !self.erased.contains(&r.id)
                        && r.from_task_id.is_none_or(|t| !self.erased.contains(&t))
                        && self
                            .names
                            .goals
                            .get(&id)
                            .is_some_and(|(_, title)| title.is_some())
                })
            }),
            _ => request.is_some(),
        }
    }

    fn entry(&self, row: &relay::Model) -> Option<(&entry::Model, Option<i64>)> {
        let (entry, version) = if let Some(id) = row.proposal_id {
            let proposal = self.proposals.get(&id).filter(|p| {
                Some(p.request_id) == row.request_id
                    && !self.erased.contains(&id)
                    && row.knowledge_id.is_none_or(|entry| entry == p.knowledge_id)
            })?;
            (proposal.knowledge_id, row.version)
        } else {
            let mark = self
                .marks
                .get(&row.id)
                .filter(|mark| mark.marked_by == row.person_id)?;
            (mark.knowledge_id, Some(mark.version))
        };
        let entry = self
            .entries
            .get(&entry)
            .filter(|entry| entry.space_id == row.space_id && !self.erased.contains(&entry.id))?;
        Some((entry, version))
    }
}

async fn relay_erased_ids(
    tx: &DatabaseTransaction,
    (caller, policy): (&Caller, &dyn CallerPolicy),
    targets: RelayErasedTargets<'_>,
) -> Result<HashSet<Uuid>> {
    let scopes: Vec<_> = targets
        .requests
        .iter()
        .map(|row| row.id)
        .chain(targets.proposals.iter().map(|row| row.id))
        .chain(targets.entries.iter().map(|row| row.id))
        .chain(targets.task_ids.iter().copied())
        .chain(targets.goal_ids.iter().copied())
        .map(|id| Scope::builder().kind(Record).id(id).build())
        .collect();
    let mut erased = tombstoned_ids(tx, &scopes).await?;
    erased.extend(unreadable_entries(tx, (policy, caller), targets.entries).await?);
    Ok(erased)
}

async fn relay_agent_names(
    tx: &DatabaseTransaction,
    tenant: &str,
    rows: &[relay::Model],
    requests: &HashMap<Uuid, request::Model>,
) -> Result<HashMap<(Uuid, Uuid), String>> {
    let ids: Vec<_> = rows
        .iter()
        .map(|row| row.agent_id)
        .chain(requests.values().filter_map(|row| row.requester_agent_id))
        .collect();
    let erased = erased_people_ids(tx, &ids).await?;
    let spaces: Vec<_> = rows.iter().map(|row| row.space_id).collect();
    let mut names = agent_names_by_space(tx, tenant, &spaces, None).await?;
    names.retain(|(_, agent), _| !erased.contains(agent));
    Ok(names)
}

fn relay_read(
    (row, not_me): (&relay::Model, Option<&NotMe>),
    targets: &RelayTargets,
    places: &HashMap<Uuid, InboxSpace>,
    agents: &HashMap<(Uuid, Uuid), String>,
    (tenant, web_base, catalogs): (&str, &Url, &lorebay_messages::Catalogs),
) -> DecisionNotificationRead {
    let request = row.request_id.and_then(|id| targets.requests.get(&id));
    let (key, title) = relay_target(row, targets, request, catalogs);
    let names = relay_names(row, targets, places, agents, request);
    let link = request
        .and_then(|request| {
            decision_link(
                request,
                (&targets.names.namespace, tenant, web_base),
                places,
            )
        })
        .or_else(|| {
            let place = places.get(&row.space_id)?;
            let key = key.as_ref()?;
            let section = if key.starts_with("K-") {
                "knowledge"
            } else {
                "tasks"
            };
            Url::parse(&format!(
                "{}/{section}/{key}",
                space_address(web_base.as_str(), &targets.names.namespace, &place.slug)
            ))
            .ok()
        });
    DecisionNotificationRead {
        names,
        decider_id: Some(row.person_id),
        decision: Some(row.operation.clone()),
        request_kind: request.map_or_else(String::new, |request| request_wire_kind(request).into()),
        target_key: key,
        target_title: title,
        words: if row.channel == "form" && row.mapped_option_id.is_none() {
            request
                .filter(|request| request.decision_id == Some(row.id))
                .and_then(|request| request.resolution_text.clone())
        } else {
            row.quote.clone()
        },
        space_id: Some(row.space_id),
        decided_at: Some(row.created_at.to_utc()),
        link,
        asker_id: request.map(|request| request.requester_agent_id.unwrap_or(request.requested_by)),
        can_not_me: not_me.is_some_and(|state| state.state == "available"),
        agent_id: Some(row.agent_id),
        vendor_name: Some(row.vendor_name.clone()),
        option_label: request.and_then(|request| {
            option_label(request, &row.mapped_option_id?.to_string(), catalogs)
        }),
        voided: row.voided_at.is_some() || not_me.is_some_and(|state| state.state == "voided"),
        voided_by: row
            .voided_by
            .and_then(|id| targets.names.people.get(&id).cloned()),
        decision_id: Some(row.id),
        offered_goal: offered_goal(row, targets, places, request, (web_base, catalogs)),
    }
}

fn offered_goal(
    row: &relay::Model,
    targets: &RelayTargets,
    places: &HashMap<Uuid, InboxSpace>,
    request: Option<&request::Model>,
    (web_base, catalogs): (&Url, &lorebay_messages::Catalogs),
) -> Option<OfferedGoal> {
    if row.operation != OFFER_GOAL {
        return None;
    }
    // An offer that was answered or withdrawn asks nobody any more.
    let offer = request.filter(|request| request.status == "pending")?;
    let goal = offer.goal_id?;
    let (key, _) = relay_target(row, targets, request, catalogs);
    let link = places.get(&row.space_id).zip(key).and_then(|(place, key)| {
        let space = space_address(web_base.as_str(), &targets.names.namespace, &place.slug);
        Url::parse(&format!("{space}/goals/{key}")).ok()
    });
    let (passed, total) = targets.checks.get(&goal).copied().unwrap_or_default();
    Some(
        OfferedGoal::builder()
            .person_id(targets.offered_to(row))
            .link(link)
            .checks_passed(i64::try_from(passed).unwrap_or(i64::MAX))
            .checks_total(i64::try_from(total).unwrap_or(i64::MAX))
            .build(),
    )
}

/// Reads the checks of the goals these rows offered.
async fn offered_checks(
    tx: &DatabaseTransaction,
    rows: &[relay::Model],
    requests: &[request::Model],
    goals: &[space_goal::Model],
) -> Result<HashMap<Uuid, (usize, usize)>> {
    let offered: HashSet<_> = rows
        .iter()
        .filter(|row| row.operation == OFFER_GOAL)
        .filter_map(|row| row.request_id)
        .collect();
    let offered: HashSet<_> = requests
        .iter()
        .filter(|request| offered.contains(&request.id))
        .filter_map(|request| request.goal_id)
        .collect();
    let pairs: Vec<_> = goals
        .iter()
        .filter(|goal| offered.contains(&goal.id))
        .map(|goal| (goal.id, goal.terms_version))
        .collect();
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let now = live_database_now(tx).await?;
    Ok(check_counts(tx, &pairs, now).await?)
}

fn relay_target(
    row: &relay::Model,
    targets: &RelayTargets,
    request: Option<&request::Model>,
    catalogs: &lorebay_messages::Catalogs,
) -> (Option<String>, Option<String>) {
    if let Some((entry, _)) = targets.entry(row) {
        let title = display_name_or_derived(
            &entry.path,
            entry.display_name.as_deref(),
            entry.derived_display_name.as_deref(),
        );
        return (
            Some(format_key(KeyKind::Knowledge, entry.number)),
            Some(title),
        );
    }
    if let Some(task) = targets.results.get(&row.id).map(|result| &result.task_id) {
        return targets
            .names
            .tasks
            .get(task)
            .map(|(number, title)| {
                (
                    Some(format_key(KeyKind::Task, *number)),
                    title.clone().filter(|_| !targets.erased.contains(task)),
                )
            })
            .unwrap_or_default();
    }
    let Some(request) = request else {
        return (None, None);
    };
    let (key, title) = resolve_target(request, &targets.names, catalogs);
    let erased = [Some(request.id), request.goal_id, request.from_task_id]
        .into_iter()
        .flatten()
        .any(|id| targets.erased.contains(&id));
    (key, title.filter(|_| !erased))
}

async fn verdict_results(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &[relay::Model],
) -> Result<HashMap<Uuid, result::Model>> {
    let verdict_ids: Vec<_> = rows
        .iter()
        .filter(|row| {
            matches!(
                row.operation.as_str(),
                "accept_task" | "return_task" | "decline_task"
            )
        })
        .map(|row| row.id)
        .collect();
    if verdict_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let verdicts = verdict::Entity::find()
        .filter(verdict::Column::TenantId.eq(tenant))
        .filter(verdict::Column::Id.is_in(verdict_ids))
        .all(tx)
        .await?;
    let result_ids: BTreeSet<_> = verdicts.iter().map(|row| row.task_result_id).collect();
    let results: HashMap<_, _> = result::Entity::find()
        .filter(result::Column::TenantId.eq(tenant))
        .filter(result::Column::Id.is_in(result_ids))
        .all(tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    Ok(verdicts
        .iter()
        .filter_map(|row| Some((row.id, results.get(&row.task_result_id)?.clone())))
        .collect())
}

async fn unreadable_entries(
    tx: &DatabaseTransaction,
    (policy, caller): (&dyn CallerPolicy, &Caller),
    entries: &[entry::Model],
) -> Result<HashSet<Uuid>> {
    let records: Vec<_> = entries
        .iter()
        .map(|entry| ReadRecord {
            tenant_id: entry.tenant_id,
            space_id: entry.space_id,
            id: entry.id,
            target_id: entry.id.to_string(),
        })
        .collect();
    let readable = allowed_records(
        policy,
        tx,
        caller,
        ("get_knowledge", TargetKind::KnowledgeEntry),
        &records,
    )
    .await?;
    Ok(entries
        .iter()
        .filter(|entry| !readable.contains(&entry.id))
        .map(|entry| entry.id)
        .collect())
}

async fn relay_knowledge(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &[relay::Model],
) -> Result<(
    Vec<proposal::Model>,
    Vec<entry::Model>,
    HashMap<Uuid, mark::Model>,
)> {
    let proposal_ids: BTreeSet<_> = rows.iter().filter_map(|row| row.proposal_id).collect();
    let proposals = proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(tenant))
        .filter(proposal::Column::Id.is_in(proposal_ids))
        .all(tx)
        .await?;
    let mark_ids: Vec<_> = rows
        .iter()
        .filter(|row| row.operation == "up_to_date_knowledge")
        .map(|row| row.id)
        .collect();
    let marks = if mark_ids.is_empty() {
        Vec::new()
    } else {
        mark::Entity::find()
            .filter(mark::Column::TenantId.eq(tenant))
            .filter(mark::Column::Id.is_in(mark_ids))
            .all(tx)
            .await?
    };
    let all_entry_ids: BTreeSet<_> = proposals
        .iter()
        .map(|row| row.knowledge_id)
        .chain(marks.iter().map(|mark| mark.knowledge_id))
        .collect();
    let entries = entry::Entity::find()
        .filter(entry::Column::TenantId.eq(tenant))
        .filter(entry::Column::Id.is_in(all_entry_ids))
        .all(tx)
        .await?;
    Ok((
        proposals,
        entries,
        marks.into_iter().map(|mark| (mark.id, mark)).collect(),
    ))
}

fn relay_names(
    row: &relay::Model,
    targets: &RelayTargets,
    places: &HashMap<Uuid, InboxSpace>,
    agents: &HashMap<(Uuid, Uuid), String>,
    request: Option<&request::Model>,
) -> BTreeMap<Uuid, String> {
    let mut names = BTreeMap::new();
    if let Some(name) = &targets.names.tenant_name {
        names.insert(row.tenant_id, name.clone());
    }
    if let Some(id) = targets.offered_to(row)
        && let Some(name) = targets.names.people.get(&id)
    {
        names.insert(id, name.clone());
    }
    if let Some(place) = places.get(&row.space_id) {
        names.insert(row.space_id, place.name.clone());
    }
    if let Some(name) = agents.get(&(row.space_id, row.agent_id)) {
        names.insert(row.agent_id, name.clone());
    }
    if let Some(request) = request {
        if let Some(agent) = request.requester_agent_id {
            if let Some(name) = agents.get(&(row.space_id, agent)) {
                names.insert(agent, name.clone());
            }
        } else if let Some(name) = targets.names.people.get(&request.requested_by) {
            names.insert(request.requested_by, name.clone());
        }
    }
    names
}
