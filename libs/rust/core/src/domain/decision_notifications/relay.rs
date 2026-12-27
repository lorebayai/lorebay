use super::*;

use super::super::agent_names::agent_names_by_space;
use super::super::knowledge::display_name_or_derived;
use super::super::live::{ReadRecord, allowed_records};
use super::super::request_decide::option_label;
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal, space_request_relay as relay,
    space_task_result as result, space_task_verdict as verdict,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RelayTargets {
    requests: HashMap<Uuid, request::Model>,
    denied_requests: HashSet<Uuid>,
    proposals: HashMap<Uuid, proposal::Model>,
    entries: HashMap<Uuid, entry::Model>,
    tasks: HashMap<Uuid, Uuid>,
    names: ReadTargets,
    erased: HashSet<Uuid>,
}

pub(super) async fn read_relays(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    web_base: &Url,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, DecisionNotificationRead>> {
    let mut reads = HashMap::new();
    for chunk in ids.chunks(READ_BATCH) {
        reads.extend(read_relay_batch(tx, caller, policy, web_base, chunk).await?);
    }
    Ok(reads)
}

async fn read_relay_batch(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    web_base: &Url,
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
    let spaces: Vec<_> = rows.iter().map(|row| row.space_id).collect();
    let roles = readable_space_roles(tx, caller, &spaces).await?;
    let places = inbox_spaces(tx, tenant, person, Some(&spaces)).await?;
    let scopes: Vec<_> = spaces
        .iter()
        .map(|id| Scope::builder().kind(Space).id(*id).build())
        .collect();
    let erased = tombstoned_ids(tx, &scopes).await?;
    rows.retain(|row| {
        roles.contains_key(&row.space_id)
            && places.contains_key(&row.space_id)
            && !erased.contains(&row.space_id)
    });
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let targets = relay_targets(tx, (tenant, caller, policy), &rows).await?;
    rows.retain(|row| {
        row.request_id
            .is_none_or(|id| !targets.denied_requests.contains(&id))
    });
    let agents = relay_agent_names(tx, &caller.tenant_id, &rows).await?;
    let rows: HashMap<_, _> = rows.into_iter().map(|row| (row.id, row)).collect();
    Ok(events
        .into_iter()
        .filter_map(|(event, decision)| {
            let row = rows.get(&decision)?;
            let read = relay_read(
                row,
                &targets,
                &places,
                &agents,
                (&caller.tenant_id, web_base),
            );
            Some((event, read))
        })
        .collect())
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

async fn relay_targets(
    tx: &DatabaseTransaction,
    (tenant, caller, policy): (Uuid, &Caller, &dyn CallerPolicy),
    rows: &[relay::Model],
) -> Result<RelayTargets> {
    let request_ids: Vec<_> = rows.iter().filter_map(|row| row.request_id).collect();
    let requests = request::Entity::find()
        .filter(request::Column::TenantId.eq(tenant))
        .filter(request::Column::Id.is_in(request_ids))
        .all(tx)
        .await?;
    let allowed = request_access(tx, caller, policy, &requests).await?;
    let denied_requests = requests
        .iter()
        .map(|row| row.id)
        .filter(|id| !allowed.contains(id))
        .collect();
    let (proposals, entries) = relay_knowledge(tx, tenant, rows).await?;
    let tasks = verdict_tasks(tx, tenant, rows).await?;
    let mut task_ids: Vec<_> = requests.iter().filter_map(|row| row.from_task_id).collect();
    task_ids.extend(tasks.values());
    let goal_ids: Vec<_> = requests.iter().filter_map(|row| row.goal_id).collect();
    let (task_names, goal_names) = target_names(
        tx,
        (policy, caller),
        load_tasks(tx, tenant, &task_ids).await?,
        load_goals(tx, tenant, &goal_ids).await?,
    )
    .await?;
    let scope_ids = requests
        .iter()
        .map(|row| row.id)
        .chain(proposals.iter().map(|row| row.id))
        .chain(entries.iter().map(|row| row.id))
        .chain(task_ids)
        .chain(goal_ids);
    let scopes: Vec<_> = scope_ids
        .map(|id| Scope::builder().kind(Record).id(id).build())
        .collect();
    let mut erased = tombstoned_ids(tx, &scopes).await?;
    erased.extend(unreadable_entries(tx, (policy, caller), &entries).await?);
    let namespace = namespace_slugs_in(tx, &[tenant])
        .await?
        .remove(&tenant)
        .unwrap_or_default();
    Ok(RelayTargets {
        requests: requests.into_iter().map(|row| (row.id, row)).collect(),
        denied_requests,
        proposals: proposals.into_iter().map(|row| (row.id, row)).collect(),
        entries: entries.into_iter().map(|row| (row.id, row)).collect(),
        tasks,
        names: ReadTargets {
            tasks: task_names,
            goals: goal_names,
            people: HashMap::new(),
            tenant_name: None,
            namespace,
        },
        erased,
    })
}

async fn relay_agent_names(
    tx: &DatabaseTransaction,
    tenant: &str,
    rows: &[relay::Model],
) -> Result<HashMap<(Uuid, Uuid), String>> {
    let ids: Vec<_> = rows.iter().map(|row| row.agent_id).collect();
    let erased = erased_people_ids(tx, &ids).await?;
    let spaces: Vec<_> = rows.iter().map(|row| row.space_id).collect();
    let mut names = agent_names_by_space(tx, tenant, &spaces, None).await?;
    names.retain(|(_, agent), _| !erased.contains(agent));
    Ok(names)
}

fn relay_read(
    row: &relay::Model,
    targets: &RelayTargets,
    places: &HashMap<Uuid, InboxSpace>,
    agents: &HashMap<(Uuid, Uuid), String>,
    (tenant, web_base): (&str, &Url),
) -> DecisionNotificationRead {
    let request = row.request_id.and_then(|id| targets.requests.get(&id));
    let (key, title) = relay_target(row, targets, request);
    let mut names = BTreeMap::new();
    if let Some(place) = places.get(&row.space_id) {
        names.insert(row.space_id, place.name.clone());
    }
    if let Some(name) = agents.get(&(row.space_id, row.agent_id)) {
        names.insert(row.agent_id, name.clone());
    }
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
        words: Some(row.quote.clone()),
        space_id: Some(row.space_id),
        decided_at: Some(row.created_at.to_utc()),
        link,
        agent_id: Some(row.agent_id),
        vendor_name: Some(row.vendor_name.clone()),
        option_label: request
            .and_then(|request| option_label(request, &row.mapped_option_id?.to_string())),
        voided: row.voided_at.is_some(),
    }
}

fn relay_target(
    row: &relay::Model,
    targets: &RelayTargets,
    request: Option<&request::Model>,
) -> (Option<String>, Option<String>) {
    if let Some(proposal) = row.proposal_id.and_then(|id| targets.proposals.get(&id)) {
        let entry = targets.entries.get(&proposal.knowledge_id);
        let key = entry.map(|entry| format_key(KeyKind::Knowledge, entry.number));
        let title = entry
            .filter(|entry| {
                !targets.erased.contains(&entry.id) && !targets.erased.contains(&proposal.id)
            })
            .map(|entry| {
                display_name_or_derived(
                    &entry.path,
                    entry.display_name.as_deref(),
                    entry.derived_display_name.as_deref(),
                )
            });
        return (key, title);
    }
    if let Some(task) = targets.tasks.get(&row.id) {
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
    let (key, title) = resolve_target(request, &targets.names);
    let erased = [Some(request.id), request.goal_id, request.from_task_id]
        .into_iter()
        .flatten()
        .any(|id| targets.erased.contains(&id));
    (key, title.filter(|_| !erased))
}

async fn verdict_tasks(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &[relay::Model],
) -> Result<HashMap<Uuid, Uuid>> {
    let verdict_ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let verdicts = verdict::Entity::find()
        .filter(verdict::Column::TenantId.eq(tenant))
        .filter(verdict::Column::Id.is_in(verdict_ids))
        .all(tx)
        .await?;
    let result_ids: Vec<_> = verdicts.iter().map(|row| row.task_result_id).collect();
    let results: HashMap<_, _> = result::Entity::find()
        .filter(result::Column::TenantId.eq(tenant))
        .filter(result::Column::Id.is_in(result_ids))
        .all(tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row.task_id))
        .collect();
    Ok(verdicts
        .iter()
        .filter_map(|row| Some((row.id, *results.get(&row.task_result_id)?)))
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
) -> Result<(Vec<proposal::Model>, Vec<entry::Model>)> {
    let proposal_ids: Vec<_> = rows.iter().filter_map(|row| row.proposal_id).collect();
    let proposals = proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(tenant))
        .filter(proposal::Column::Id.is_in(proposal_ids))
        .all(tx)
        .await?;
    let entry_ids: Vec<_> = proposals.iter().map(|row| row.knowledge_id).collect();
    let entries = entry::Entity::find()
        .filter(entry::Column::TenantId.eq(tenant))
        .filter(entry::Column::Id.is_in(entry_ids))
        .all(tx)
        .await?;
    Ok((proposals, entries))
}
