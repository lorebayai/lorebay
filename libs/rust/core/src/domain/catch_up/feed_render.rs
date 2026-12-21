use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use sea_orm::{ColumnTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use uuid::Uuid;

use super::feed::{
    FeedActor, FeedAnchor, FeedCard, FeedError, FeedFilters, FeedKey, FeedLine, FeedPerson,
    FeedRecord, wire_time,
};
use super::feed_query::{ChangeRef, FeedAccess, FeedSpace, Selection, card_changes, live_cards};
use super::mapping::scopes;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_decide::decision_outcome;
use crate::domain::request_notifications::{QuestionKey, question_key};
use crate::domain::short_links::{LinkKind, short_link_address};
use crate::domain::space_access::read_operation_allowed;
use crate::encode_task_id;
use crate::entity::{
    change_card as card, indexed_change as change, member, space_knowledge as knowledge,
    space_knowledge_version as version, space_person as person, space_person_request as request,
    space_task as task, space_task_result as result, space_task_verdict as verdict,
};
use crate::repository::TaskVerdictRepository;
use crate::{Allowance, CallContext, CallOperation, CallTarget, LibraryState, TargetKind};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::QuerySelect;
use sea_orm::sea_query::{Expr, ExprTrait};

pub(super) async fn hydrate(
    access: &FeedAccess<'_>,
    selection: &mut Selection,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
    count: usize,
) -> Result<Vec<(FeedKey, FeedCard)>, FeedError> {
    let keys = selection.take(count).collect::<Vec<_>>();
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let ids = keys.iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let cards = live_cards(access.tenant)
        .filter(card::Column::Id.is_in(ids.iter().copied()))
        .all(access.tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect::<HashMap<_, _>>();
    let mut changes = changes(access, filters, &ids).await?;
    let refs = changes
        .values()
        .flatten()
        .map(ChangeRef::from)
        .collect::<Vec<_>>();
    let mut records = Records::load(access, spaces, refs.iter(), cards.values()).await?;
    changes
        .values_mut()
        .for_each(|rows| rows.retain(|row| records.readable(&ChangeRef::from(row))));
    records
        .load_words(access, changes.values().flatten(), cards.values())
        .await?;
    let mut items = Vec::new();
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
        let rows = changes.remove(&card.id).unwrap_or_default();
        if let Some(mut item) = render_card(access.state, &records, space, card, &rows) {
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
    Ok(items)
}

async fn changes(
    access: &FeedAccess<'_>,
    filters: &FeedFilters,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<change::Model>>, DbErr> {
    let rows = card_changes(access.tenant, ids, filters)
        .order_by_desc(change::Column::EventTime)
        .order_by_desc(change::Column::ChangeId)
        .into_model::<ResolvedChange>()
        .all(access.tx)
        .await?;
    let mut grouped = HashMap::<_, Vec<_>>::new();
    for row in rows {
        grouped.entry(row.resolved_id).or_default().push(row.change);
    }
    Ok(grouped)
}

impl From<&change::Model> for ChangeRef {
    fn from(row: &change::Model) -> Self {
        Self {
            space_id: row.space_id,
            record_kind: row.record_kind.clone(),
            record_id: row.record_id,
            version_id: row.version_id,
            outermost_id: row.outermost_id,
        }
    }
}

#[derive(sea_orm::FromQueryResult)]
struct ResolvedChange {
    resolved_id: Uuid,
    #[sea_orm(nested)]
    change: change::Model,
}

#[derive(Default)]
pub(super) struct Records {
    tasks: HashMap<Uuid, task::Model>,
    entries: HashMap<Uuid, knowledge::Model>,
    versions: HashMap<Uuid, VersionIdentity>,
    results: HashMap<Uuid, result::Model>,
    requests: HashMap<Uuid, request::Model>,
    people: HashMap<Uuid, person::Model>,
    agents: HashMap<(Uuid, Uuid), member::Model>,
    verdicts: HashMap<Uuid, Vec<verdict::Model>>,
    blocked_history: HashSet<Uuid>,
    removed: HashMap<Scope, ErasureCause>,
}

#[derive(sea_orm::FromQueryResult)]
struct VersionIdentity {
    id: Uuid,
    knowledge_id: Uuid,
    version: i64,
    kind: String,
}

macro_rules! load {
    ($tx:expr, $tenant:expr, $ids:expr, $table:ident, $column:ident $(, $select:expr)?) => {{
        let mut rows = Vec::new();
        for ids in $ids.into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().chunks(200) {
            let query = $table::Entity::find()
                .filter($table::Column::TenantId.eq($tenant))
                .filter($table::Column::$column.is_in(ids.iter().copied()));
            $(let query = ($select)(query);)?
            rows.extend(query.all($tx).await?);
        }
        rows
    }};
}

macro_rules! by_id {
    ($rows:expr) => {
        $rows.into_iter().map(|row| (row.id, row)).collect()
    };
}

impl Records {
    pub async fn load<'a>(
        access: &FeedAccess<'_>,
        spaces: &[FeedSpace],
        changes: impl Iterator<Item = &'a ChangeRef> + Clone,
        cards: impl IntoIterator<Item = &'a card::Model>,
    ) -> Result<Self, FeedError> {
        let FeedAccess { tx, tenant, .. } = *access;
        let refs = |kind| changes.clone().filter(move |row| row.record_kind == kind);
        let ids = |kind| refs(kind).map(|row| row.record_id);
        let task_ids = ids("task")
            .chain(changes.clone().filter_map(|row| row.outermost_id))
            .chain(
                cards
                    .into_iter()
                    .filter(|row| row.anchor_kind == "task")
                    .map(|row| row.anchor_id),
            );
        let version_ids = refs("knowledge").filter_map(|row| row.version_id);
        let result_ids = refs("task").filter_map(|row| row.version_id);
        let mut records = Self {
            tasks: by_id!(load!(tx, tenant, task_ids, task, Id)),
            entries: by_id!(load!(tx, tenant, ids("knowledge"), knowledge, Id)),
            versions: by_id!(load!(
                tx,
                tenant,
                version_ids,
                version,
                Id,
                version_identities
            )),
            results: by_id!(load!(tx, tenant, result_ids, result, Id)),
            requests: by_id!(load!(tx, tenant, ids("request"), request, Id)),
            people: by_id!(load!(tx, tenant, ids("person"), person, Id)),
            agents: load_agents(
                access,
                refs("agent").map(|row| (row.space_id, row.record_id)),
            )
            .await?,
            ..Self::default()
        };
        records.apply_policy(access).await?;
        records
            .check_history(access, spaces, refs("knowledge"))
            .await?;
        Ok(records)
    }

    async fn apply_policy(&mut self, access: &FeedAccess<'_>) -> anyhow::Result<()> {
        let FeedAccess {
            tx, state, caller, ..
        } = *access;
        let tasks = self.tasks.values().map(|task| {
            (
                task.id,
                "get_task",
                TargetKind::Task,
                encode_task_id(task.random_id),
            )
        });
        let entries = self.entries.keys().map(|id| {
            (
                *id,
                "get_knowledge",
                TargetKind::KnowledgeEntry,
                id.to_string(),
            )
        });
        let requests = self
            .requests
            .keys()
            .map(|id| (*id, "get_request", TargetKind::Request, id.to_string()));
        let targets = tasks.chain(entries).chain(requests).collect::<Vec<_>>();
        let mut denied = HashSet::new();
        for batch in targets.chunks(200) {
            let calls = batch
                .iter()
                .map(|(_, op, kind, key)| CallContext {
                    caller,
                    operation: CallOperation::Read(op),
                    target: CallTarget::Object(*kind, key),
                    space: None,
                    person_add: None,
                    new_agent: false,
                })
                .collect::<Vec<_>>();
            let allowances = state.allow_caller_policy_batch(tx, &calls).await?;
            denied.extend(batch.iter().zip(allowances).filter_map(
                |((id, operation, _, _), allowance)| {
                    (!matches!(allowance, Allowance::Allowed)).then_some((*id, *operation))
                },
            ));
        }
        self.tasks
            .retain(|id, _| !denied.contains(&(*id, "get_task")));
        self.entries
            .retain(|id, _| !denied.contains(&(*id, "get_knowledge")));
        self.requests
            .retain(|id, _| !denied.contains(&(*id, "get_request")));
        Ok(())
    }

    async fn check_history<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        spaces: &[FeedSpace],
        knowledge: impl Iterator<Item = &'a ChangeRef>,
    ) -> anyhow::Result<()> {
        let history = knowledge
            .filter(|row| {
                self.knowledge_version(row)
                    .is_some_and(|(entry, version)| entry.latest_version != Some(version.version))
            })
            .map(|row| row.space_id)
            .collect::<HashSet<_>>();
        for space in spaces
            .iter()
            .filter(|space| history.contains(&space.identity.id))
        {
            if !read_operation_allowed(
                access.tx,
                access.state,
                access.caller,
                CallTarget::Space(&space.identity.slug),
                "get_knowledge_history",
            )
            .await?
            {
                self.blocked_history.insert(space.identity.id);
            }
        }
        Ok(())
    }

    fn knowledge_version(&self, row: &ChangeRef) -> Option<(&knowledge::Model, &VersionIdentity)> {
        let entry = self
            .entries
            .get(&row.record_id)
            .filter(|entry| entry.space_id == row.space_id)?;
        let version = self
            .versions
            .get(&row.version_id?)
            .filter(|version| version.knowledge_id == entry.id)?;
        Some((entry, version))
    }

    pub fn readable(&self, row: &ChangeRef) -> bool {
        match row.record_kind.as_str() {
            "task" => self.tasks.get(&row.record_id).is_some_and(|task| {
                task.space_id == row.space_id
                    && row.version_id.is_none_or(|id| {
                        self.results
                            .get(&id)
                            .is_some_and(|result| result.task_id == task.id)
                    })
            }),
            "knowledge" => self.knowledge_version(row).is_some_and(|(entry, version)| {
                !self.blocked_history.contains(&row.space_id)
                    || entry.latest_version == Some(version.version)
            }),
            "request" => self.requests.get(&row.record_id).is_some_and(|request| {
                request.space_id == Some(row.space_id)
                    && row.outermost_id.is_none_or(|id| {
                        self.tasks
                            .get(&id)
                            .is_some_and(|task| task.space_id == row.space_id)
                    })
            }),
            "agent" => self
                .agents
                .get(&(row.space_id, row.record_id))
                .is_some_and(|agent| agent.agent_name.is_some()),
            "person" => self.people.contains_key(&row.record_id),
            _ => false,
        }
    }

    async fn load_words<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        rows: impl Iterator<Item = &'a change::Model> + Clone,
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> Result<(), FeedError> {
        let FeedAccess { tx, tenant, .. } = *access;
        self.agents.extend(
            load_agents(
                access,
                rows.clone()
                    .filter_map(|row| Some((row.space_id, row.actor_agent_id?))),
            )
            .await?,
        );
        let people = rows
            .clone()
            .filter_map(|row| row.actor_person_id)
            .chain(self.agents.values().map(|agent| agent.account_id));
        self.people.extend(
            load!(tx, tenant, people, person, Id)
                .into_iter()
                .map(|row| (row.id, row)),
        );
        let results = rows
            .clone()
            .filter(|row| verdict_kind(row).is_some())
            .filter_map(|row| row.version_id)
            .collect::<Vec<_>>();
        let verdicts = TaskVerdictRepository::builder().connection(tx).build();
        for row in verdicts.for_results(&results).await? {
            self.verdicts
                .entry(row.task_result_id)
                .or_default()
                .push(row);
        }
        let covered = rows
            .flat_map(scopes)
            .chain(
                cards
                    .filter(|row| row.anchor_kind == "task")
                    .map(|row| record_scope(row.anchor_id)),
            )
            .chain(
                self.verdicts
                    .values()
                    .flatten()
                    .map(|row| record_scope(row.id)),
            )
            .collect::<Vec<_>>();
        for tombstone in covering_tombstones(tx, &covered)
            .await
            .map_err(anyhow::Error::from)?
        {
            let cause = self
                .removed
                .entry(tombstone.scope)
                .or_insert(tombstone.cause);
            if *cause == ErasureCause::Removal {
                *cause = tombstone.cause;
            }
        }
        Ok(())
    }

    fn task_anchor(&self, card: &card::Model) -> Option<FeedAnchor> {
        let task = self
            .tasks
            .get(&card.anchor_id)
            .filter(|task| card.anchor_kind == "task" && task.space_id == card.space_id)?;
        let removed = match self.removed.get(&record_scope(task.id)) {
            Some(ErasureCause::Removal) => true,
            Some(_) => return None,
            None => self.space_removed(card),
        };
        Some(FeedAnchor {
            kind: "task".into(),
            id: encode_task_id(task.random_id),
            key: Some(format_key(KeyKind::Task, task.number)),
            title: if removed {
                "Removed".into()
            } else {
                task.title.clone()
            },
            state: (!removed).then(|| task.state.clone()),
            short_link: None,
        })
    }

    fn space_removed(&self, card: &card::Model) -> bool {
        [
            (ScopeKind::Tenant, card.tenant_id),
            (ScopeKind::Space, card.space_id),
        ]
        .into_iter()
        .any(|(kind, id)| self.removed.get(&Scope { kind, id }) == Some(&ErasureCause::Removal))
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
            id: row.record_id.to_string(),
            key: None,
            path: None,
            version: None,
            short_link: None,
        };
        let removed =
            scopes(row).any(|scope| self.removed.get(&scope) == Some(&ErasureCause::Removal));
        let (kind, words) = match row.record_kind.as_str() {
            "task" => self.task_words(row, &mut record, removed)?,
            "knowledge" => (
                "knowledge",
                self.knowledge_words(row, &mut record, removed)?,
            ),
            "request" => self.request_words(row, &mut record, removed)?,
            "agent" if !removed => (
                "people",
                self.agents
                    .get(&(row.space_id, row.record_id))?
                    .agent_name
                    .clone()?,
            ),
            "person" if !removed => ("people", self.person(row.record_id)?.name),
            _ => ("people", "Removed".into()),
        };
        let action = row.subkind.replace('_', " ");
        Some(FeedLine {
            kind,
            actor: (!removed).then(|| self.actor(row)).flatten(),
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
        removed: bool,
    ) -> Option<(&'static str, String)> {
        let task = self.tasks.get(&row.record_id)?;
        record.id = encode_task_id(task.random_id);
        record.key = Some(format_key(KeyKind::Task, task.number));
        let kind = if row.subkind == "task_started" {
            "live_view"
        } else {
            "task_ended"
        };
        if removed {
            return Some((kind, "Removed".into()));
        }
        let words = if let Some(id) = row.version_id {
            let result = self.results.get(&id)?;
            record.version = Some(result.version);
            if let Some(verdict) = verdict_kind(row) {
                let version = format!("v{}", result.version);
                self.verdict_reason(row, id, verdict)
                    .map_or_else(|| version.clone(), |reason| format!("{version} · {reason}"))
            } else {
                result
                    .headline
                    .clone()
                    .unwrap_or_else(|| task.title.clone())
            }
        } else {
            match row.subkind.as_str() {
                "task_failed" => task.failure_tried.clone(),
                "task_canceled" => task.cancel_words.clone(),
                _ => None,
            }
            .unwrap_or_else(|| task.title.clone())
        };
        Some((kind, words))
    }

    fn verdict_reason(&self, row: &change::Model, result: Uuid, kind: &str) -> Option<String> {
        let matches = self.verdicts.get(&result)?.iter().filter(|verdict| {
            verdict.space_id == row.space_id
                && verdict.verdict == kind
                && row.actor_person_id == Some(verdict.decided_by)
        });
        let mut matches = matches.filter(|verdict| {
            row.values["verdict_id"]
                .as_str()
                .is_none_or(|id| Uuid::parse_str(id) == Ok(verdict.id))
        });
        let verdict = matches.next()?;
        // Rows indexed before verdict IDs were kept can only name an unambiguous verdict.
        if matches.next().is_some() || self.removed.contains_key(&record_scope(verdict.id)) {
            return None;
        }
        verdict.reason.clone().or_else(|| {
            verdict
                .decline_reason
                .as_ref()
                .map(|reason| reason.replace('_', " "))
        })
    }

    fn knowledge_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
    ) -> Option<String> {
        let (entry, version) = self.knowledge_version(&row.into())?;
        record.key = Some(format_key(KeyKind::Knowledge, entry.number));
        record.version = Some(version.version);
        let removed = removed || entry.deleted_at.is_some() || version.kind == "deletion";
        record.path = (!removed).then(|| entry.path.clone());
        Some(
            record
                .path
                .clone()
                .unwrap_or_else(|| "Removed Knowledge entry".into()),
        )
    }

    fn identical_question(&self, line: &FeedLine) -> Option<(Option<Uuid>, QuestionKey)> {
        let id = Uuid::parse_str(&line.records.first()?.id).ok()?;
        let row = self.requests.get(&id)?;
        let covered = [
            record_scope(id),
            Scope {
                kind: ScopeKind::Tenant,
                id: row.tenant_id,
            },
        ]
        .into_iter()
        .chain(row.space_id.map(|id| Scope {
            kind: ScopeKind::Space,
            id,
        }))
        .any(|scope| self.removed.contains_key(&scope));
        (line.kind == "request_opened" && row.kind == "question" && !covered)
            .then(|| (row.waits_on, question_key(row)))
    }

    fn request_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
    ) -> Option<(&'static str, String)> {
        let request = self.requests.get(&row.record_id)?;
        record.key = request
            .number
            .map(|number| format_key(KeyKind::Request, number));
        let kind = if row.subkind == "answer" {
            "answer"
        } else {
            "request_opened"
        };
        let words = if removed {
            "Removed".into()
        } else if kind == "answer" {
            decision_outcome(request)
        } else {
            request
                .prompt
                .clone()
                .unwrap_or_else(|| request.kind.replace('_', " "))
        };
        Some((kind, words))
    }
}

fn version_identities(
    query: sea_orm::Select<version::Entity>,
) -> sea_orm::Selector<sea_orm::SelectModel<VersionIdentity>> {
    use version::Column as V;
    query
        .select_only()
        .columns([V::Id, V::KnowledgeId, V::Version, V::Kind])
        .into_model()
}

async fn load_agents(
    access: &FeedAccess<'_>,
    pairs: impl Iterator<Item = (Uuid, Uuid)>,
) -> Result<HashMap<(Uuid, Uuid), member::Model>, DbErr> {
    let pairs = pairs
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut agents = HashMap::new();
    for batch in pairs.chunks(200) {
        for row in member::Entity::find()
            .filter(member::Column::TenantId.eq(access.tenant))
            .filter(
                Expr::tuple([
                    Expr::col(member::Column::SpaceId),
                    Expr::col(member::Column::AgentId),
                ])
                .in_tuples(batch.iter().copied()),
            )
            .all(access.tx)
            .await?
        {
            if let Some(agent) = row.agent_id {
                agents.insert((row.space_id, agent), row);
            }
        }
    }
    Ok(agents)
}

fn record_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Record,
        id,
    }
}

fn verdict_kind(row: &change::Model) -> Option<&'static str> {
    match row.subkind.as_str() {
        "verdict_accepted" => Some("accepted"),
        "verdict_declined" => Some("declined"),
        "task_returned" => Some("changes_requested"),
        _ => None,
    }
}

fn render_card(
    state: &LibraryState,
    records: &Records,
    space: &FeedSpace,
    card: &card::Model,
    rows: &[change::Model],
) -> Option<FeedCard> {
    let mut identity = space.identity.clone();
    let removed = records.space_removed(card);
    if removed {
        identity.name = "Removed".into();
    }
    let record = records.task_anchor(card).unwrap_or_else(|| FeedAnchor {
        kind: "space".into(),
        id: identity.id.to_string(),
        key: None,
        title: identity.name.clone(),
        state: None,
        short_link: (!removed
            && state
                .settings()
                .released
                .contains(crate::SHORT_LINKS_SURFACE))
        .then(|| short_link_address(&state.settings().web_base, LinkKind::Space, &space.token)),
    });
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
        space: identity,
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
            let delivery = line.counts.contains_key("result_delivered");
            (record.version.is_some() && (record.kind == "knowledge" || delivery))
                .then(|| (record.kind.clone(), record.id.clone()))
        },
        |lines| {
            let latest = lines
                .iter()
                .rev()
                .max_by_key(|line| line.records[0].version)
                .unwrap_or(&lines[0]);
            if lines
                .iter()
                .all(|line| line.records[0].version == latest.records[0].version)
            {
                return lines;
            }
            let text = format!("{} · replaced an earlier version", latest.text);
            let actor = latest.actor.clone();
            let mut folded = combine(lines, text);
            folded.actor = actor;
            vec![folded]
        },
    );
    let lines = group(
        lines,
        |line| records.identical_question(line),
        |lines| {
            let text = format!("{} identical questions", lines.len());
            vec![combine(lines, text)]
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
            vec![combine(lines, text)]
        },
    )
}

fn group<K: Eq + Hash>(
    lines: Vec<FeedLine>,
    key: impl Fn(&FeedLine) -> Option<K>,
    fold: impl Fn(Vec<FeedLine>) -> Vec<FeedLine>,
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
        .flat_map(|lines| if lines.len() == 1 { lines } else { fold(lines) })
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
