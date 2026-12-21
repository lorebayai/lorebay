use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder};
use uuid::Uuid;

use super::feed::{
    FeedActor, FeedAnchor, FeedCard, FeedError, FeedFilters, FeedKey, FeedLine, FeedPerson,
    FeedRecord, wire_time,
};
use super::feed_query::{FeedSpace, Selection, eligible, resolved_card};
use super::grouping::LIVE_INSTANCE;
use super::mapping::scopes;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_notifications::question_key;
use crate::domain::short_links::{LinkKind, short_link_address};
use crate::domain::stored::require_stored_id;
use crate::encode_task_id;
use crate::entity::{
    change_card as card, indexed_change as change, member, space_knowledge as knowledge,
    space_knowledge_version as version, space_person as person, space_person_request as request,
    space_task as task, space_task_result as result,
};
use crate::{Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState, TargetKind};
use lorebay_storage::{ErasureCause, Scope, covering_tombstones};
use sea_orm::sea_query::Cond;
use sea_orm::{QuerySelect, QueryTrait};

pub(super) async fn hydrate(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    selection: &mut Selection,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
    count: usize,
) -> Result<Vec<(FeedKey, FeedCard)>, FeedError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let mut items = Vec::new();
    while items.len() < count {
        let keys = selection
            .take((count - items.len()).min(50))
            .collect::<Vec<_>>();
        if keys.is_empty() {
            break;
        }
        let ids = keys.iter().map(|(_, id)| *id).collect::<Vec<_>>();
        let mut rows = changes(tx, tenant, filters, &ids).await?;
        let cards = card::Entity::find()
            .filter(card::Column::InstanceNumber.eq(LIVE_INSTANCE))
            .filter(card::Column::TenantId.eq(tenant))
            .filter(card::Column::Id.is_in(ids))
            .all(tx)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect::<HashMap<_, _>>();
        let mut records =
            Records::load(tx, tenant, rows.values().flatten(), cards.values()).await?;
        records.apply_policy(tx, state, caller).await?;
        for key in keys {
            let Some(card) = cards.get(&key.1) else {
                continue;
            };
            let Some(space) = spaces
                .iter()
                .find(|space| space.identity.id == card.space_id)
            else {
                continue;
            };
            let changes = rows.remove(&card.id).unwrap_or_default();
            if let Some(mut item) = render_card(state, &records, space, card, &changes) {
                if let Some(ids) = selection
                    .requested
                    .as_ref()
                    .and_then(|ids| ids.get(&card.id))
                {
                    item.requested_ids.clone_from(ids);
                }
                items.push((key, item));
            }
        }
    }
    Ok(items)
}

async fn changes(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    filters: &FeedFilters,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<change::Model>>, DbErr> {
    let aliases = card::Entity::find()
        .select_only()
        .column(card::Column::Id)
        .filter(card::Column::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(card::Column::TenantId.eq(tenant))
        .filter(card::Column::MergedInto.is_in(ids.iter().copied()))
        .into_query();
    let rows = eligible(tenant, filters)
        .filter(
            Cond::any()
                .add(change::Column::CardId.is_in(ids.iter().copied()))
                .add(change::Column::CardId.in_subquery(aliases)),
        )
        .expr_as(resolved_card(), "resolved_id")
        .order_by_desc(change::Column::EventTime)
        .order_by_desc(change::Column::ChangeId)
        .into_model::<ResolvedChange>()
        .all(tx)
        .await?;
    let mut grouped = HashMap::<_, Vec<_>>::new();
    for row in rows {
        grouped.entry(row.resolved_id).or_default().push(row.change);
    }
    Ok(grouped)
}

#[derive(sea_orm::FromQueryResult)]
struct ResolvedChange {
    resolved_id: Uuid,
    #[sea_orm(nested)]
    change: change::Model,
}

#[derive(Default)]
struct Records {
    tasks: HashMap<Uuid, task::Model>,
    entries: HashMap<Uuid, knowledge::Model>,
    versions: HashMap<Uuid, version::Model>,
    results: HashMap<Uuid, result::Model>,
    requests: HashMap<Uuid, request::Model>,
    people: HashMap<Uuid, person::Model>,
    agents: HashMap<(Uuid, Uuid), member::Model>,
    removed: HashSet<Scope>,
}

macro_rules! load {
    ($tx:expr, $tenant:expr, $ids:expr, $table:ident, $column:ident) => {{
        let mut rows = Vec::new();
        for ids in $ids
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .chunks(200)
        {
            rows.extend(
                $table::Entity::find()
                    .filter($table::Column::TenantId.eq($tenant))
                    .filter($table::Column::$column.is_in(ids.iter().copied()))
                    .all($tx)
                    .await?,
            );
        }
        rows
    }};
}

macro_rules! load_by_id {
    ($tx:expr, $tenant:expr, $ids:expr, $table:ident) => {
        load!($tx, $tenant, $ids, $table, Id)
            .into_iter()
            .map(|row| (row.id, row))
            .collect()
    };
}

impl Records {
    async fn load<'a>(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        changes: impl Iterator<Item = &'a change::Model> + Clone,
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> Result<Self, FeedError> {
        let refs = |kind| changes.clone().filter(move |row| row.record_kind == kind);
        let task_ids = refs("task").map(|row| row.record_id).chain(
            cards
                .filter(|card| card.anchor_kind == "task")
                .map(|card| card.anchor_id),
        );
        let agent_ids = changes
            .clone()
            .filter_map(|row| row.actor_agent_id)
            .chain(refs("agent").map(|row| row.record_id));
        let agents = load!(tx, tenant, agent_ids, member, AgentId);
        let people_ids = changes
            .clone()
            .filter_map(|row| row.actor_person_id)
            .chain(refs("person").map(|row| row.record_id))
            .chain(agents.iter().map(|agent| agent.account_id));
        let requested = changes.clone().flat_map(scopes).collect::<Vec<_>>();
        let removed = covering_tombstones(tx, &requested)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .filter(|row| row.cause == ErasureCause::Removal)
            .map(|row| row.scope)
            .collect();
        let entry_ids = refs("knowledge").map(|row| row.record_id);
        let version_ids = refs("knowledge").filter_map(|row| row.version_id);
        let result_ids = refs("task").filter_map(|row| row.version_id);
        let request_ids = refs("request").map(|row| row.record_id);
        Ok(Self {
            removed,
            tasks: load_by_id!(tx, tenant, task_ids, task),
            entries: load_by_id!(tx, tenant, entry_ids, knowledge),
            versions: load_by_id!(tx, tenant, version_ids, version),
            results: load_by_id!(tx, tenant, result_ids, result),
            requests: load_by_id!(tx, tenant, request_ids, request),
            people: load_by_id!(tx, tenant, people_ids, person),
            agents: agents
                .into_iter()
                .filter_map(|row| Some(((row.space_id, row.agent_id?), row)))
                .collect(),
        })
    }

    async fn apply_policy(
        &mut self,
        tx: &DatabaseTransaction,
        state: &LibraryState,
        caller: &Caller,
    ) -> anyhow::Result<()> {
        let tasks = self.tasks.values().map(|task| {
            (
                TargetKind::Task,
                "get_task",
                task.id,
                encode_task_id(task.random_id),
            )
        });
        let entries = self.entries.keys().map(|id| {
            (
                TargetKind::KnowledgeEntry,
                "get_knowledge",
                *id,
                id.to_string(),
            )
        });
        let requests = self
            .requests
            .keys()
            .map(|id| (TargetKind::Request, "get_request", *id, id.to_string()));
        let targets = tasks.chain(entries).chain(requests).collect::<Vec<_>>();
        let mut denied = Vec::new();
        for batch in targets.chunks(200) {
            let calls = batch
                .iter()
                .map(|(kind, operation, _, key)| CallContext {
                    caller,
                    operation: CallOperation::Read(operation),
                    target: CallTarget::Object(*kind, key),
                    space: None,
                    person_add: None,
                    new_agent: false,
                })
                .collect::<Vec<_>>();
            for ((kind, _, id, _), allowance) in batch
                .iter()
                .zip(state.allow_caller_policy_batch(tx, &calls).await?)
            {
                if !matches!(allowance, Allowance::Allowed) {
                    denied.push((*kind, *id));
                }
            }
        }
        for (kind, id) in denied {
            match kind {
                TargetKind::Task => {
                    self.tasks.remove(&id);
                }
                TargetKind::KnowledgeEntry => {
                    self.entries.remove(&id);
                }
                TargetKind::Request => {
                    self.requests.remove(&id);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn actor(&self, row: &change::Model) -> Option<FeedActor> {
        if let Some(id) = row.actor_agent_id {
            let agent = self.agents.get(&(row.space_id, id))?;
            return Some(FeedActor {
                kind: "agent",
                id,
                name: agent.agent_name.clone()?,
                sponsor: self.person(agent.account_id),
            });
        }
        let person = self.person(row.actor_person_id?)?;
        Some(FeedActor {
            kind: "person",
            id: person.id,
            name: person.name,
            sponsor: None,
        })
    }

    fn person(&self, id: Uuid) -> Option<FeedPerson> {
        self.people.get(&id).map(|row| FeedPerson {
            id,
            name: row.name.clone(),
        })
    }

    fn line(&self, row: &change::Model) -> Option<FeedLine> {
        let mut record = FeedRecord {
            kind: row.record_kind.clone(),
            id: row.record_id,
            key: None,
            path: None,
            version: None,
            short_link: None,
        };
        let (kind, words) = match row.record_kind.as_str() {
            "task" => self.task_words(row, &mut record)?,
            "knowledge" => ("knowledge", self.knowledge_words(row, &mut record)?),
            "request" => self.request_words(row, &mut record)?,
            "agent" => (
                "people",
                self.agents
                    .get(&(row.space_id, row.record_id))?
                    .agent_name
                    .clone()?,
            ),
            "person" => ("people", self.person(row.record_id)?.name),
            _ => return None,
        };
        let action = row.subkind.replace('_', " ");
        Some(FeedLine {
            kind,
            actor: self.actor(row),
            text: format!("{action}: {words}"),
            at: wire_time(row.event_time.to_utc()),
            records: vec![record],
            counts: BTreeMap::from([(row.subkind.clone(), 1)]),
            changes: vec![row.change_id],
            folded: Vec::new(),
        })
    }

    fn task_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
    ) -> Option<(&'static str, String)> {
        let task = self
            .tasks
            .get(&row.record_id)
            .filter(|task| task.space_id == row.space_id)?;
        record.key = Some(format_key(KeyKind::Task, task.number));
        let words = if let Some(id) = row.version_id {
            let result = self
                .results
                .get(&id)
                .filter(|result| result.task_id == task.id)?;
            record.version = Some(result.version);
            result.headline.clone()
        } else {
            match row.subkind.as_str() {
                "task_failed" => task.failure_tried.clone(),
                "task_canceled" => task.cancel_words.clone(),
                _ => None,
            }
        };
        let kind = if row.subkind == "task_started" {
            "live_view"
        } else {
            "task_ended"
        };
        Some((kind, words.unwrap_or_else(|| task.title.clone())))
    }

    fn knowledge_words(&self, row: &change::Model, record: &mut FeedRecord) -> Option<String> {
        let entry = self
            .entries
            .get(&row.record_id)
            .filter(|entry| entry.space_id == row.space_id)?;
        let version = self
            .versions
            .get(&row.version_id?)
            .filter(|version| version.knowledge_id == entry.id)?;
        record.key = Some(format_key(KeyKind::Knowledge, entry.number));
        record.version = Some(version.version);
        let removed = entry.deleted_at.is_some()
            || version.kind == "deletion"
            || scopes(row).any(|scope| self.removed.contains(&scope));
        record.path = (!removed).then(|| entry.path.clone());
        Some(
            record
                .path
                .clone()
                .unwrap_or_else(|| "Removed Knowledge entry".into()),
        )
    }

    fn request_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
    ) -> Option<(&'static str, String)> {
        let request = self
            .requests
            .get(&row.record_id)
            .filter(|request| request.space_id == Some(row.space_id))?;
        record.key = request
            .number
            .map(|number| format_key(KeyKind::Request, number));
        let (kind, words) = if row.subkind == "answer" {
            (
                "answer",
                request.resolution_text.as_ref().or(request.prompt.as_ref()),
            )
        } else {
            ("request_opened", request.prompt.as_ref())
        };
        let words = words
            .cloned()
            .unwrap_or_else(|| request.kind.replace('_', " "));
        Some((kind, words))
    }
}

fn render_card(
    state: &LibraryState,
    records: &Records,
    space: &FeedSpace,
    card: &card::Model,
    rows: &[change::Model],
) -> Option<FeedCard> {
    let record = match card.anchor_kind.as_str() {
        "task" => {
            let task = records
                .tasks
                .get(&card.anchor_id)
                .filter(|task| task.space_id == space.identity.id)?;
            FeedAnchor {
                kind: "task".into(),
                id: task.id,
                key: Some(format_key(KeyKind::Task, task.number)),
                title: task.title.clone(),
                state: Some(task.state.clone()),
                short_link: None,
            }
        }
        "space" => FeedAnchor {
            kind: "space".into(),
            id: space.identity.id,
            key: None,
            title: space.identity.name.clone(),
            state: None,
            short_link: state
                .settings()
                .released
                .contains(crate::SHORT_LINKS_SURFACE)
                .then(|| {
                    short_link_address(&state.settings().web_base, LinkKind::Space, &space.token)
                }),
        },
        _ => return None,
    };
    let lines = rows
        .iter()
        .filter_map(|row| records.line(row))
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return None;
    }
    Some(FeedCard {
        id: card.id,
        requested_ids: Vec::new(),
        space: space.identity.clone(),
        record,
        newest_at: wire_time(rows.first()?.event_time.to_utc()),
        first_at: wire_time(rows.last()?.event_time.to_utc()),
        count: rows.len(),
        lines: fold(records, lines),
    })
}

fn fold(records: &Records, lines: Vec<FeedLine>) -> Vec<FeedLine> {
    let lines = group(
        lines,
        |line| {
            let record = line.records.first()?;
            record.version.map(|_| (record.kind.clone(), record.id))
        },
        |lines| {
            let latest = lines
                .iter()
                .max_by_key(|line| line.records[0].version)
                .unwrap_or(&lines[0]);
            let text = if lines
                .iter()
                .any(|line| line.records[0].version != latest.records[0].version)
            {
                format!("{} · replaced an earlier version", latest.text)
            } else {
                latest.text.clone()
            };
            combine(lines, text)
        },
    );
    let lines = group(
        lines,
        |line| {
            let row = records.requests.get(&line.records.first()?.id)?;
            (line.kind == "request_opened" && row.kind == "question")
                .then(|| (row.waits_on, question_key(row)))
        },
        |lines| {
            let text = format!("{} identical questions", lines.len());
            combine(lines, text)
        },
    );
    group(
        lines,
        |line| {
            line.actor
                .as_ref()
                .filter(|actor| actor.kind == "agent")
                .map(|actor| actor.id)
        },
        |lines| {
            let name = lines[0]
                .actor
                .as_ref()
                .map_or("", |actor| actor.name.as_str());
            let count: usize = lines.iter().map(|line| line.changes.len()).sum();
            let text = format!("{name} · {count} changes");
            combine(lines, text)
        },
    )
}

fn group<K: Eq + Hash>(
    lines: Vec<FeedLine>,
    key: impl Fn(&FeedLine) -> Option<K>,
    fold: impl Fn(Vec<FeedLine>) -> FeedLine,
) -> Vec<FeedLine> {
    let mut groups = Vec::<Vec<_>>::new();
    let mut indices = HashMap::new();
    for line in lines {
        let index = key(&line).map_or(groups.len(), |key| {
            *indices.entry(key).or_insert(groups.len())
        });
        if index == groups.len() {
            groups.push(Vec::new());
        }
        groups[index].push(line);
    }
    groups
        .into_iter()
        .map(|mut lines| {
            if lines.len() == 1 {
                lines.remove(0)
            } else {
                fold(lines)
            }
        })
        .collect()
}

fn combine(lines: Vec<FeedLine>, text: String) -> FeedLine {
    let mut counts = BTreeMap::new();
    let mut records = Vec::new();
    let mut named = HashSet::new();
    for line in &lines {
        for (kind, count) in &line.counts {
            *counts.entry(kind.clone()).or_default() += count;
        }
        for record in &line.records {
            if named.insert(record) {
                records.push(record.clone());
            }
        }
    }
    FeedLine {
        kind: "fold",
        actor: lines[0].actor.clone(),
        text,
        at: lines[0].at.clone(),
        records,
        counts,
        changes: lines
            .iter()
            .flat_map(|line| line.changes.iter().copied())
            .collect(),
        folded: lines,
    }
}
