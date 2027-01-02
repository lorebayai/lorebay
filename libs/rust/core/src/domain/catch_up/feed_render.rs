use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::mem;

use chrono::DateTime;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use uuid::Uuid;

use super::feed::{
    FeedActor, FeedAnchor, FeedAsk, FeedCard, FeedError, FeedFilters, FeedGoal, FeedIdentity,
    FeedKey, FeedLine, FeedMeasure, FeedPerson, FeedRecord, FeedResult, wire_time,
};
use super::feed_query::{
    ChangeAccess, FeedAccess, FeedSpace, RecordRead, Selection, allow_targets, allowed_records,
    live_cards, matching_spaces, readable_changes,
};
use super::mapping::scopes;
use crate::domain::agent_names::{
    agent_names_for_caller, former_person_name, qualified_token_name,
};
use crate::domain::goals::{
    GoalAgent, GoalConfirmation, check_target, compute_diff, finding_reading, load_goal_updates,
    missed_update_notes, state_words, summaries_with_updates,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::knowledge::{policy_readable_entries, resolved_display_name};
use crate::domain::knowledge_input::{derive_knowledge_display_name, derive_knowledge_title};
use crate::domain::latest_results::allowed_space_files;
use crate::domain::live_database_now;
use crate::domain::notification_reads::format_month_day;
use crate::domain::person_request_input::DeclineReason;
use crate::domain::person_request_list::{
    computed_requests, duplicate_entries, erase_request_titles, expired_voids,
    format_decline_reason, join_approval_action, knowledge_decision_outcome, project_picks,
    request_blocking, request_wire_kind,
};
use crate::domain::person_requests::{is_party, withhold_change_words};
use crate::domain::request_decide::{decision_label, own_words, relay_outcome};
use crate::domain::request_not_me::decision_noun;
use crate::domain::request_notifications::{QuestionKey, question_key};
use crate::domain::short_links::{LinkKind, request_short_link, short_link};
use crate::domain::stored::stored_id;
use crate::domain::stored_reason::decode_request_prompt;
use crate::domain::task_result_sections::load_deliverables_for_results;
use crate::domain::{StoredReason, TaskState, is_sent_back};
use crate::encode_task_id;
use crate::entity::{
    change_card as card, indexed_change as change, member, space_goal as goal,
    space_goal_check as check, space_goal_finding as finding, space_goal_plan as plan,
    space_goal_plan_item as plan_item, space_goal_term_check as term_check,
    space_knowledge as knowledge, space_knowledge_proposal as proposal,
    space_knowledge_version as version, space_person as person, space_person_request as request,
    space_request_relay as relay, space_task as task, space_task_result as result,
    space_task_verdict as verdict,
};
use crate::messages;
use crate::repository::{
    GoalTermsRepository, RESULT_BATCH, RequestRelayRepository, TaskResultRepository,
    TaskVerdictRepository,
};
use crate::{
    ActorChannel, AgentFileRole, AgentVendorMark, KnowledgeProposalVendor, LibrarySettings,
    LibraryState, NamespaceIdentity, ResultDeliverable, qualified_agent_name,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Order, Query, SelectStatement, UnionType};
use serde_json::Value;

pub(super) struct Hydrated {
    pub items: Vec<(FeedKey, FeedCard)>,
    pub words: Words,
}

pub(super) async fn hydrate(
    access: &FeedAccess<'_>,
    selection: &mut Selection,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
    count: usize,
) -> Result<Hydrated, FeedError> {
    let keys = selection.take(count).collect::<Vec<_>>();
    let ids = keys.iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let cards = if ids.is_empty() {
        Vec::new()
    } else {
        live_cards(access.tenant)
            .filter(card::Column::Id.is_in(ids.iter().copied()))
            .all(access.tx)
            .await?
    };
    let page_spaces = matching_spaces(spaces, cards.iter().map(|row| row.space_id));
    let mut changes = changes(access, filters, &ids, &page_spaces).await?;
    let records = Records::load(
        access,
        changes.values().flatten(),
        cards.iter(),
        &page_spaces,
        filters
            .space
            .as_ref()
            .and_then(|_| spaces.first())
            .map(|space| space.identity.id),
    )
    .await?;
    let cards = cards
        .into_iter()
        .map(|row| (row.id, row))
        .collect::<HashMap<_, _>>();
    let mut items = Vec::new();
    for key in keys {
        let Some(card) = cards.get(&key.1) else {
            continue;
        };
        let Some(space) = page_spaces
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
                item.requested_ids.clone_from(&ids.aliases);
            }
            items.push((key, item));
        }
    }
    Ok(Hydrated {
        items,
        words: records.words,
    })
}

async fn changes(
    access: &FeedAccess<'_>,
    filters: &FeedFilters,
    ids: &[Uuid],
    spaces: &[FeedSpace],
) -> Result<HashMap<Uuid, Vec<change::Model>>, FeedError> {
    let mut grouped = HashMap::<_, Vec<_>>::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let rows = readable_changes(access.tenant, Some(ids), filters, spaces)
        .order_by_desc(change::Column::EventTime)
        .order_by_desc(change::Column::ChangeId)
        .into_model::<ResolvedChange>()
        .all(access.tx)
        .await?;
    let allowed = allowed_records(access, rows.iter().map(|row| &row.access)).await?;
    for row in rows.into_iter().filter(|row| row.access.readable(&allowed)) {
        grouped.entry(row.resolved_id).or_default().push(row.change);
    }
    Ok(grouped)
}

#[derive(sea_orm::FromQueryResult)]
struct ResolvedChange {
    resolved_id: Uuid,
    #[sea_orm(nested)]
    change: change::Model,
    #[sea_orm(nested)]
    access: ChangeAccess,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ReaderKind {
    DirectAgent,
    #[default]
    Person,
    SharedAgent,
}

impl ReaderKind {
    fn of(access: &FeedAccess<'_>) -> Self {
        if !access.caller.is_agent() {
            Self::Person
        } else if access.shared_channel {
            Self::SharedAgent
        } else {
            Self::DirectAgent
        }
    }
}

#[derive(Default)]
struct Records {
    tasks: HashMap<Uuid, task::Model>,
    entries: HashMap<Uuid, knowledge::Model>,
    proposal_entries: HashMap<Uuid, knowledge::Model>,
    versions: HashMap<Uuid, VersionIdentity>,
    history_spaces: HashSet<Uuid>,
    request_titles: HashMap<(Uuid, Uuid), Uuid>,
    deletion_titles: HashMap<Uuid, Uuid>,
    results: HashMap<Uuid, result::Model>,
    result_files: HashMap<Uuid, FeedRecord>,
    requests: HashMap<Uuid, request::Model>,
    request_proposals: HashMap<Uuid, Vec<Uuid>>,
    goals: HashMap<Uuid, goal::Model>,
    goal_states: HashMap<Uuid, String>,
    goal_facts: HashMap<Uuid, FeedGoal>,
    missed_updates: HashMap<Uuid, String>,
    latest_goal_cards: HashMap<Uuid, Uuid>,
    checks: HashMap<Uuid, check::Model>,
    wordings: HashMap<(Uuid, i64), term_check::Model>,
    findings: HashMap<Uuid, finding::Model>,
    plans: HashMap<Uuid, plan::Model>,
    plan_items: HashMap<Uuid, Vec<plan_item::Model>>,
    spaces: HashMap<Uuid, String>,
    people: HashMap<Uuid, person::Model>,
    agents: HashMap<(Uuid, Uuid), member::Model>,
    vendor_marks: HashMap<Uuid, AgentVendorMark>,
    verdicts: HashMap<Uuid, Vec<verdict::Model>>,
    proposals_by_decision: HashMap<Uuid, ProposalDecision>,
    relays_by_decision: HashMap<Uuid, relay::Model>,
    expired_voiders: HashMap<Uuid, Uuid>,
    relay_proposals: HashMap<Uuid, Uuid>,
    duplicates: HashMap<Uuid, String>,
    /// Each anchored task whose current result was sent back, with its review state.
    sent_back: HashMap<Uuid, String>,
    /// The reading person, whose own agents lines name alone.
    reader: Option<Uuid>,
    reader_kind: ReaderKind,
    web: bool,
    settings: Option<crate::LibrarySettings>,
    words: Words,
}

#[derive(Default)]
pub(super) struct Words(HashMap<Scope, ErasureCause>);

impl Words {
    async fn load(access: &FeedAccess<'_>, scopes: &[Scope]) -> anyhow::Result<Self> {
        let mut words = Self::default();
        for tombstone in covering_tombstones(access.tx, scopes).await? {
            let cause = words.0.entry(tombstone.scope).or_insert(tombstone.cause);
            if *cause == ErasureCause::Removal {
                *cause = tombstone.cause;
            }
        }
        Ok(words)
    }

    fn cause(&self, scopes: impl IntoIterator<Item = Scope>) -> Option<ErasureCause> {
        scopes
            .into_iter()
            .filter_map(|scope| self.0.get(&scope).copied())
            .max_by_key(|cause| *cause != ErasureCause::Removal)
    }

    fn visible<T>(
        &self,
        scopes: impl IntoIterator<Item = Scope>,
        read: impl FnOnce() -> T,
    ) -> Option<T> {
        self.cause(scopes).is_none().then(read)
    }

    pub fn namespace(
        &self,
        mut namespace: NamespaceIdentity,
        scopes: impl IntoIterator<Item = Scope>,
    ) -> NamespaceIdentity {
        if self.cause(scopes).is_some() {
            namespace.name = "Removed".into();
            namespace.person_name = None;
        }
        namespace
    }

    pub fn identity(
        &self,
        mut identity: FeedIdentity,
        scopes: impl IntoIterator<Item = Scope>,
    ) -> FeedIdentity {
        identity.name = self
            .visible(scopes, || identity.name)
            .unwrap_or_else(|| "Removed".into());
        identity
    }
}

#[derive(sea_orm::FromQueryResult)]
struct ProposalDecision {
    id: Uuid,
    decision_id: Option<Uuid>,
    request_id: Uuid,
    knowledge_id: Uuid,
    status: String,
    decline_reason: Option<String>,
    decline_duplicate_of: Option<Uuid>,
    reject_reason: Option<String>,
}

#[derive(sea_orm::FromQueryResult)]
struct VersionIdentity {
    id: Uuid,
    knowledge_id: Uuid,
    version: i64,
    kind: String,
    path: String,
    display_name: Option<String>,
    content: Option<String>,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum TitleVersion {
    At(DateTimeWithTimeZone),
    BeforeDeletion(i64),
    Exact(i64),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum TaskNaming {
    Bare,
    Named,
}

type TitlePick = (Uuid, TitleVersion);
type RequestTitleKey = (Uuid, Uuid);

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
    async fn load<'a>(
        access: &FeedAccess<'_>,
        rows: impl Iterator<Item = &'a change::Model> + Clone,
        cards: impl Iterator<Item = &'a card::Model> + Clone,
        page_spaces: &[FeedSpace],
        explicit_space: Option<Uuid>,
    ) -> Result<Self, FeedError> {
        let FeedAccess { tx, tenant, .. } = *access;
        let refs = |kind| rows.clone().filter(move |row| row.record_kind == kind);
        let ids = |kind| refs(kind).map(|row| row.record_id);
        let readable_tasks = rows.clone().filter_map(readable_task_id);
        let task_ids = readable_tasks.clone().chain(
            cards
                .clone()
                .filter(|card| card.anchor_kind == "task")
                .map(|card| card.anchor_id),
        );
        let (requests, expired_voiders) = load_requests(access, ids("request")).await?;
        let mut records = Self::load_people(access, rows.clone(), &requests).await?;
        let delivered = refs("task")
            .filter(|row| row.subkind == "result_delivered")
            .filter_map(|row| row.version_id);
        let reader_kind = ReaderKind::of(access);
        records = Self {
            tasks: by_id!(load!(tx, tenant, task_ids, task, Id)),
            entries: by_id!(load!(tx, tenant, ids("knowledge"), knowledge, Id)),
            versions: by_id!(load!(
                tx,
                tenant,
                refs("knowledge").filter_map(|row| row.version_id),
                version,
                Id,
                version_identities
            )),
            results: by_id!(load!(tx, tenant, delivered, result, Id)),
            requests,
            expired_voiders,
            spaces: page_spaces
                .iter()
                .map(|space| (space.identity.id, space.identity.name.clone()))
                .collect(),
            verdicts: load_reader_verdicts(access, reader_kind, rows.clone()).await?,
            reader: stored_id(access.caller.person_id()),
            reader_kind,
            web: reader_kind == ReaderKind::Person
                && access.caller.channel == Some(ActorChannel::Web),
            settings: Some(access.state.settings().clone()),
            ..records
        };
        records.load_proposals(access, rows.clone()).await?;
        records
            .load_title_history(access, page_spaces, refs("request"))
            .await?;
        records
            .load_goals(access, rows.clone(), cards.clone())
            .await?;
        records
            .check_anchors(access, readable_tasks, cards.clone())
            .await?;
        records
            .load_card_details(access, page_spaces, cards.clone())
            .await?;
        let scopes = records.scopes(rows, cards, tenant, explicit_space);
        records.words = Words::load(access, &scopes).await?;
        Ok(records)
    }

    async fn load_card_details<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        page_spaces: &[FeedSpace],
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> Result<(), FeedError> {
        self.load_goal_states(access, page_spaces).await?;
        self.load_update_notes(access).await?;
        self.load_sent_back(access, cards).await?;
        self.load_result_files(access).await
    }

    async fn load_result_files(&mut self, access: &FeedAccess<'_>) -> Result<(), FeedError> {
        if !self.web || self.results.is_empty() {
            return Ok(());
        }
        let results = self
            .results
            .values()
            .filter(|row| {
                (row.version > 0 || row.checkpoint_id.is_some())
                    && self.tasks.contains_key(&row.task_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        if results.is_empty() {
            return Ok(());
        }
        let numbers = self
            .tasks
            .iter()
            .map(|(id, task)| (*id, task.number))
            .collect::<HashMap<_, _>>();
        let spaces = results
            .iter()
            .filter_map(|row| self.tasks.get(&row.task_id).map(|task| task.space_id))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let agents = agent_names_for_caller(access.tx, &spaces, access.caller).await?;
        let deliverables = load_deliverables_for_results(
            access.tx,
            (&access.caller.tenant_id, Uuid::nil(), Some(access.caller)),
            (&numbers, &agents, access.state.settings()),
            &results,
            |_, _, _| {},
        )
        .await
        .map_err(anyhow::Error::from)?;
        self.select_result_files(access, &results, deliverables)
            .await
    }

    async fn select_result_files(
        &mut self,
        access: &FeedAccess<'_>,
        results: &[result::Model],
        deliverables: HashMap<Uuid, Vec<ResultDeliverable>>,
    ) -> Result<(), FeedError> {
        let task_spaces = results
            .iter()
            .filter_map(|row| {
                let task = self.tasks.get(&row.task_id)?;
                Some((row.id, task.space_id.to_string()))
            })
            .collect::<HashMap<_, _>>();
        let pairs = deliverables
            .iter()
            .filter_map(|(result_id, list)| {
                let space = task_spaces.get(result_id)?.as_str();
                Some(list.iter().filter_map(move |entry| {
                    uploaded_requested_file(entry).map(|(id, _)| (space, id))
                }))
            })
            .flatten();
        let (allowed_spaces, allowed_files) =
            allowed_space_files(access.state, access.tx, access.caller, pairs)
                .await
                .map_err(anyhow::Error::from)?;
        for (result_id, list) in deliverables {
            let Some(space) = task_spaces.get(&result_id) else {
                continue;
            };
            if !allowed_spaces.contains(space) {
                continue;
            }
            if let Some((id, version)) = list
                .iter()
                .filter_map(uploaded_requested_file)
                .find(|(id, _)| allowed_files.contains(*id))
            {
                self.result_files.insert(
                    result_id,
                    FeedRecord::builder()
                        .kind("file")
                        .id(id.to_owned())
                        .version(Some(version))
                        .key(None)
                        .path(None)
                        .short_link(None)
                        .build(),
                );
            }
        }
        Ok(())
    }

    async fn load_sent_back<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> Result<(), FeedError> {
        let ids: Vec<_> = cards
            .filter(|card| card.anchor_kind == "task")
            .map(|card| card.anchor_id)
            .collect();
        self.sent_back = TaskResultRepository::builder()
            .connection(access.tx)
            .build()
            .latest_for_tasks(&ids)
            .await?
            .into_iter()
            .filter(|(_, result)| is_sent_back(&result.review_state))
            .map(|(task, result)| (task, result.review_state))
            .collect();
        Ok(())
    }

    async fn load_people<'a>(
        access: &FeedAccess<'_>,
        rows: impl Iterator<Item = &'a change::Model> + Clone,
        requests: &HashMap<Uuid, request::Model>,
    ) -> Result<Self, FeedError> {
        let FeedAccess { tx, tenant, .. } = *access;
        let findings: HashMap<_, _> = by_id!(load!(
            tx,
            tenant,
            rows.clone().filter_map(|row| value_id(row, "finding_id")),
            finding,
            Id
        ));
        let vendor_marks = load_vendor_marks(
            access,
            rows.clone()
                .filter_map(|row| row.actor_agent_id)
                .chain(rows.clone().filter_map(|row| value_id(row, "agent_id")))
                .chain(findings.values().filter_map(|finding| finding.agent_id)),
        )
        .await?;
        let pairs = agent_pairs(rows.clone(), requests)
            .into_iter()
            .chain(rows.clone().filter_map(|row| {
                let finding = findings.get(&value_id(row, "finding_id")?)?;
                Some((row.space_id, finding.agent_id?))
            }))
            .chain(rows.clone().filter_map(|row| {
                let finding = findings.get(&value_id(row, "finding_id")?)?;
                Some((row.space_id, finding.evidence_agent_id?))
            }));
        let agents = load_agents(access, pairs).await?;
        let people = rows
            .clone()
            .filter(|row| row.record_kind == "person")
            .map(|row| row.record_id)
            .chain(rows.clone().filter_map(|row| row.actor_person_id))
            .chain(agents.values().map(|member| member.account_id))
            .chain(findings.values().map(|finding| finding.person_id))
            .chain(rows.clone().filter_map(|row| value_id(row, "owner")))
            .chain(
                rows.clone()
                    .filter_map(|row| value_id(row, "previous_owner")),
            )
            .chain(
                findings
                    .values()
                    .filter_map(|finding| finding.evidence_token_person_id),
            )
            .collect::<BTreeSet<_>>();
        Ok(Self {
            people: by_id!(load!(tx, tenant, people, person, Id)),
            findings,
            agents,
            vendor_marks,
            ..Self::default()
        })
    }

    async fn load_goals<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        rows: impl Iterator<Item = &'a change::Model> + Clone,
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> Result<(), FeedError> {
        let ids = rows
            .clone()
            .filter_map(|row| row.goal_id)
            .chain(self.requests.values().filter_map(|row| row.goal_id))
            .chain(
                cards
                    .filter(|card| card.anchor_kind == "goal")
                    .map(|card| card.anchor_id),
            );
        self.goals = by_id!(load!(access.tx, access.tenant, ids, goal, Id));
        let checks = rows
            .clone()
            .filter(|row| row.record_kind == "check")
            .map(|row| row.record_id);
        self.checks = by_id!(load!(access.tx, access.tenant, checks, check, Id));
        let keys = rows
            .clone()
            .filter(|row| row.record_kind == "check")
            .filter_map(|row| Some((row.goal_id?, row.version_number?, row.record_id)))
            .collect::<BTreeSet<_>>();
        for chunk in keys.into_iter().collect::<Vec<_>>().chunks(200) {
            let wordings = term_check::Entity::find()
                .filter(term_check::Column::TenantId.eq(access.tenant))
                .filter(term_check::Column::GoalId.is_in(self.goals.keys().copied()))
                .filter(
                    Expr::tuple([
                        Expr::col(term_check::Column::GoalId),
                        Expr::col(term_check::Column::Version),
                        Expr::col(term_check::Column::CheckId),
                    ])
                    .in_tuples(chunk.iter().copied()),
                )
                .all(access.tx)
                .await?;
            for wording in wordings {
                self.wordings
                    .insert((wording.check_id, wording.wording_version), wording);
            }
        }
        let plans = rows.filter_map(|row| value_id(row, "plan_id"));
        self.plans = by_id!(load!(access.tx, access.tenant, plans, plan, Id));
        self.load_plan_bases(access).await?;
        Ok(())
    }

    async fn load_plan_bases(&mut self, access: &FeedAccess<'_>) -> Result<(), FeedError> {
        let keys = self
            .plans
            .values()
            .filter(|row| row.base > 0)
            .map(|row| (row.goal_id, row.base))
            .collect::<BTreeSet<_>>();
        for chunk in keys.into_iter().collect::<Vec<_>>().chunks(200) {
            let bases = plan::Entity::find()
                .filter(plan::Column::TenantId.eq(access.tenant))
                .filter(
                    Expr::tuple([
                        Expr::col(plan::Column::GoalId),
                        Expr::col(plan::Column::Number),
                    ])
                    .in_tuples(chunk.iter().copied()),
                )
                .all(access.tx)
                .await?;
            self.plans
                .extend(bases.into_iter().map(|row| (row.id, row)));
        }
        let items = load!(
            access.tx,
            access.tenant,
            self.plans.keys().copied(),
            plan_item,
            PlanId,
            |query: sea_orm::Select<plan_item::Entity>| query
                .order_by_asc(plan_item::Column::Position)
        );
        for item in items {
            self.plan_items.entry(item.plan_id).or_default().push(item);
        }
        Ok(())
    }

    async fn load_goal_states(
        &mut self,
        access: &FeedAccess<'_>,
        page_spaces: &[FeedSpace],
    ) -> Result<(), FeedError> {
        if self.goals.is_empty() {
            return Ok(());
        }
        let pairs = self
            .goals
            .values()
            .map(|row| (row.id, row.terms_version))
            .collect::<Vec<_>>();
        let terms = GoalTermsRepository::builder()
            .connection(access.tx)
            .build()
            .current_for(&pairs)
            .await?;
        let rows = self.goals.values().cloned().collect::<Vec<_>>();
        let mut updates = load_goal_updates(access.tx, access.state, &rows)
            .await
            .map_err(anyhow::Error::from)?;
        self.missed_updates = missed_update_notes(access.tx, &updates, &rows)
            .await
            .map_err(anyhow::Error::from)?;
        if let Some(mutes) = page_spaces.iter().find_map(|space| space.mutes.as_deref()) {
            updates.exclude_agents(mutes.agents.clone());
        }
        let goals = summaries_with_updates(
            (access.tx, access.state, access.caller),
            rows,
            terms,
            &updates,
        )
        .await
        .map_err(anyhow::Error::from)?;
        for goal in goals {
            self.goal_facts.insert(
                goal.id,
                FeedGoal {
                    state: goal.state,
                    health: goal.health.health,
                    checks_passed: goal.checks_passed_count,
                    checks_total: goal.checks_total_count,
                },
            );
            let state = if let Some(finished) = goal.finished {
                Some(finished.words)
            } else if self.reader_kind == ReaderKind::SharedAgent
                && matches!(goal.confirmation, Some(GoalConfirmation::Label { .. }))
            {
                None
            } else {
                Some(goal.health.reason)
            };
            if let Some(state) = state {
                self.goal_states.insert(goal.id, state);
            }
        }
        Ok(())
    }

    fn goal_anchor(&self, card: &card::Model) -> Option<FeedAnchor> {
        let goal = self
            .goals
            .get(&card.anchor_id)
            .filter(|goal| card.anchor_kind == "goal" && goal.space_id == card.space_id)?;
        let cause = self.words.cause([
            tenant_scope(goal.tenant_id),
            space_scope(goal.space_id),
            record_scope(goal.id),
        ]);
        if cause.is_some_and(|cause| cause != ErasureCause::Removal) {
            return None;
        }
        Some(FeedAnchor {
            kind: "goal".into(),
            id: goal.id.to_string(),
            key: Some(format_key(KeyKind::Goal, goal.number)),
            title: if cause.is_some() {
                message!(messages, "core-feed-removed").english()
            } else {
                goal.title.clone()
            },
            state: cause
                .is_none()
                .then(|| self.goal_states.get(&goal.id).cloned())
                .flatten(),
            review: None,
            short_link: cause
                .is_none()
                .then_some(self.settings.as_ref())
                .flatten()
                .and_then(|settings| short_link(settings, LinkKind::Goal, &goal.link_token)),
            goal: cause
                .is_none()
                .then(|| self.goal_facts.get(&goal.id).cloned())
                .flatten(),
        })
    }

    fn goal_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
    ) -> Option<(&'static str, String)> {
        let goal = self.goals.get(&row.record_id)?;
        record.key = Some(format_key(KeyKind::Goal, goal.number));
        record.short_link = (!removed)
            .then_some(self.settings.as_ref())
            .flatten()
            .and_then(|settings| short_link(settings, LinkKind::Goal, &goal.link_token));
        let kind = match row.subkind.as_str() {
            "plan_revision" => "plan_revision",
            "goal_update" => "goal_update",
            "goal_started" | "goal_ended" => "live_view",
            _ => "goal_state",
        };
        let text = if removed {
            message!(messages, "core-feed-removed").english()
        } else {
            self.goal_sentence(row, goal)?
        };
        Some((kind, text))
    }

    fn goal_sentence(&self, row: &change::Model, goal: &goal::Model) -> Option<String> {
        let key = format_key(KeyKind::Goal, goal.number);
        Some(match row.subkind.as_str() {
            "plan_revision" => return self.plan_words(row),
            "goal_health_changed" => {
                let to = row.values.get("to").and_then(|value| value.as_str());
                let health = to.or_else(|| row.values.get("from")?.as_str())?;
                message!(
                    messages,
                    "core-feed-goal-health",
                    health = MessageValue::Text(health.into()),
                    direction =
                        MessageValue::Text(if to.is_some() { "now" } else { "ended" }.into())
                )
                .english()
            }
            "goal_update" => return self.goal_update_words(row),
            "spend_passed_budget" => message!(messages, "goal-spend-passed-budget").english(),
            "goal_set" => message!(messages, "core-feed-goal-set").english(),
            "goal_passed_on" => return self.goal_passed_words(row, key),
            "goal_achieved" => message!(messages, "core-feed-goal-achieved").english(),
            "goal_dropped" => message!(messages, "core-feed-goal-dropped").english(),
            "goal_reopened" => message!(messages, "core-feed-goal-reopened").english(),
            "goal_terms_changed" => {
                let version = row.values.get("to_version").and_then(Value::as_i64)?;
                message!(
                    messages,
                    "core-feed-goal-terms-changed",
                    version = MessageValue::Count(version)
                )
                .english()
            }
            "goal_started" => message!(
                messages,
                "core-feed-goal-started",
                goal = MessageValue::Text(key)
            )
            .english(),
            "goal_ended" => message!(
                messages,
                "core-feed-goal-ended",
                goal = MessageValue::Text(key)
            )
            .english(),
            _ => return None,
        })
    }

    fn goal_passed_words(&self, row: &change::Model, key: String) -> Option<String> {
        let name = |id| {
            self.person(id).map_or_else(
                || message!(messages, "core-feed-removed").english(),
                |person| former_person_name(&person.name, person.former),
            )
        };
        Some(
            message!(
                messages,
                "core-feed-goal-passed-on",
                goal = MessageValue::Text(key),
                owner = MessageValue::Text(name(value_id(row, "owner")?)),
                previous = MessageValue::Text(name(value_id(row, "previous_owner")?)),
                cause = MessageValue::Text(row.values.get("cause")?.as_str()?.to_owned())
            )
            .english(),
        )
    }

    fn goal_update_words(&self, row: &change::Model) -> Option<String> {
        let stated = row.values.get("stated_health")?.as_str()?;
        let derived = row
            .values
            .get("health")
            .and_then(Value::as_str)
            .unwrap_or("new");
        Some(
            message!(
                messages,
                "core-feed-goal-update",
                headline = MessageValue::Text(row.values.get("headline")?.as_str()?.to_owned()),
                stated = MessageValue::Text(stated.to_owned()),
                derived =
                    MessageValue::Text(if stated == derived { "same" } else { derived }.to_owned())
            )
            .english(),
        )
    }

    fn plan_words(&self, row: &change::Model) -> Option<String> {
        let plan = self.plans.get(&value_id(row, "plan_id")?)?;
        if plan.goal_id != row.record_id {
            return None;
        }
        if self.words.cause([record_scope(plan.id)]).is_some() {
            return Some(message!(messages, "core-feed-removed").english());
        }
        let base = self
            .plans
            .values()
            .find(|base| base.goal_id == plan.goal_id && base.number == plan.base);
        if plan.base > 0 && base.is_none() {
            return None;
        }
        let items = |id| self.plan_items.get(&id).map_or(&[][..], Vec::as_slice);
        let diff = compute_diff(
            (plan.base, base.map_or(&[][..], |base| items(base.id))),
            items(plan.id),
        );
        Some(
            message!(
                messages,
                "core-feed-plan-changed",
                diff = MessageValue::Text(diff.words),
                reason = MessageValue::Text(plan.reason.clone())
            )
            .english(),
        )
    }

    fn resolve_check<'a>(
        &'a self,
        row: &change::Model,
    ) -> Option<(&'a check::Model, &'a finding::Model, &'a term_check::Model)> {
        let check = self.checks.get(&row.record_id)?;
        let finding = self.findings.get(&value_id(row, "finding_id")?)?;
        let wording = self.wordings.get(&(check.id, row.version_number?))?;
        if Some(check.goal_id) != row.goal_id
            || finding.check_id != check.id
            || finding.wording_version != wording.wording_version
        {
            return None;
        }
        Some((check, finding, wording))
    }

    fn check_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
    ) -> Option<(String, Option<Uuid>)> {
        let (check, finding, wording) = self.resolve_check(row)?;
        let key = format!("C-{}", check.number);
        record.key = Some(key.clone());
        record.version = row.version_number;
        if removed || self.words.cause([record_scope(finding.id)]).is_some() {
            return Some((message!(messages, "core-feed-removed").english(), None));
        }
        let names = match finding.agent_id {
            Some(id) => self
                .agent_for_reader(row.tenant_id, row.space_id, id)
                .map(|name| {
                    let checker = GoalAgent {
                        id,
                        name: name.clone(),
                        vendor: self
                            .vendor_marks
                            .get(&id)
                            .map_or_else(String::new, |mark| mark.vendor_name.clone()),
                    }
                    .label();
                    (name, checker)
                }),
            None => self.person(finding.person_id).map(|person| {
                let name = finding
                    .token_name
                    .as_deref()
                    .map_or(person.name.clone(), |token| {
                        qualified_token_name(token, &person.name)
                    });
                (name.clone(), name)
            }),
        };
        let named_agent = names.as_ref().and(finding.agent_id);
        let (author, checker) = names.unwrap_or_else(|| {
            let removed = message!(messages, "core-feed-removed").english();
            (removed.clone(), removed)
        });
        let evidence_agent = self.finding_evidence_name(row, finding);
        let state = state_words(
            finding,
            wording,
            (&author, &checker),
            evidence_agent.as_deref(),
        )
        .ok()?;
        Some((format!("{key} · {state}"), named_agent))
    }

    fn finding_evidence_name(
        &self,
        row: &change::Model,
        finding: &finding::Model,
    ) -> Option<String> {
        let evidence_agent = finding
            .evidence_agent_id
            .and_then(|id| self.agent_for_reader(row.tenant_id, row.space_id, id));
        finding
            .evidence_token_name
            .as_deref()
            .zip(finding.evidence_token_person_id)
            .and_then(|(token, id)| {
                self.person(id)
                    .map(|person| qualified_token_name(token, &person.name))
            })
            .or(evidence_agent)
    }

    async fn load_proposal_entries(&mut self, access: &FeedAccess<'_>) -> Result<(), FeedError> {
        let missing = self
            .proposals_by_decision
            .values()
            .map(|proposal| proposal.knowledge_id)
            .chain(self.request_proposals.values().flatten().copied())
            .chain(
                self.relays_by_decision
                    .values()
                    .filter_map(|relay| relay.knowledge_id),
            )
            .chain(self.relay_proposals.values().copied())
            .filter(|id| !self.entries.contains_key(id));
        let loaded = load!(access.tx, access.tenant, missing, knowledge, Id);
        if loaded.is_empty() {
            return Ok(());
        }
        let readable = policy_readable_entries(
            access.state.caller_policy(),
            access.tx,
            Some(access.caller),
            loaded,
        )
        .await
        .map_err(FeedError::Internal)?;
        self.proposal_entries = by_id!(readable);
        Ok(())
    }

    async fn load_title_history<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        spaces: &[FeedSpace],
        rows: impl Iterator<Item = &'a change::Model>,
    ) -> Result<(), FeedError> {
        self.history_spaces = spaces
            .iter()
            .filter(|space| space.history)
            .map(|space| space.identity.id)
            .collect();
        let requests = rows
            .filter(|row| self.history_spaces.contains(&row.space_id))
            .flat_map(|row| self.request_title_picks(row))
            .collect::<Vec<_>>();
        let selected = title_version_ids(access, requests.iter().map(|(_, pick)| *pick)).await?;
        self.request_titles.extend(
            requests
                .into_iter()
                .filter_map(|(key, pick)| selected.get(&pick).map(|id| (key, *id))),
        );
        self.load_selected_versions(access, selected.into_values())
            .await?;

        let deletions = self.versions.values().filter(|version| {
            version.kind == "deletion"
                && self
                    .title_entry(version.knowledge_id)
                    .is_some_and(|entry| self.history_spaces.contains(&entry.space_id))
        });
        let selected =
            title_version_ids(access, deletions.clone().map(deletion_title_pick)).await?;
        self.deletion_titles = deletions
            .filter_map(|version| {
                selected
                    .get(&deletion_title_pick(version))
                    .map(|previous| (version.id, *previous))
            })
            .collect();
        self.load_selected_versions(access, selected.into_values())
            .await
    }

    async fn load_selected_versions(
        &mut self,
        access: &FeedAccess<'_>,
        ids: impl Iterator<Item = Uuid>,
    ) -> Result<(), FeedError> {
        self.versions.extend(
            load!(
                access.tx,
                access.tenant,
                ids,
                version,
                Id,
                version_identities
            )
            .into_iter()
            .map(|row| (row.id, row)),
        );
        Ok(())
    }

    fn request_title_picks(&self, row: &change::Model) -> Vec<(RequestTitleKey, TitlePick)> {
        let Some(request) = self
            .requests
            .get(&row.record_id)
            .filter(|item| item.kind == "knowledge")
        else {
            return Vec::new();
        };
        let at_event = TitleVersion::At(row.event_time);
        let picks = match row.subkind.as_str() {
            "answer" | "decision_voided" => self
                .proposal_title_target(row, request)
                .map(|(id, version)| (id, version.map_or(at_event, TitleVersion::Exact)))
                .into_iter()
                .collect(),
            _ => self
                .request_proposals
                .get(&row.record_id)
                .into_iter()
                .flatten()
                .map(|id| (*id, at_event))
                .collect::<Vec<_>>(),
        };
        picks
            .into_iter()
            .filter(|(id, _)| {
                self.title_entry(*id)
                    .is_some_and(|entry| entry.space_id == row.space_id)
            })
            .map(|pick| ((row.change_id, pick.0), pick))
            .collect()
    }

    fn scopes<'a>(
        &self,
        rows: impl Iterator<Item = &'a change::Model> + Clone,
        cards: impl Iterator<Item = &'a card::Model> + Clone,
        tenant: Uuid,
        explicit_space: Option<Uuid>,
    ) -> Vec<Scope> {
        rows.clone()
            .flat_map(scopes)
            .chain(rows.flat_map(actor_scopes))
            .chain(
                self.agents
                    .values()
                    .map(|member| record_scope(member.account_id)),
            )
            .chain(self.agents.keys().map(|(_, id)| record_scope(*id)))
            .chain(self.people.keys().copied().map(record_scope))
            .chain(self.versions.keys().copied().map(version_scope))
            .chain(cards.flat_map(|row| {
                [
                    Some(tenant_scope(row.tenant_id)),
                    Some(space_scope(row.space_id)),
                    matches!(row.anchor_kind.as_str(), "task" | "goal")
                        .then(|| record_scope(row.anchor_id)),
                ]
                .into_iter()
                .flatten()
            }))
            .chain(self.findings.keys().copied().map(record_scope))
            .chain(self.plans.keys().copied().map(record_scope))
            .chain(self.goals.keys().copied().map(record_scope))
            .chain(explicit_space.map(space_scope))
            .chain(
                self.verdicts
                    .values()
                    .flatten()
                    .map(|row| record_scope(row.id)),
            )
            .chain(
                self.proposals_by_decision
                    .values()
                    .flat_map(proposal_scopes),
            )
            .chain(
                self.relays_by_decision
                    .values()
                    .filter_map(|relay| relay.knowledge_id.map(record_scope)),
            )
            .chain(self.relay_proposals.values().copied().map(record_scope))
            .chain(
                self.request_proposals
                    .values()
                    .flatten()
                    .copied()
                    .map(record_scope),
            )
            .chain([tenant_scope(tenant)])
            .collect()
    }

    async fn check_anchors<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        task_ids: impl Iterator<Item = Uuid>,
        cards: impl Iterator<Item = &'a card::Model>,
    ) -> anyhow::Result<()> {
        let readable = task_ids.collect::<HashSet<_>>();
        let anchors = cards
            .filter(|card| card.anchor_kind == "task")
            .filter(|card| !readable.contains(&card.anchor_id))
            .filter_map(|card| self.tasks.get(&card.anchor_id))
            .map(|task| RecordRead::Task(task.random_id))
            .collect::<HashSet<_>>();
        let targets = anchors
            .into_iter()
            .chain(self.goals.keys().copied().map(RecordRead::Goal));
        let allowed = allow_targets(access, targets).await?;
        self.goals
            .retain(|id, _| allowed.contains(&RecordRead::Goal(*id)));
        self.tasks.retain(|id, task| {
            readable.contains(id) || allowed.contains(&RecordRead::Task(task.random_id))
        });
        Ok(())
    }

    async fn load_proposals<'a>(
        &mut self,
        access: &FeedAccess<'_>,
        rows: impl Iterator<Item = &'a change::Model>,
    ) -> Result<(), FeedError> {
        let ids = rows
            .filter(|row| {
                matches!(
                    row.subkind.as_str(),
                    "answer" | "knowledge_approved" | "knowledge_removed" | "decision_voided"
                ) || verdict_kind(row).is_some()
            })
            .filter_map(stored_decision)
            .collect::<BTreeSet<_>>();
        let proposals = load!(
            access.tx,
            access.tenant,
            ids.iter().copied(),
            proposal,
            DecisionId,
            proposal_decisions
        );
        self.proposals_by_decision = proposals
            .into_iter()
            .filter_map(|row| row.decision_id.map(|id| (id, row)))
            .collect();
        self.relays_by_decision = RequestRelayRepository::builder()
            .connection(access.tx)
            .build()
            .by_ids(access.tenant, &ids.into_iter().collect::<Vec<_>>())
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
        let voiders = self
            .relays_by_decision
            .values()
            .filter_map(|relay| relay.voided_by)
            .chain(self.expired_voiders.values().copied());
        self.people.extend(
            load!(access.tx, access.tenant, voiders, person, Id)
                .into_iter()
                .map(|person| (person.id, person)),
        );
        self.load_proposal_links(access).await?;
        self.load_proposal_entries(access).await
    }

    async fn load_proposal_links(&mut self, access: &FeedAccess<'_>) -> Result<(), FeedError> {
        let relay_proposal_ids = self
            .relays_by_decision
            .values()
            .filter(|relay| relay.knowledge_id.is_none())
            .filter_map(|relay| relay.proposal_id)
            .collect::<BTreeSet<_>>();
        self.relay_proposals = load!(
            access.tx,
            access.tenant,
            relay_proposal_ids,
            proposal,
            Id,
            proposal_decisions
        )
        .into_iter()
        .map(|row| (row.id, row.knowledge_id))
        .collect();
        let knowledge_requests = self
            .requests
            .values()
            .filter(|request| request.kind == "knowledge")
            .map(|request| request.id)
            .collect::<BTreeSet<_>>();
        for row in load!(
            access.tx,
            access.tenant,
            knowledge_requests,
            proposal,
            RequestId,
            proposal_decisions
        ) {
            self.request_proposals
                .entry(row.request_id)
                .or_default()
                .push(row.knowledge_id);
        }
        let duplicate_ids = self
            .proposals_by_decision
            .values()
            .filter_map(|proposal| proposal.decline_duplicate_of)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        self.duplicates =
            duplicate_entries(access.state, access.tx, Some(access.caller), &duplicate_ids)
                .await?
                .into_iter()
                .map(|entry| (entry.id, resolved_display_name(&entry)))
                .collect();
        Ok(())
    }

    fn knowledge_version(
        &self,
        row: &change::Model,
    ) -> Option<(&knowledge::Model, &VersionIdentity)> {
        let entry = self.entries.get(&row.record_id)?;
        let version = self.versions.get(&row.version_id?)?;
        Some((entry, version))
    }

    fn task_anchor(&self, card: &card::Model) -> Option<FeedAnchor> {
        let task = self
            .tasks
            .get(&card.anchor_id)
            .filter(|task| card.anchor_kind == "task" && task.space_id == card.space_id)?;
        let cause = self.words.cause([
            tenant_scope(task.tenant_id),
            space_scope(task.space_id),
            record_scope(task.id),
        ]);
        if cause.is_some_and(|cause| cause != ErasureCause::Removal) {
            return None;
        }
        Some(FeedAnchor {
            kind: "task".into(),
            id: encode_task_id(task.random_id),
            key: Some(format_key(KeyKind::Task, task.number)),
            title: if cause.is_some() {
                "Removed".into()
            } else {
                task.title.clone()
            },
            state: cause.is_none().then(|| task.state.clone()),
            review: self
                .sent_back
                .get(&task.id)
                .filter(|_| cause.is_none() && task.state == TaskState::Done.as_str())
                .cloned(),
            short_link: cause
                .is_none()
                .then_some(self.settings.as_ref())
                .flatten()
                .and_then(|settings| short_link(settings, LinkKind::Task, &task.link_token)),
            goal: None,
        })
    }

    fn agent_actor(
        &self,
        row: &change::Model,
        id: Uuid,
        sponsor: Option<Uuid>,
    ) -> Option<FeedActor> {
        Some(FeedActor {
            kind: "agent",
            id,
            name: self.agent_name(row.tenant_id, row.space_id, id)?,
            former: false,
            sponsor: sponsor.and_then(|id| self.person(id)),
            vendor: self
                .vendor_marks
                .get(&id)
                .map(KnowledgeProposalVendor::from),
        })
    }

    fn actor(&self, row: &change::Model, credit_person: bool) -> Option<FeedActor> {
        if row.record_kind == "goal"
            && row.subkind == "goal_ended"
            && let Some(id) = value_id(row, "agent_id")
            && Some(id) != row.actor_agent_id
        {
            let sponsor = self
                .agents
                .get(&(row.space_id, id))
                .map(|member| member.account_id);
            return self.agent_actor(row, id, sponsor);
        }
        if let Some(id) = row.actor_agent_id.filter(|_| !credit_person) {
            return self.agent_actor(row, id, row.actor_person_id);
        }
        let person = self.person(row.actor_person_id?)?;
        Some(FeedActor {
            kind: "person",
            id: person.id,
            name: person.name,
            former: person.former,
            sponsor: None,
            vendor: None,
        })
    }

    fn is_member_cancel(&self, row: &change::Model) -> bool {
        row.record_kind == "task"
            && row.subkind == "task_canceled"
            && self
                .tasks
                .get(&row.record_id)
                .is_some_and(|task| self.member_cancel_reason(task).is_some())
    }

    fn line_attribution(
        &self,
        row: &change::Model,
        text: String,
        removed: bool,
        voider: Option<Uuid>,
    ) -> (Option<FeedActor>, String) {
        if removed || self.is_member_cancel(row) {
            return (None, text);
        }
        let approval = row.subkind == "knowledge_approved"
            || (row.subkind == "knowledge_removed" && self.entry_approval_relay(row).is_some())
            || (row.subkind == "answer"
                && text.starts_with("Approved ")
                && self
                    .requests
                    .get(&row.record_id)
                    .is_some_and(|r| r.kind == "knowledge"));
        let actor = self.actor(row, approval);
        let relay = row
            .actor_agent_id
            .filter(|_| approval && actor.is_some())
            .and_then(|id| self.agent_name(row.tenant_id, row.space_id, id));
        let text = match relay {
            Some(name) => message!(
                messages,
                "core-feed-approval-relay",
                approval = MessageValue::Text(text),
                agent = MessageValue::Text(name)
            )
            .english(),
            None => text,
        };
        (
            actor,
            match voider {
                Some(id) => self.taken_back_sentence(text, id),
                None => text,
            },
        )
    }

    fn agent_name(&self, tenant: Uuid, space: Uuid, id: Uuid) -> Option<String> {
        self.words
            .visible(
                [tenant_scope(tenant), space_scope(space), record_scope(id)],
                || self.agents.get(&(space, id))?.agent_name.clone(),
            )
            .flatten()
    }

    /// An agent as a line names it: with its person to anyone else, while that person has a name.
    fn agent_for_reader(&self, tenant: Uuid, space: Uuid, id: Uuid) -> Option<String> {
        let name = self.agent_name(tenant, space, id)?;
        let sponsor = self.agents.get(&(space, id))?.account_id;
        Some(self.qualified(&name, self.person(sponsor).as_ref()))
    }

    fn qualified(&self, agent: &str, person: Option<&FeedPerson>) -> String {
        let person = person
            .filter(|person| Some(person.id) != self.reader)
            .map(|person| former_person_name(&person.name, person.former));
        qualified_agent_name(agent, person.as_deref())
    }

    fn member_cancel_reason(&self, task: &task::Model) -> Option<String> {
        if self.reader_kind == ReaderKind::SharedAgent || task.state != "canceled" {
            return None;
        }
        if task
            .cancel_words
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
        {
            return None;
        }
        if !task
            .state_reason_code
            .as_deref()
            .is_some_and(|code| code.starts_with("work_end.member_"))
        {
            return None;
        }
        let settings = self.settings.as_ref()?;
        Some(
            StoredReason::task(task)?
                .message(&settings.catalogs)
                .english(),
        )
    }

    fn person(&self, id: Uuid) -> Option<FeedPerson> {
        let row = self.people.get(&id)?;
        self.words
            .visible([tenant_scope(row.tenant_id), record_scope(id)], || {
                FeedPerson {
                    id,
                    name: row.name.clone(),
                    former: row.removed_at.is_some(),
                }
            })
    }

    fn line(
        &self,
        settings: &LibrarySettings,
        row: &change::Model,
        naming: TaskNaming,
    ) -> Option<FeedLine> {
        let mut record = FeedRecord {
            kind: row.record_kind.clone(),
            id: row.record_id.to_string(),
            key: None,
            path: None,
            version: None,
            short_link: None,
        };
        let removed = self.words.cause(scopes(row)).is_some();
        let (kind, text, named_agent) =
            self.line_body(settings, row, &mut record, (removed, naming))?;
        let voider = (!removed).then(|| self.voider(row)).flatten();
        let (actor, text) = self.line_attribution(row, text, removed, voider);
        let text_names_actor = self.web
            && actor
                .as_ref()
                .is_some_and(|actor| actor.kind == "agent" && Some(actor.id) == named_agent);
        let (from, to) = self.feed_transfer(row, removed);
        Some(FeedLine {
            kind,
            actor,
            text,
            text_names_actor: text_names_actor.then_some(true),
            at: wire_time(row.event_time.to_utc()),
            records: vec![record],
            counts: BTreeMap::from([(row.subkind.clone(), 1)]),
            changes: vec![row.change_id],
            folded: Vec::new(),
            request: self.feed_ask(row, kind, removed),
            result: voider
                .is_none()
                .then(|| self.feed_result(row, removed))
                .flatten(),
            label_count: None,
            failure_reason: self.feed_failure_reason(row, removed),
            from,
            to,
            measure: self.feed_measure(row, removed),
        })
    }

    fn line_body(
        &self,
        settings: &LibrarySettings,
        row: &change::Model,
        record: &mut FeedRecord,
        (removed, naming): (bool, TaskNaming),
    ) -> Option<(&'static str, String, Option<Uuid>)> {
        match row.record_kind.as_str() {
            "task" => {
                let (kind, text) = self.task_words(row, record, removed, naming)?;
                Some((kind, text, None))
            }
            "knowledge" => Some((
                "knowledge",
                self.knowledge_words(row, record, removed)?,
                None,
            )),
            "goal" => {
                let (kind, text) = self.goal_words(row, record, removed)?;
                Some((kind, text, None))
            }
            "check" => {
                let (text, named_agent) = self.check_words(row, record, removed)?;
                Some(("check", text, named_agent))
            }
            "request" => self.request_words(row, record, (removed, settings), naming),
            "agent" => Some((
                "people",
                self.agent_line(row, removed)?,
                Some(row.record_id),
            )),
            "person" => Some(("people", self.person_line(row, removed)?, None)),
            _ => Some(("people", "Removed".into(), None)),
        }
    }

    fn feed_ask(&self, row: &change::Model, kind: &str, removed: bool) -> Option<FeedAsk> {
        if !self.web || removed || kind != "request_opened" {
            return None;
        }
        let request = self.requests.get(&row.record_id)?;
        if request.status != "pending" {
            return None;
        }
        let ask_kind = if request.kind == "goal_proposal" {
            "goal_proposal"
        } else {
            request_wire_kind(request)
        };
        Some(FeedAsk {
            kind: ask_kind.into(),
            blocking: request_blocking(request),
            question: self.request_question(row, request),
        })
    }

    fn request_question(&self, row: &change::Model, request: &request::Model) -> Option<String> {
        if self.reader_kind == ReaderKind::SharedAgent || self.words.cause(scopes(row)).is_some() {
            return None;
        }
        if matches!(
            request.kind.as_str(),
            "agent_join" | "knowledge" | "ownership" | "goal_proposal" | "goal_change" | "result"
        ) {
            return None;
        }
        request
            .prompt
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    }

    fn feed_failure_reason(&self, row: &change::Model, removed: bool) -> Option<String> {
        (self.web && !removed)
            .then(|| self.quoted_failure_reason(row))
            .flatten()
            .filter(|reason| !reason.trim().is_empty())
    }

    fn feed_transfer(
        &self,
        row: &change::Model,
        removed: bool,
    ) -> (Option<FeedPerson>, Option<FeedPerson>) {
        if !self.web || removed || row.record_kind != "goal" || row.subkind != "goal_passed_on" {
            return (None, None);
        }
        (
            value_id(row, "previous_owner").and_then(|id| self.person(id)),
            value_id(row, "owner").and_then(|id| self.person(id)),
        )
    }

    fn feed_measure(&self, row: &change::Model, removed: bool) -> Option<FeedMeasure> {
        if !self.web || removed || row.record_kind != "check" || row.subkind != "check_reading" {
            return None;
        }
        let (_, finding, wording) = self.resolve_check(row)?;
        if self.words.cause([record_scope(finding.id)]).is_some() {
            return None;
        }
        let reading = finding_reading(finding)?;
        let target = check_target(wording).ok()??;
        Some(FeedMeasure { reading, target })
    }

    fn feed_result(&self, row: &change::Model, removed: bool) -> Option<FeedResult> {
        if !self.web || row.record_kind != "task" {
            return None;
        }
        let delivery = row.subkind == "result_delivered";
        (delivery || verdict_kind(row).is_some()).then(|| FeedResult {
            headline: row
                .version_id
                .filter(|_| delivery && !removed)
                .and_then(|id| self.result_headline(id))
                .map(str::to_owned),
            removed,
            file: row
                .version_id
                .filter(|_| delivery && !removed)
                .and_then(|id| self.result_files.get(&id))
                .cloned(),
        })
    }

    fn result_headline(&self, id: Uuid) -> Option<&str> {
        self.results
            .get(&id)
            .and_then(|result| result.headline.as_deref())
            .filter(|headline| !headline.trim().is_empty())
    }

    fn agent_line(&self, row: &change::Model, removed: bool) -> Option<String> {
        if removed {
            return Some(removed_member_sentence(&row.subkind).into());
        }
        let name = self.agent_for_reader(row.tenant_id, row.space_id, row.record_id)?;
        let by_other = row.actor_agent_id != Some(row.record_id)
            && (row.actor_person_id.is_some() || row.actor_agent_id.is_some());
        Some(member_sentence(&row.subkind, Some(&name), by_other))
    }

    fn person_line(&self, row: &change::Model, removed: bool) -> Option<String> {
        if removed {
            return Some(removed_member_sentence(&row.subkind).into());
        }
        let person = self.person(row.record_id)?;
        let name = former_person_name(&person.name, person.former);
        let left = row.values.get("left").and_then(Value::as_bool) == Some(true);
        let self_actor = row.actor_agent_id.is_none() && row.actor_person_id == Some(row.record_id);
        let shown = (!self_actor).then_some(name.as_str());
        Some(member_sentence(&row.subkind, shown, !self_actor && !left))
    }

    fn task_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
        naming: TaskNaming,
    ) -> Option<(&'static str, String)> {
        let task = self.tasks.get(&row.record_id)?;
        record.id = encode_task_id(task.random_id);
        record.key = Some(format_key(KeyKind::Task, task.number));
        record.short_link = (!removed)
            .then_some(self.settings.as_ref())
            .flatten()
            .and_then(|settings| short_link(settings, LinkKind::Task, &task.link_token));
        let kind = if row.subkind == "task_started" {
            "live_view"
        } else {
            "task_ended"
        };
        record.version = row.version_number;
        let words = if removed {
            removed_task_sentence(&row.subkind).into()
        } else {
            self.live_task_sentence(row, task, naming)
        };
        Some((kind, words))
    }

    fn live_task_sentence(
        &self,
        row: &change::Model,
        task: &task::Model,
        naming: TaskNaming,
    ) -> String {
        if let Some((id, version)) = row.version_id.zip(row.version_number) {
            return self.task_result_sentence(row, task, naming, (id, version));
        }
        match row.subkind.as_str() {
            "task_started" | "task_ended" if naming == TaskNaming::Named => message!(
                messages,
                "core-feed-task-work-named",
                state = MessageValue::Text(row.subkind.clone()),
                title = MessageValue::Text(task.title.clone())
            )
            .english(),
            "task_started" => "Started working".into(),
            "task_ended" => "Stopped working".into(),
            "task_failed" => {
                self.task_end_sentence(row, task, naming, self.quoted_failure_reason(row))
            }
            "task_canceled" => {
                let reason = (self.reader_kind != ReaderKind::SharedAgent)
                    .then(|| {
                        self.member_cancel_reason(task).or_else(|| {
                            task.cancel_words
                                .as_deref()
                                .filter(|text| !text.trim().is_empty())
                                .map(str::to_owned)
                        })
                    })
                    .flatten();
                self.task_end_sentence(row, task, naming, reason)
            }
            _ => task.title.clone(),
        }
    }

    fn task_result_sentence(
        &self,
        row: &change::Model,
        task: &task::Model,
        naming: TaskNaming,
        (id, version): (Uuid, i64),
    ) -> String {
        if let Some(verdict) = verdict_kind(row) {
            let verb = match row.subkind.as_str() {
                "verdict_accepted" => "Accepted",
                "verdict_declined" => "Declined",
                _ => "Returned",
            };
            let reason = self.verdict_reason(row, id, verdict);
            return match naming {
                TaskNaming::Bare => reason.map_or_else(
                    || format!("{verb} v{version}"),
                    |reason| format!("{verb} v{version} · {reason}"),
                ),
                TaskNaming::Named => message!(
                    messages,
                    "core-feed-task-verdict-named",
                    verb = MessageValue::Text(verb.into()),
                    version = MessageValue::Text(version.to_string()),
                    title = MessageValue::Text(task.title.clone()),
                    has_reason =
                        MessageValue::Text(if reason.is_some() { "yes" } else { "no" }.into()),
                    reason = MessageValue::Text(reason.unwrap_or_default())
                )
                .english(),
            };
        }
        let headline = self.result_headline(id);
        match naming {
            TaskNaming::Bare => headline.map_or_else(
                || "Delivered a result".into(),
                |headline| format!("Delivered {headline}"),
            ),
            TaskNaming::Named => message!(
                messages,
                "core-feed-task-delivered-named",
                title = MessageValue::Text(task.title.clone()),
                has_headline =
                    MessageValue::Text(if headline.is_some() { "yes" } else { "no" }.into()),
                headline = MessageValue::Text(headline.unwrap_or_default().to_owned())
            )
            .english(),
        }
    }

    fn task_end_sentence(
        &self,
        row: &change::Model,
        task: &task::Model,
        naming: TaskNaming,
        reason: Option<String>,
    ) -> String {
        let failed = row.subkind == "task_failed";
        match naming {
            TaskNaming::Bare => reason.map_or_else(
                || if failed { "Task failed" } else { "Canceled" }.into(),
                |reason| format!("{} · {reason}", if failed { "Failed" } else { "Canceled" }),
            ),
            TaskNaming::Named => message!(
                messages,
                "core-feed-task-ended-named",
                state = MessageValue::Text(row.subkind.clone()),
                title = MessageValue::Text(task.title.clone()),
                has_reason = MessageValue::Text(if reason.is_some() { "yes" } else { "no" }.into()),
                reason = MessageValue::Text(reason.unwrap_or_default())
            )
            .english(),
        }
    }

    fn quoted_failure_reason(&self, row: &change::Model) -> Option<String> {
        if row.record_kind != "task"
            || row.subkind != "task_failed"
            || self.words.cause(scopes(row)).is_some()
        {
            return None;
        }
        let settings = self.settings.as_ref()?;
        let reason = StoredReason::task(self.tasks.get(&row.record_id)?)?;
        Some(reason.message(&settings.catalogs).english())
    }

    fn verdict_reason(&self, row: &change::Model, result: Uuid, kind: &str) -> Option<String> {
        let matches = self.verdicts.get(&result)?.iter().filter(|verdict| {
            verdict.space_id == row.space_id
                && verdict.verdict == kind
                && row.actor_person_id == Some(verdict.decided_by)
        });
        let mut matches = matches.filter(|verdict| {
            row.values.get("decision").is_none() || stored_decision(row) == Some(verdict.id)
        });
        let verdict = matches.next()?;
        // Rows indexed before verdict IDs were kept can only name an unambiguous verdict.
        if matches.next().is_some() {
            return None;
        }
        self.words
            .visible([record_scope(verdict.id)], || {
                verdict.reason.clone().or_else(|| {
                    verdict
                        .decline_reason
                        .as_ref()
                        .map(|reason| reason.replace('_', " "))
                })
            })
            .flatten()
    }

    fn knowledge_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        removed: bool,
    ) -> Option<String> {
        let (entry, version) = self.knowledge_version(row)?;
        record.key = Some(format_key(KeyKind::Knowledge, entry.number));
        record.version = row.version_number;
        let tombstoned = removed;
        let removed = removed || entry.deleted_at.is_some() || version.kind == "deletion";
        let names_removal = removed
            && !tombstoned
            && row.subkind == "knowledge_removed"
            && self.reader_kind != ReaderKind::SharedAgent;
        record.path = (!removed || (names_removal && self.reader_kind == ReaderKind::Person))
            .then(|| entry.path.clone());
        record.short_link = (!removed)
            .then_some(self.settings.as_ref())
            .flatten()
            .and_then(|settings| short_link(settings, LinkKind::Knowledge, &entry.link_token));
        if tombstoned
            || (removed
                && (self.reader_kind == ReaderKind::SharedAgent
                    || row.subkind == "knowledge_moved"))
        {
            return Some(removed_knowledge_sentence(&row.subkind));
        }
        let Some(title) = self.effective_title(version) else {
            return Some(removed_knowledge_sentence(&row.subkind));
        };
        Some(match row.subkind.as_str() {
            "knowledge_removed" => format!("Removed {title}"),
            "knowledge_written" => format!("Wrote {title}"),
            "knowledge_edited" => format!("Edited {title}"),
            "knowledge_moved" => message!(
                messages,
                "core-feed-knowledge-moved",
                title = MessageValue::Text(title)
            )
            .english(),
            "knowledge_restored" => format!("Restored {title}"),
            "knowledge_rule_changed" => {
                knowledge_rule_sentence(self.reader_kind, &row.values, &title)
            }
            "knowledge_approved" => {
                let place = entry_place(record.path.as_deref(), &title);
                knowledge_approved_sentence(self.reader_kind, &row.values, &place)
            }
            _ => title,
        })
    }

    fn identical_question(&self, line: &FeedLine) -> Option<(Option<Uuid>, QuestionKey)> {
        let id = Uuid::parse_str(&line.records.first()?.id).ok()?;
        let row = self.requests.get(&id)?;
        let scopes = [record_scope(id), tenant_scope(row.tenant_id)]
            .into_iter()
            .chain(row.space_id.map(space_scope));
        (line.kind == "request_opened" && row.kind == "question")
            .then(|| {
                self.words
                    .visible(scopes, || (row.waits_on, question_key(row)))
            })
            .flatten()
    }

    fn request_words(
        &self,
        row: &change::Model,
        record: &mut FeedRecord,
        (removed, settings): (bool, &LibrarySettings),
        naming: TaskNaming,
    ) -> Option<(&'static str, String, Option<Uuid>)> {
        let request = self.requests.get(&row.record_id)?;
        record.key = request
            .number
            .map(|number| format_key(KeyKind::Request, number));
        record.short_link = (!removed)
            .then(|| request_short_link(settings, &request.link_token))
            .flatten();
        let kind = match row.subkind.as_str() {
            "answer" => "answer",
            "decision_voided" => "decision_voided",
            _ => "request_opened",
        };
        let join_action = (!removed && request.kind == "agent_join")
            .then(|| self.join_action(request))
            .flatten();
        let named_agent = join_action.as_ref().and(request.requester_agent_id);
        let words = if removed {
            match kind {
                "decision_voided" => {
                    message!(messages, "core-feed-decision-voided-removed").english()
                }
                "answer" => "Answered a removed request".into(),
                _ => "Opened a removed request".into(),
            }
        } else {
            match kind {
                "decision_voided" => {
                    self.decision_voided_sentence(row, request, naming, &settings.catalogs)
                }
                "answer" => self.answer_sentence(
                    row,
                    request,
                    (join_action.as_deref(), naming),
                    &settings.catalogs,
                ),
                _ => self.request_opened_sentence(
                    row,
                    request,
                    (join_action.as_deref(), naming),
                    &settings.catalogs,
                ),
            }
        };
        Some((kind, words, named_agent))
    }

    fn entry_approval_relay(&self, row: &change::Model) -> Option<&relay::Model> {
        let relay = self.relays_by_decision.get(&stored_decision(row)?)?;
        (relay.tenant_id == row.tenant_id
            && relay.space_id == row.space_id
            && relay.operation == "approve_knowledge"
            && relay.knowledge_id == Some(row.record_id))
        .then_some(relay)
    }

    fn voider(&self, row: &change::Model) -> Option<Uuid> {
        let id = stored_decision(row)?;
        let relay = self.relays_by_decision.get(&id)?;
        (relay.tenant_id == row.tenant_id
            && relay.space_id == row.space_id
            && match row.subkind.as_str() {
                "answer" => relay.request_id == Some(row.record_id),
                "knowledge_approved" | "knowledge_removed" => {
                    self.entry_approval_relay(row).is_some()
                }
                _ => verdict_kind(row).is_some(),
            })
        .then(|| {
            relay
                .voided_by
                .or_else(|| self.expired_voiders.get(&id).copied())
        })
        .flatten()
    }

    fn taken_back_sentence(&self, answer: String, id: Uuid) -> String {
        let Some(by) = self.person(id) else {
            return message!(
                messages,
                "request-feed-taken-back-unnamed",
                answer = MessageValue::Text(answer)
            )
            .english();
        };
        message!(
            messages,
            "request-feed-taken-back",
            answer = MessageValue::Text(answer),
            name = MessageValue::Text(by.name)
        )
        .english()
    }

    fn request_opened_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        (join_action, naming): (Option<&str>, TaskNaming),
        catalogs: &lorebay_messages::Catalogs,
    ) -> String {
        let suffix = if request_blocking(request) {
            " · Blocking"
        } else {
            ""
        };
        if request.kind == "agent_join" {
            return match join_action {
                Some(action) => format!("Asked to approve {action}{suffix}"),
                None => format!("Asked for approval{suffix}"),
            };
        }
        let decoded_prompt = decode_request_prompt(request, catalogs);
        let prompt = decoded_prompt
            .as_ref()
            .map(|decoded| decoded.text.as_str())
            .filter(|text| !text.trim().is_empty());
        if request.kind == "knowledge" {
            return self.proposal_opened_sentence(row, suffix);
        }
        let goal_title = self.request_goal_title(request);
        if request.kind == "ownership" {
            let goal_label = goal_title.unwrap_or("a goal");
            return format!("Offered ownership of {goal_label}{suffix}");
        }
        if matches!(request.kind.as_str(), "goal_proposal" | "goal_change") {
            let goal_label = goal_title.unwrap_or("a goal");
            return format!("Proposed {goal_label}{suffix}");
        }
        let task_title = self
            .request_task_title(row)
            .filter(|_| naming == TaskNaming::Named);
        match request_wire_kind(request) {
            "result" => result_review_opened_sentence(request, task_title, suffix),
            "question" => match (goal_title, prompt) {
                (Some(goal), Some(prompt)) => format!("Asked about {goal} · “{prompt}”{suffix}"),
                (None, Some(prompt)) => format!("Asked “{prompt}”{suffix}"),
                (Some(goal), None) => format!("Asked about {goal}{suffix}"),
                (None, None) => format!("Asked a question{suffix}"),
            },
            "approval" => match (goal_title, prompt) {
                (Some(goal), Some(prompt)) => {
                    format!("Asked to approve {goal} · “{prompt}”{suffix}")
                }
                (None, Some(prompt)) => format!("Asked to approve “{prompt}”{suffix}"),
                (Some(goal), None) => format!("Asked to approve {goal}{suffix}"),
                (None, None) => format!("Asked for approval{suffix}"),
            },
            "achievement" => match (goal_title, prompt) {
                (Some(goal), Some(prompt)) => {
                    format!("Asked to confirm {goal} · {prompt}{suffix}")
                }
                (Some(goal), None) => format!("Asked to confirm {goal}{suffix}"),
                (None, Some(prompt)) => format!("Asked to confirm “{prompt}”{suffix}"),
                (None, None) => format!("Asked to confirm a goal{suffix}"),
            },
            _ => match prompt {
                Some(prompt) => format!("Asked “{prompt}”{suffix}"),
                None => format!("Opened a request{suffix}"),
            },
        }
    }

    fn proposal_opened_sentence(&self, row: &change::Model, suffix: &str) -> String {
        let mut titles = Vec::new();
        for id in self
            .request_proposals
            .get(&row.record_id)
            .into_iter()
            .flatten()
        {
            if let Some(title) = self.entry_title(*id, row)
                && !titles.contains(&title)
            {
                titles.push(title);
            }
        }
        if titles.len() == 1 {
            format!("Proposed {}{suffix}", titles[0])
        } else if titles.len() > 1 {
            format!(
                "Proposed {} and {} more{suffix}",
                titles[0],
                titles.len() - 1
            )
        } else {
            format!("Proposed a Knowledge change{suffix}")
        }
    }

    fn join_action(&self, request: &request::Model) -> Option<String> {
        let space_id = request.space_id?;
        let agent_id = request.requester_agent_id?;
        let agent = self.agent_for_reader(request.tenant_id, space_id, agent_id)?;
        let space = self.words.visible(
            [tenant_scope(request.tenant_id), space_scope(space_id)],
            || self.spaces.get(&space_id).cloned(),
        )??;
        Some(join_approval_action(&agent, &space))
    }

    fn title_entry(&self, knowledge_id: Uuid) -> Option<&knowledge::Model> {
        self.proposal_entries
            .get(&knowledge_id)
            .or_else(|| self.entries.get(&knowledge_id))
    }

    fn entry_title(&self, knowledge_id: Uuid, row: &change::Model) -> Option<String> {
        let entry = self.title_entry(knowledge_id)?;
        if entry.space_id != row.space_id
            || !self.history_spaces.contains(&row.space_id)
            || (entry.deleted_at.is_some() && self.reader_kind == ReaderKind::SharedAgent)
        {
            return None;
        }
        self.words
            .visible(
                [
                    tenant_scope(entry.tenant_id),
                    space_scope(entry.space_id),
                    record_scope(entry.id),
                ],
                || {
                    self.request_titles
                        .get(&(row.change_id, entry.id))
                        .and_then(|id| self.versions.get(id))
                        .and_then(|version| self.effective_title(version))
                        .or_else(|| {
                            entry
                                .latest_version
                                .is_none()
                                .then(|| resolved_display_name(entry))
                        })
                },
            )
            .flatten()
    }

    fn effective_title(&self, version: &VersionIdentity) -> Option<String> {
        let named = if version.kind == "deletion" {
            self.versions.get(self.deletion_titles.get(&version.id)?)?
        } else {
            version
        };
        self.words
            .visible([version_scope(version.id), version_scope(named.id)], || {
                named.display_name.clone().unwrap_or_else(|| {
                    derive_knowledge_title(&named.path, named.content.as_deref())
                })
            })
    }

    fn answer_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        (join_action, naming): (Option<&str>, TaskNaming),
        catalogs: &lorebay_messages::Catalogs,
    ) -> String {
        let answer = self.answer(row, request, catalogs);
        let decoded_prompt = decode_request_prompt(request, catalogs);
        let prompt = decoded_prompt
            .as_ref()
            .map(|decoded| decoded.text.as_str())
            .filter(|text| !text.trim().is_empty());
        match request.kind.as_str() {
            "question" | "blocked_goal" => match prompt {
                Some(prompt) => format!("Answered “{prompt}” · {answer}"),
                None => format!("Answered a question · {answer}"),
            },
            "result" => match self
                .request_task_title(row)
                .filter(|_| naming == TaskNaming::Named)
            {
                Some(title) => message!(
                    messages,
                    "core-feed-task-review-answered-named",
                    answer = MessageValue::Text(answer),
                    version = MessageValue::Text(request.target_version.to_string()),
                    title = MessageValue::Text(title.to_owned())
                )
                .english(),
                None => format!("{answer} v{}", request.target_version),
            },
            "knowledge" => self.knowledge_answer_sentence(row, request, &answer),
            "agent_join" => match join_action {
                Some(action) => format!("{answer} {action}"),
                None => format!("{answer} a request"),
            },
            "approval" => self.approval_answer_sentence(row, request, prompt, catalogs),
            "goal_proposal" => self.goal_proposal_answer_sentence(row, request, &answer),
            _ => self.default_answer_sentence(request, &answer, prompt),
        }
    }

    fn default_answer_sentence(
        &self,
        request: &request::Model,
        answer: &str,
        prompt: Option<&str>,
    ) -> String {
        let goal = request
            .goal_id
            .and_then(|id| self.goals.get(&id))
            .filter(|goal| self.words.cause([record_scope(goal.id)]).is_none())
            .map(|goal| goal.title.as_str());
        let title = if matches!(
            request.kind.as_str(),
            "ownership" | "goal_proposal" | "goal_change"
        ) {
            goal
        } else {
            goal.or(prompt)
        };
        match title {
            Some(title) if answer == "Not yet" => format!("Not yet · {title}"),
            Some(title) => format!("{answer} {title}"),
            None => format!("{answer} a request"),
        }
    }

    fn knowledge_answer_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        answer: &str,
    ) -> String {
        match self.proposal_title(row, request).as_deref() {
            Some(title) if answer == "Approved" || answer == "Dismissed" => {
                format!("{answer} {title}")
            }
            Some(title) if answer == "Declined" => format!("Declined {title}"),
            Some(title) => format!("Declined {title} · {answer}"),
            None if answer == "Approved" || answer == "Dismissed" => {
                format!("{answer} a Knowledge proposal")
            }
            None if answer == "Declined" => "Declined a Knowledge proposal".into(),
            None => format!("Declined a Knowledge proposal · {answer}"),
        }
    }

    fn approval_answer_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        prompt: Option<&str>,
        catalogs: &lorebay_messages::Catalogs,
    ) -> String {
        let (verdict, words) = self.request_answer(row, request, catalogs);
        let words = words.filter(|text| !text.trim().is_empty());
        match (prompt, words) {
            (Some(prompt), Some(words)) => message!(
                messages,
                "core-feed-approval-decided-words",
                verdict = MessageValue::Text(verdict),
                prompt = MessageValue::Text(prompt.to_owned()),
                words = MessageValue::Text(words)
            )
            .english(),
            (Some(prompt), None) => message!(
                messages,
                "core-feed-approval-decided",
                verdict = MessageValue::Text(verdict),
                prompt = MessageValue::Text(prompt.to_owned())
            )
            .english(),
            (None, Some(words)) => message!(
                messages,
                "core-feed-approval-decided-plain-words",
                verdict = MessageValue::Text(verdict),
                words = MessageValue::Text(words)
            )
            .english(),
            (None, None) => message!(
                messages,
                "core-feed-request-answered-plain",
                verb = MessageValue::Text(verdict)
            )
            .english(),
        }
    }

    fn goal_proposal_answer_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        answer: &str,
    ) -> String {
        let title = self.request_goal_title(request);
        let voided = stored_decision(row).is_some_and(|id| request.decision_id != Some(id));
        let declined = !voided && request.resolution_decision.as_deref() == Some("decline_goal");
        let reason = declined
            .then_some(request.resolution_text.as_deref())
            .flatten()
            .filter(|text| !text.trim().is_empty());
        match (title, declined, reason) {
            (Some(title), true, Some(reason)) => message!(
                messages,
                "core-feed-goal-declined-reason",
                title = MessageValue::Text(title.to_owned()),
                reason = MessageValue::Text(reason.to_owned())
            )
            .english(),
            (Some(title), true, None) => message!(
                messages,
                "core-feed-goal-declined",
                title = MessageValue::Text(title.to_owned())
            )
            .english(),
            (None, true, _) => message!(messages, "core-feed-goal-declined-plain").english(),
            (Some(title), false, _) => message!(
                messages,
                "core-feed-request-answered",
                verb = MessageValue::Text(answer.to_owned()),
                title = MessageValue::Text(title.to_owned())
            )
            .english(),
            (None, false, _) => message!(
                messages,
                "core-feed-request-answered-plain",
                verb = MessageValue::Text(answer.to_owned())
            )
            .english(),
        }
    }

    fn request_goal_title(&self, request: &request::Model) -> Option<&str> {
        request
            .goal_id
            .and_then(|id| self.goals.get(&id))
            .filter(|goal| self.words.cause([record_scope(goal.id)]).is_none())
            .map(|goal| goal.title.as_str())
    }

    fn request_task_title(&self, row: &change::Model) -> Option<&str> {
        (row.outermost_kind.as_deref() == Some("task"))
            .then_some(row.outermost_id)
            .flatten()
            .and_then(|id| self.tasks.get(&id))
            .filter(|task| task.space_id == row.space_id)
            .map(|task| task.title.as_str())
    }

    fn decision_voided_sentence(
        &self,
        row: &change::Model,
        request: &request::Model,
        naming: TaskNaming,
        catalogs: &lorebay_messages::Catalogs,
    ) -> String {
        let operation = stored_decision(row)
            .and_then(|id| self.relays_by_decision.get(&id))
            .filter(|relay| {
                relay.tenant_id == request.tenant_id && relay.request_id == Some(request.id)
            })
            .map(|relay| relay.operation.as_str());
        let noun = decision_noun((&request.kind, request.reverses_decision), operation).english();
        let knowledge_title = (request.kind == "knowledge")
            .then(|| self.proposal_title(row, request))
            .flatten();
        let decoded_prompt = decode_request_prompt(request, catalogs);
        let prompt = decoded_prompt
            .as_ref()
            .map(|decoded| decoded.text.as_str())
            .filter(|text| !text.trim().is_empty());
        let title = if request.kind == "knowledge" {
            knowledge_title.as_deref()
        } else if matches!(
            request.kind.as_str(),
            "ownership" | "goal_proposal" | "goal_change"
        ) {
            self.request_goal_title(request)
        } else if request.kind == "result" && naming == TaskNaming::Named {
            self.request_task_title(row).or(prompt)
        } else {
            self.request_goal_title(request).or(prompt)
        };
        match title {
            Some(title) => message!(
                messages,
                "core-feed-decision-voided",
                noun = MessageValue::Text(noun),
                title = MessageValue::Text(title.to_owned())
            )
            .english(),
            None => message!(
                messages,
                "core-feed-decision-voided-plain",
                noun = MessageValue::Text(noun)
            )
            .english(),
        }
    }

    fn proposal_title(&self, row: &change::Model, request: &request::Model) -> Option<String> {
        let (knowledge_id, _) = self.proposal_title_target(row, request)?;
        self.entry_title(knowledge_id, row)
    }

    fn proposal_title_target(
        &self,
        row: &change::Model,
        request: &request::Model,
    ) -> Option<(Uuid, Option<i64>)> {
        let id = stored_decision(row)?;
        let relay = self.relays_by_decision.get(&id).filter(|relay| {
            relay.tenant_id == request.tenant_id && relay.request_id == Some(request.id)
        });
        let knowledge_id = self
            .proposals_by_decision
            .get(&id)
            .filter(|proposal| proposal.request_id == request.id)
            .map(|proposal| proposal.knowledge_id)
            .or_else(|| {
                let relay = relay?;
                relay
                    .knowledge_id
                    .or_else(|| self.relay_proposals.get(&relay.proposal_id?).copied())
            })?;
        Some((knowledge_id, relay.and_then(|relay| relay.version)))
    }

    fn answer(
        &self,
        row: &change::Model,
        request: &request::Model,
        catalogs: &lorebay_messages::Catalogs,
    ) -> String {
        let decision = stored_decision(row);
        let proposal = decision.and_then(|id| {
            self.proposals_by_decision
                .get(&id)
                .filter(|proposal| proposal.request_id == request.id)
        });
        if let Some(proposal) = proposal {
            let reason = self
                .words
                .visible(proposal_scopes(proposal), || {
                    let code = proposal
                        .decline_reason
                        .as_deref()
                        .and_then(|code| DeclineReason::try_from(code).ok());
                    let path = proposal
                        .decline_duplicate_of
                        .and_then(|id| self.duplicates.get(&id).map(String::as_str));
                    format_decline_reason(code, path, proposal.reject_reason.as_deref())
                })
                .flatten();
            return knowledge_decision_outcome(&proposal.status, reason.as_deref()).1;
        }
        let (label, words) = self.request_answer(row, request, catalogs);
        words.unwrap_or(label)
    }

    fn request_answer(
        &self,
        row: &change::Model,
        request: &request::Model,
        catalogs: &lorebay_messages::Catalogs,
    ) -> (String, Option<String>) {
        stored_decision(row)
            .filter(|id| request.decision_id != Some(*id))
            .and_then(|id| self.relays_by_decision.get(&id))
            .filter(|relay| {
                relay.tenant_id == request.tenant_id && relay.request_id == Some(request.id)
            })
            .map_or_else(
                || {
                    (
                        decision_label(request).to_owned(),
                        own_words(request, catalogs),
                    )
                },
                |relay| (relay_outcome(request, relay, catalogs), None),
            )
    }
}

fn stored_decision(row: &change::Model) -> Option<Uuid> {
    row.values.get("decision")?.as_str()?.parse().ok()
}

fn readable_task_id(row: &change::Model) -> Option<Uuid> {
    match row.record_kind.as_str() {
        "task" => Some(row.record_id),
        "request" if row.outermost_kind.as_deref() == Some("task") => row.outermost_id,
        _ => None,
    }
}

fn result_review_opened_sentence(
    request: &request::Model,
    title: Option<&str>,
    suffix: &str,
) -> String {
    match title {
        Some(title) => message!(
            messages,
            "core-feed-task-review-opened-named",
            version = MessageValue::Text(request.target_version.to_string()),
            title = MessageValue::Text(title.to_owned()),
            suffix = MessageValue::Text(suffix.to_owned())
        )
        .english(),
        None => format!("Asked for review of v{}{suffix}", request.target_version),
    }
}

fn proposal_decisions(
    query: sea_orm::Select<proposal::Entity>,
) -> sea_orm::Selector<sea_orm::SelectModel<ProposalDecision>> {
    use proposal::Column as P;
    query
        .select_only()
        .columns([
            P::Id,
            P::DecisionId,
            P::RequestId,
            P::KnowledgeId,
            P::Status,
            P::DeclineReason,
            P::DeclineDuplicateOf,
            P::RejectReason,
        ])
        .into_model()
}

fn version_identities(
    query: sea_orm::Select<version::Entity>,
) -> sea_orm::Selector<sea_orm::SelectModel<VersionIdentity>> {
    use version::Column as V;
    query
        .select_only()
        .columns([
            V::Id,
            V::KnowledgeId,
            V::Version,
            V::Kind,
            V::Path,
            V::DisplayName,
            V::Content,
        ])
        .into_model()
}

fn deletion_title_pick(version: &VersionIdentity) -> TitlePick {
    (
        version.knowledge_id,
        TitleVersion::BeforeDeletion(version.version),
    )
}

async fn title_version_ids(
    access: &FeedAccess<'_>,
    picks: impl Iterator<Item = TitlePick>,
) -> Result<HashMap<TitlePick, Uuid>, FeedError> {
    let picks = picks
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut ids = HashMap::new();
    for chunk in picks.chunks(RESULT_BATCH) {
        let position = Alias::new("pick");
        let mut queries = (0_i64..).zip(chunk).map(|(index, &pick)| {
            Query::select()
                .expr_as(Expr::val(index), position.clone())
                .expr(title_version_query(access.tenant, pick))
                .take()
        });
        let Some(mut query) = queries.next() else {
            continue;
        };
        query
            .unions(queries.map(|query| (UnionType::All, query)))
            .order_by(position, Order::Asc);
        for (pick, row) in chunk.iter().zip(access.tx.query_all(&query).await?) {
            if let Some(id) = row.try_get_by_index::<Option<Uuid>>(1)? {
                ids.insert(*pick, id);
            }
        }
    }
    Ok(ids)
}

fn title_version_query(tenant: Uuid, (entry, pick): TitlePick) -> Expr {
    use version::Column as V;
    let mut query = Query::select();
    query
        .column(V::Id)
        .from(version::Entity)
        .and_where(V::TenantId.eq(tenant))
        .and_where(V::KnowledgeId.eq(entry))
        .limit(1);
    let scalar = |query: SelectStatement| Expr::SubQuery(None, Box::new(query.into()));
    match pick {
        TitleVersion::At(at) => {
            let first = query
                .clone()
                .order_by(V::CreatedAt, Order::Asc)
                .order_by(V::Version, Order::Asc)
                .take();
            let latest = query
                .and_where(V::CreatedAt.lte(at))
                .order_by(V::CreatedAt, Order::Desc)
                .order_by(V::Version, Order::Desc)
                .take();
            Func::coalesce([scalar(latest), scalar(first)]).into()
        }
        TitleVersion::Exact(number) => scalar(query.and_where(V::Version.eq(number)).take()),
        TitleVersion::BeforeDeletion(number) => scalar(
            query
                .and_where(V::Version.lt(number))
                .and_where(V::Kind.eq("content"))
                .order_by(V::Version, Order::Desc)
                .take(),
        ),
    }
}

type FeedRequests = (HashMap<Uuid, request::Model>, HashMap<Uuid, Uuid>);

async fn load_requests(
    access: &FeedAccess<'_>,
    ids: impl Iterator<Item = Uuid>,
) -> Result<FeedRequests, FeedError> {
    let requests = load!(access.tx, access.tenant, ids, request, Id);
    if requests.is_empty() {
        return Ok(FeedRequests::default());
    }
    let now = live_database_now(access.tx).await?;
    let mut effective = Vec::with_capacity(requests.len());
    let mut voiders = HashMap::new();
    for chunk in requests.chunks(200) {
        let ids: Vec<_> = chunk.iter().map(|row| row.id).collect();
        let (holds, picks) = project_picks(access.tx, &ids, now).await?;
        voiders.extend(expired_voids(&holds, &picks));
        effective.extend(computed_requests(access.tx, chunk, &holds, &picks).await?);
    }
    let mut erase_titles = erase_request_titles(
        access.tx,
        (access.state.caller_policy(), access.caller),
        access.tenant,
        &effective,
    )
    .await?;
    for row in &mut effective {
        let party = is_party(access.caller, row);
        withhold_change_words(row, party);
        if let Some(title) = erase_titles.remove(&row.id) {
            row.prompt = Some(title);
        }
    }
    Ok((by_id!(effective), voiders))
}

fn agent_pairs<'a>(
    rows: impl Iterator<Item = &'a change::Model>,
    requests: &HashMap<Uuid, request::Model>,
) -> Vec<(Uuid, Uuid)> {
    rows.flat_map(|row| {
        let record = (row.record_kind == "agent").then_some((row.space_id, row.record_id));
        let actor = row.actor_agent_id.map(|id| (row.space_id, id));
        let agent = value_id(row, "agent_id").map(|id| (row.space_id, id));
        record.into_iter().chain(actor).chain(agent)
    })
    .chain(requests.values().filter_map(|row| {
        (row.kind == "agent_join").then_some((row.space_id?, row.requester_agent_id?))
    }))
    .collect()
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

async fn load_vendor_marks(
    access: &FeedAccess<'_>,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, AgentVendorMark>, FeedError> {
    let ids = ids.collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let now = access.state.read_time();
    let mut marks = HashMap::new();
    for batch in ids.chunks(200) {
        marks.extend(
            access
                .state
                .agent_vendor_marks(access.tx, access.tenant, batch, now)
                .await
                .map_err(FeedError::Internal)?,
        );
    }
    Ok(marks)
}

async fn load_reader_verdicts<'a>(
    access: &FeedAccess<'_>,
    reader_kind: ReaderKind,
    rows: impl Iterator<Item = &'a change::Model>,
) -> Result<HashMap<Uuid, Vec<verdict::Model>>, DbErr> {
    if reader_kind == ReaderKind::SharedAgent {
        return Ok(HashMap::new());
    }
    load_verdicts(access, rows).await
}

async fn load_verdicts<'a>(
    access: &FeedAccess<'_>,
    rows: impl Iterator<Item = &'a change::Model>,
) -> Result<HashMap<Uuid, Vec<verdict::Model>>, DbErr> {
    let mut ids = Vec::new();
    let mut legacy = Vec::new();
    for row in rows.filter(|row| verdict_kind(row).is_some()) {
        if let Some(id) = stored_decision(row) {
            ids.push(id);
        } else if row.values.get("decision").is_none() {
            legacy.extend(row.version_id);
        }
    }
    let repo = TaskVerdictRepository::builder()
        .connection(access.tx)
        .build();
    let mut verdicts = HashMap::<_, Vec<_>>::new();
    for row in repo
        .by_ids(&ids)
        .await?
        .into_iter()
        .chain(repo.for_results(&legacy).await?)
    {
        let matches = verdicts.entry(row.task_result_id).or_default();
        if !matches
            .iter()
            .any(|known: &verdict::Model| known.id == row.id)
        {
            matches.push(row);
        }
    }
    Ok(verdicts)
}

pub(super) fn tenant_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Tenant,
        id,
    }
}

pub(super) fn space_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Space,
        id,
    }
}

fn actor_scopes(row: &change::Model) -> impl Iterator<Item = Scope> {
    row.actor_person_id
        .into_iter()
        .chain(row.actor_agent_id)
        .map(record_scope)
}

fn proposal_scopes(row: &ProposalDecision) -> [Scope; 2] {
    [record_scope(row.id), record_scope(row.knowledge_id)]
}

fn record_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Record,
        id,
    }
}

fn version_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Version,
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

fn removed_member_sentence(subkind: &str) -> &'static str {
    if subkind == "member_joined" {
        "A removed member joined"
    } else {
        "A removed member left"
    }
}

fn member_sentence(subkind: &str, name: Option<&str>, by_other: bool) -> String {
    match (subkind, name) {
        ("member_joined", Some(name)) => format!("{name} joined"),
        ("member_joined", None) => "Joined".into(),
        (_, Some(name)) if by_other => format!("{name} was removed"),
        (_, Some(name)) => format!("{name} left"),
        (_, None) => "Left".into(),
    }
}

fn removed_task_sentence(subkind: &str) -> &'static str {
    match subkind {
        "task_started" => "Started a removed task",
        "task_ended" => "Stopped working on a removed task",
        "result_delivered" => "Delivered a removed result",
        "verdict_accepted" => "Accepted a removed result",
        "verdict_declined" => "Declined a removed result",
        "task_returned" => "Returned a removed result",
        "task_failed" => "A removed task failed",
        "task_canceled" => "Canceled a removed task",
        _ => "Removed",
    }
}

fn rule_flags(values: &Value) -> (Option<bool>, Option<bool>) {
    let before = values
        .get("before")
        .and_then(|value| value.get("rule"))
        .and_then(Value::as_bool);
    let after = values
        .get("after")
        .and_then(|value| value.get("rule"))
        .and_then(Value::as_bool);
    (before, after)
}

fn knowledge_rule_sentence(reader: ReaderKind, values: &Value, title: &str) -> String {
    if reader != ReaderKind::Person {
        match rule_flags(values) {
            (Some(false), Some(true)) => return format!("Added rule {title}"),
            (Some(true), Some(false)) => return format!("Removed rule {title}"),
            _ => {}
        }
    }
    format!("Changed rule {title}")
}

// An entry's own name says little without its folders.
fn entry_place(path: Option<&str>, title: &str) -> String {
    let folders = path.into_iter().flat_map(|path| path.rsplit('/').skip(1));
    let mut names: Vec<_> = folders.map(derive_knowledge_display_name).collect();
    names.reverse();
    names.push(title.to_owned());
    names.join(" › ")
}

fn knowledge_approved_sentence(reader: ReaderKind, values: &Value, title: &str) -> String {
    let agent = reader != ReaderKind::Person;
    match values.get("action").and_then(Value::as_str) {
        Some("create") if agent => format!("Approved new {title}"),
        Some("change") => {
            let rule = match rule_flags(values) {
                (Some(false), Some(true)) if agent => ", now a rule",
                (Some(true), Some(false)) if agent => ", no longer a rule",
                _ => "",
            };
            format!("Approved a change to {title}{rule}")
        }
        _ => format!("Approved {title}"),
    }
}

fn removed_knowledge_sentence(subkind: &str) -> String {
    match subkind {
        "knowledge_written" => "Wrote a removed Knowledge entry".into(),
        "knowledge_edited" => "Edited a removed Knowledge entry".into(),
        "knowledge_moved" => message!(messages, "core-feed-knowledge-moved-removed").english(),
        "knowledge_removed" => "Removed a Knowledge entry".into(),
        "knowledge_restored" => "Restored a removed Knowledge entry".into(),
        "knowledge_rule_changed" => "Changed a removed rule".into(),
        "knowledge_approved" => "Approved a removed Knowledge entry".into(),
        _ => "Removed Knowledge entry".into(),
    }
}

fn render_card(
    state: &LibraryState,
    records: &Records,
    space: &FeedSpace,
    card: &card::Model,
    rows: &[change::Model],
) -> Option<FeedCard> {
    let scopes = [tenant_scope(card.tenant_id), space_scope(card.space_id)];
    let identity = records.words.identity(space.identity.clone(), scopes);
    let record = records
        .task_anchor(card)
        .or_else(|| records.goal_anchor(card))
        .unwrap_or_else(|| FeedAnchor {
            kind: "space".into(),
            id: identity.id.to_string(),
            key: None,
            title: identity.name.clone(),
            state: None,
            review: None,
            short_link: records
                .words
                .cause(scopes)
                .is_none()
                .then(|| short_link(state.settings(), LinkKind::Space, &space.token))
                .flatten(),
            goal: None,
        });
    let naming = if record.kind == "task" {
        TaskNaming::Bare
    } else {
        TaskNaming::Named
    };
    let mut lines = card_lines(state.settings(), records, rows, naming);
    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|line| line.kind != "goal_update");
    if records.latest_goal_cards.get(&card.anchor_id) == Some(&card.id)
        && let Some(text) = records.missed_updates.get(&card.anchor_id)
    {
        lines.push(missed_update_line(text.clone(), card.last_at.to_utc()));
    }
    Some(FeedCard {
        id: card.id,
        requested_ids: Vec::new(),
        space: identity,
        record,
        newest_at: wire_time(rows.first()?.event_time.to_utc()),
        first_at: wire_time(rows.last()?.event_time.to_utc()),
        count: rows.len(),
        lines,
    })
}

fn missed_update_line(text: String, at: chrono::DateTime<chrono::Utc>) -> FeedLine {
    FeedLine {
        kind: "live_view",
        actor: None,
        text,
        text_names_actor: None,
        at: wire_time(at),
        records: Vec::new(),
        counts: BTreeMap::new(),
        changes: Vec::new(),
        folded: Vec::new(),
        request: None,
        result: None,
        label_count: None,
        failure_reason: None,
        from: None,
        to: None,
        measure: None,
    }
}

fn card_lines(
    settings: &LibrarySettings,
    records: &Records,
    rows: &[change::Model],
    naming: TaskNaming,
) -> Vec<FeedLine> {
    let failure_reasons = rows
        .iter()
        .filter(|row| records.quoted_failure_reason(row).is_some())
        .map(|row| row.change_id)
        .collect::<HashSet<_>>();
    let pairs = rows
        .iter()
        .filter_map(|row| Some((row, records.line(settings, row, naming)?)))
        .collect();
    fold(records, fold_decisions(pairs), &failure_reasons)
}

fn fold_decisions(pairs: Vec<(&change::Model, FeedLine)>) -> Vec<FeedLine> {
    let answer_decisions = pairs
        .iter()
        .filter(|(row, _)| row.subkind == "answer")
        .filter_map(|(row, _)| stored_decision(row))
        .collect::<HashSet<_>>();
    let mut lines: Vec<FeedLine> = Vec::with_capacity(pairs.len());
    let mut by_decision: HashMap<Uuid, usize> = HashMap::new();
    for (row, mut line) in pairs {
        let verdict = verdict_kind(row).is_some();
        let paired = verdict || matches!(row.subkind.as_str(), "knowledge_approved" | "answer");
        let Some(decision) =
            stored_decision(row).filter(|id| paired && answer_decisions.contains(id))
        else {
            lines.push(line);
            continue;
        };
        let Some(&idx) = by_decision.get(&decision) else {
            by_decision.insert(decision, lines.len());
            lines.push(line);
            continue;
        };
        let prior = &mut lines[idx];
        if row.subkind == "knowledge_approved" {
            prior.text.clone_from(&line.text);
        } else if prior.counts.contains_key("knowledge_approved") {
            line.text.clone_from(&prior.text);
            mem::swap(prior, &mut line);
        } else if verdict {
            mem::swap(prior, &mut line);
        }
        merge_into(prior, line);
    }
    lines
}

fn merge_into(target: &mut FeedLine, extra: FeedLine) {
    for (kind, count) in extra.counts {
        *target.counts.entry(kind).or_default() += count;
    }
    for record in extra.records {
        if !target.records.contains(&record) {
            target.records.push(record);
        }
    }
    target.changes.extend(extra.changes);
}

fn fold(records: &Records, lines: Vec<FeedLine>, failure_reasons: &HashSet<Uuid>) -> Vec<FeedLine> {
    let lines = fold_versions(lines);
    let lines = group(
        lines,
        |line| records.identical_question(line),
        |lines| {
            let count = lines.len();
            let text = format!("{count} identical questions");
            vec![combine(
                lines,
                text,
                records.web.then_some(count),
                None,
                None,
            )]
        },
    );
    let lines = fold_readings(lines);
    fold_agent_changes(records, lines, failure_reasons)
}

fn fold_versions(lines: Vec<FeedLine>) -> Vec<FeedLine> {
    group(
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
            vec![combine(lines, text, None, None, None)]
        },
    )
}

fn fold_agent_changes(
    records: &Records,
    lines: Vec<FeedLine>,
    failure_reasons: &HashSet<Uuid>,
) -> Vec<FeedLine> {
    group(
        lines,
        |line| {
            if keeps_words(line, failure_reasons) {
                return None;
            }
            line.actor
                .as_ref()
                .filter(|actor| actor.kind == "agent")
                .map(|actor| actor.id)
        },
        |lines| {
            let name = lines[0].actor.as_ref().map_or_else(String::new, |actor| {
                records.qualified(&actor.name, actor.sponsor.as_ref())
            });
            let count: usize = lines.iter().map(|line| line.changes.len()).sum();
            let text = format!("{name} · {count} changes");
            vec![combine(
                lines,
                text,
                records.web.then_some(count),
                records.web.then_some(true),
                None,
            )]
        },
    )
}

// A change count would hide these lines' words.
fn keeps_words(line: &FeedLine, failure_reasons: &HashSet<Uuid>) -> bool {
    line.kind == "goal_update"
        || line.counts.contains_key("check_reading")
        || line.changes.iter().any(|id| failure_reasons.contains(id))
}

fn fold_readings(lines: Vec<FeedLine>) -> Vec<FeedLine> {
    group(
        lines,
        |line| {
            line.counts
                .contains_key("check_reading")
                .then(|| line.records[0].id.clone())
        },
        |lines| {
            let latest = &lines[0];
            let key = latest.records[0].key.clone().unwrap_or_default();
            let reading = latest
                .text
                .strip_prefix(&format!("{key} · "))
                .unwrap_or(&latest.text);
            let day = DateTime::parse_from_rfc3339(&latest.at)
                .ok()
                .map(format_month_day)
                .unwrap_or_default();
            let reading = reading.strip_suffix(&format!(" · {day}")).map_or_else(
                || {
                    reading.rsplit_once(&format!(" · {day} · ")).map_or_else(
                        || reading.to_owned(),
                        |(before, evidence)| format!("{before} · {evidence}"),
                    )
                },
                str::to_owned,
            );
            let text = message!(
                messages,
                "core-feed-readings",
                check = MessageValue::Text(key),
                count = MessageValue::Count(lines.len() as i64),
                reading = MessageValue::Text(reading),
                day = MessageValue::Text(day)
            )
            .english();
            let text_names_actor = latest.text_names_actor;
            let measure = latest.measure.clone();
            vec![combine(lines, text, None, text_names_actor, measure)]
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

fn combine(
    lines: Vec<FeedLine>,
    text: String,
    label_count: Option<usize>,
    text_names_actor: Option<bool>,
    measure: Option<FeedMeasure>,
) -> FeedLine {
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
    let actor = lines[0]
        .actor
        .as_ref()
        .filter(|actor| {
            lines.iter().all(|line| {
                line.actor
                    .as_ref()
                    .is_some_and(|child| child.kind == actor.kind && child.id == actor.id)
            })
        })
        .cloned();
    FeedLine {
        kind: "fold",
        text_names_actor: actor.as_ref().and(text_names_actor),
        actor,
        text,
        at: lines[0].at.clone(),
        records,
        counts,
        changes: lines
            .iter()
            .flat_map(|line| line.changes.iter().copied())
            .collect(),
        folded: lines,
        request: None,
        result: None,
        label_count,
        failure_reason: None,
        from: None,
        to: None,
        measure,
    }
}

fn uploaded_requested_file(entry: &ResultDeliverable) -> Option<(&str, i64)> {
    let ResultDeliverable::File(file) = entry else {
        return None;
    };
    if !matches!(file.file.role, Some(AgentFileRole::Requested)) || file.file.link.is_some() {
        return None;
    }
    let version = file.file.version.and_then(|v| i64::try_from(v).ok())?;
    Some((file.file.id.as_str(), version))
}

fn value_id(row: &change::Model, field: &str) -> Option<Uuid> {
    row.values.get(field)?.as_str()?.parse().ok()
}

impl Records {
    async fn load_update_notes(&mut self, access: &FeedAccess<'_>) -> Result<(), FeedError> {
        let goals = self.goals.values().cloned().collect::<Vec<_>>();
        if goals.is_empty() {
            return Ok(());
        }

        let later = Alias::new("later_goal_card");
        let other = |column| Expr::col((later.clone(), column));
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(card::Entity, later.clone())
            .and_where(other(card::Column::TenantId).eq(access.tenant))
            .and_where(
                other(card::Column::InstanceNumber)
                    .equals((card::Entity, card::Column::InstanceNumber)),
            )
            .and_where(other(card::Column::AnchorId).equals((card::Entity, card::Column::AnchorId)))
            .and_where(other(card::Column::AnchorKind).eq("goal"))
            .and_where(other(card::Column::MergedInto).is_null())
            .and_where(
                other(card::Column::LastAt)
                    .gt(Expr::col((card::Entity, card::Column::LastAt)))
                    .or(other(card::Column::LastAt)
                        .eq(Expr::col((card::Entity, card::Column::LastAt)))
                        .and(
                            other(card::Column::Id).gt(Expr::col((card::Entity, card::Column::Id))),
                        )),
            )
            .to_owned();
        self.latest_goal_cards = live_cards(access.tenant)
            .filter(card::Column::AnchorKind.eq("goal"))
            .filter(card::Column::AnchorId.is_in(goals.iter().map(|g| g.id)))
            .filter(Expr::exists(newer).not())
            .all(access.tx)
            .await?
            .into_iter()
            .map(|c| (c.anchor_id, c.id))
            .collect();
        Ok(())
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;

    #[test]
    fn words_rule_direction_for_agents_and_keeps_person_words() {
        let added = serde_json::json!({"before": {"rule": false}, "after": {"rule": true}});
        let removed = serde_json::json!({"before": {"rule": true}, "after": {"rule": false}});
        assert_eq!(
            knowledge_rule_sentence(ReaderKind::DirectAgent, &added, "Guide"),
            "Added rule Guide"
        );
        assert_eq!(
            knowledge_rule_sentence(ReaderKind::SharedAgent, &removed, "Guide"),
            "Removed rule Guide"
        );
        assert_eq!(
            knowledge_rule_sentence(ReaderKind::Person, &added, "Guide"),
            "Changed rule Guide"
        );
    }

    #[test]
    fn words_approved_knowledge_actions_for_agents() {
        let cases = [
            (
                ReaderKind::DirectAgent,
                serde_json::json!({"action": "create"}),
                "Approved new Guide",
            ),
            (
                ReaderKind::SharedAgent,
                serde_json::json!({"action": "change", "before": {"rule": false}, "after": {"rule": true}}),
                "Approved a change to Guide, now a rule",
            ),
            (
                ReaderKind::DirectAgent,
                serde_json::json!({"action": "change", "before": {"rule": true}, "after": {"rule": false}}),
                "Approved a change to Guide, no longer a rule",
            ),
            (
                ReaderKind::DirectAgent,
                serde_json::json!({"action": "change", "before": {"rule": true}, "after": {"rule": true}}),
                "Approved a change to Guide",
            ),
            (
                ReaderKind::SharedAgent,
                serde_json::json!({"action": "change"}),
                "Approved a change to Guide",
            ),
        ];
        for (reader, values, expected) in cases {
            assert_eq!(
                knowledge_approved_sentence(reader, &values, "Guide"),
                expected
            );
        }
    }
}
