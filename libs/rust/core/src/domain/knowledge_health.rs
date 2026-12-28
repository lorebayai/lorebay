use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::knowledge::{display_name_or_derived, readable_entries};
use super::knowledge_flags::{FlagInputs, KnowledgeFlag, KnowledgeFlagCode, derive_flags};
use super::knowledge_input::{derive_knowledge_display_name, validate_knowledge_path};
use super::knowledge_links::{EntryLinkStats, LinkContext, analyze_space_links};
use super::knowledge_marks::{
    can_mark_entry, entry_mark_parties_map, group_marks_by_entry, has_second_party_mark,
    load_mark_summaries, overdue_review_date,
};
use super::knowledge_proposals::{KnowledgeProposalWaits, build_waits};
use super::knowledge_provenance::{
    KnowledgeMarkSummary, ProvenanceSource, VersionParty, version_parties,
};
use super::knowledge_reads::{
    AgentReadsSummary, is_unused_eligible, load_agent_reads, window_start_day,
};
use super::live::{ReadRecord, readable_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::request_decide::live_database_now;
use super::short_links::{LinkKind, short_link};
use super::space_access::{READ_ROLES, SpaceRole, check_space};
use super::stored::wire_time;
use super::{KnowledgeError, Page, PageOptions};
use crate::entity::{
    space_knowledge as entry, space_knowledge_mark as mark, space_knowledge_version as version,
};
use crate::operation::OperationAccess;
use crate::repository::{
    KnowledgeMarkRepository, KnowledgeProposalRepository, KnowledgeReadRepository,
    KnowledgeRepository, KnowledgeVersionRepository, OpenProposalMeta,
};
use crate::{CallTarget, Caller, LibraryState, TargetKind};

/// Filters narrowing the flagged entries returned by Knowledge health.
#[derive(Clone, Debug, Default)]
pub struct KnowledgeHealthFilters {
    flag: Option<KnowledgeFlagCode>,
    folder: Option<String>,
}

impl KnowledgeHealthFilters {
    pub fn new(flag: Option<String>, folder: Option<String>) -> Result<Self, KnowledgeError> {
        let flag = flag
            .map(|value| KnowledgeFlagCode::parse(&value).ok_or(KnowledgeError::InvalidHealthFlag))
            .transpose()?;
        let folder = folder
            .map(|value| {
                let trimmed = value.strip_suffix('/').unwrap_or(&value);
                validate_knowledge_path(trimmed)
                    .map_err(|_| KnowledgeError::InvalidHealthFolder)?;
                Ok::<_, KnowledgeError>(trimmed.to_lowercase())
            })
            .transpose()?;
        Ok(Self { flag, folder })
    }
}

/// Counts of entries carrying each flag visible to the caller.
#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeHealthCounts {
    pub change_waiting: u64,
    pub broken_link: u64,
    pub review_date_passed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_since_marked_up_to_date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orphaned: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unused: Option<u64>,
}

impl KnowledgeHealthCounts {
    fn empty_for(role: SpaceRole) -> Self {
        let drift = (role != SpaceRole::Viewer).then_some(0);
        Self {
            change_waiting: 0,
            broken_link: 0,
            review_date_passed: 0,
            changed_since_marked_up_to_date: drift,
            orphaned: drift,
            unused: drift,
        }
    }

    fn record(&mut self, code: KnowledgeFlagCode) {
        match code {
            KnowledgeFlagCode::ChangeWaiting => self.change_waiting += 1,
            KnowledgeFlagCode::BrokenLink => self.broken_link += 1,
            KnowledgeFlagCode::ReviewDatePassed => self.review_date_passed += 1,
            KnowledgeFlagCode::ChangedSinceMarkedUpToDate => {
                if let Some(count) = self.changed_since_marked_up_to_date.as_mut() {
                    *count += 1;
                }
            }
            KnowledgeFlagCode::Orphaned => {
                if let Some(count) = self.orphaned.as_mut() {
                    *count += 1;
                }
            }
            KnowledgeFlagCode::Unused => {
                if let Some(count) = self.unused.as_mut() {
                    *count += 1;
                }
            }
        }
    }
}

/// Flag counts for one top-level folder that holds at least one flagged entry.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeHealthFolder {
    pub path: String,
    pub name: String,
    pub entries: u64,
    pub counts: KnowledgeHealthCounts,
}

/// One flagged Knowledge entry in the health listing.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeHealthItem {
    pub id: String,
    pub key: String,
    pub path: String,
    pub name: String,
    pub short_link: Option<String>,
    pub rule: bool,
    pub version: i64,
    pub changed_at: i64,
    #[builder(default = None)]
    pub review_date: Option<String>,
    #[builder(default = None)]
    pub marked_up_to_date: Option<KnowledgeMarkSummary>,
    pub can_mark: bool,
    pub agent_reads: AgentReadsSummary,
    pub flags: Vec<KnowledgeFlag>,
}

/// The Knowledge health summary and one page of flagged entries.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeHealth {
    pub namespace_id: String,
    pub space_id: String,
    pub entries: u64,
    pub flagged: u64,
    pub counts: KnowledgeHealthCounts,
    pub folders: Vec<KnowledgeHealthFolder>,
    pub waits: KnowledgeProposalWaits,
    pub page: Page<KnowledgeHealthItem>,
}

struct RankedItem {
    id: Uuid,
    sort_key: String,
    item: KnowledgeHealthItem,
}

struct ComputedHealth {
    flagged: u64,
    counts: KnowledgeHealthCounts,
    folders: Vec<KnowledgeHealthFolder>,
    ranked: Vec<RankedItem>,
}

struct AssemblyData<'a> {
    versions: HashMap<(Uuid, i64), &'a version::Model>,
    parties: &'a [VersionParty],
    marks: &'a HashMap<Uuid, Vec<&'a mark::Model>>,
    summaries: HashMap<(Uuid, i64), KnowledgeMarkSummary>,
    person_id: Option<Uuid>,
    today_utc: NaiveDate,
    link_stats: HashMap<Uuid, EntryLinkStats>,
    proposal_counts: HashMap<Uuid, u64>,
    read_recently: HashSet<Uuid>,
    agent_reads: HashMap<Uuid, AgentReadsSummary>,
    unused_days: u32,
    agent_reads_days: u32,
}

struct FolderAccumulator {
    path: String,
    name: String,
    entries: u64,
    flagged: u64,
    counts: KnowledgeHealthCounts,
}

pub async fn read_knowledge_health(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    filters: KnowledgeHealthFilters,
    options: PageOptions,
) -> Result<KnowledgeHealth, KnowledgeError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "get_knowledge_health",
            CallTarget::Space(space),
            async |handle| {
                let space_access =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                caller.person()?;
                let (tenant_id, space_id, role) = (
                    space_access.space.tenant_id,
                    space_access.space.id,
                    space_access.role,
                );
                let binding = health_cursor_binding(caller, tenant_id, space_id, &filters);
                let after = decode_health_cursor(&binding, options.cursor.as_deref())?;
                let tx = handle.transaction();
                let now = live_database_now(tx).await?;
                let live = KnowledgeRepository::builder()
                    .connection(tx)
                    .build()
                    .live_in_space(tenant_id, space_id)
                    .await?;
                let readable = readable_entries(state, tx, Some(caller), live).await?;
                let proposals = readable_proposals((state, tx, caller), space_id, now).await?;
                let waits = build_waits(&proposals, now);
                let computed = compute_health(
                    (state, tx, caller),
                    (tenant_id, space_id, role),
                    (&readable, &proposals),
                    now,
                )
                .await?;
                Ok(KnowledgeHealth {
                    namespace_id: tenant_id.to_string(),
                    space_id: space_id.to_string(),
                    entries: readable.len() as u64,
                    flagged: computed.flagged,
                    counts: computed.counts,
                    folders: computed.folders,
                    waits,
                    page: paginate_items(computed.ranked, &filters, &options, &binding, after),
                })
            },
        )
        .await
}

async fn readable_proposals(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    space_id: Uuid,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<OpenProposalMeta>> {
    let rows = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .open_meta_in_space((space_id, None), now)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let tenant_id = Uuid::parse_str(&caller.tenant_id)?;
    let records: Vec<ReadRecord> = rows
        .iter()
        .map(|row| ReadRecord {
            tenant_id,
            space_id,
            id: row.knowledge_id,
            target_id: row.knowledge_id.to_string(),
        })
        .collect();
    let allowed: HashSet<Uuid> = readable_records(
        state,
        tx,
        Some(caller),
        ("get_knowledge", TargetKind::KnowledgeEntry),
        records,
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            allowed.contains(&row.knowledge_id)
                && !super::person_request_list::open_proposal_outdated(row)
        })
        .collect())
}

async fn compute_health(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    (tenant_id, space_id, role): (Uuid, Uuid, SpaceRole),
    (entries, proposals): (&[entry::Model], &[OpenProposalMeta]),
    now: DateTime<Utc>,
) -> anyhow::Result<ComputedHealth> {
    if entries.is_empty() {
        return Ok(empty_health(role));
    }
    let version_rows = load_health_versions(tx, tenant_id, entries).await?;
    let versions: HashMap<(Uuid, i64), &version::Model> = version_rows
        .iter()
        .map(|row| ((row.knowledge_id, row.version), row))
        .collect();
    let (bodies, sources) = extract_bodies_and_sources(entries, &versions);
    let parties = version_parties(tx, &sources).await?;
    let entry_ids: Vec<Uuid> = entries.iter().map(|row| row.id).collect();
    let marks = KnowledgeMarkRepository::builder()
        .connection(tx)
        .build()
        .for_entries(tenant_id, &entry_ids)
        .await?;
    let marks_by_entry = group_marks_by_entry(&marks);
    let summaries = load_mark_summaries(
        tx,
        ((tenant_id, space_id), caller, state.settings()),
        &marks_by_entry,
        &entry_mark_parties_map(entries, &parties),
    )
    .await?;
    let context = LinkContext {
        tenant_id,
        space_id,
        web_base: Url::parse(&state.settings().web_base).ok(),
    };
    let (unused_days, agent_reads_days, read_recently, agent_reads) =
        load_health_reads(state, tx, (tenant_id, &entry_ids), now.date_naive()).await?;
    let data = AssemblyData {
        versions,
        parties: &parties,
        marks: &marks_by_entry,
        summaries,
        person_id: Uuid::parse_str(&caller.person_id).ok(),
        today_utc: now.date_naive(),
        link_stats: analyze_space_links((state, tx, caller), &context, entries, &bodies).await?,
        proposal_counts: count_proposals_by_entry(proposals),
        read_recently,
        agent_reads,
        unused_days,
        agent_reads_days,
    };
    Ok(assemble_health(state, role, entries, &data))
}

async fn load_health_versions(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    entries: &[entry::Model],
) -> anyhow::Result<Vec<version::Model>> {
    let pairs: Vec<(Uuid, i64)> = entries
        .iter()
        .filter_map(|row| Some((row.id, row.latest_version?)))
        .collect();
    Ok(KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .by_exact_pairs(tenant_id, &pairs)
        .await?)
}

async fn load_health_reads(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    (tenant_id, entry_ids): (Uuid, &[Uuid]),
    today_utc: NaiveDate,
) -> anyhow::Result<(u32, u32, HashSet<Uuid>, HashMap<Uuid, AgentReadsSummary>)> {
    let unused_days = state.settings().core.knowledge_unused_days.get();
    let agent_reads_days = state.settings().core.knowledge_agent_reads_days.get();
    let read_recently = KnowledgeReadRepository::builder()
        .connection(tx)
        .build()
        .read_since(
            tenant_id,
            entry_ids,
            window_start_day(today_utc, unused_days),
        )
        .await?;
    let agent_reads =
        load_agent_reads(tx, (tenant_id, agent_reads_days), entry_ids, today_utc).await?;
    Ok((unused_days, agent_reads_days, read_recently, agent_reads))
}

fn empty_health(role: SpaceRole) -> ComputedHealth {
    ComputedHealth {
        flagged: 0,
        counts: KnowledgeHealthCounts::empty_for(role),
        folders: Vec::new(),
        ranked: Vec::new(),
    }
}

fn extract_bodies_and_sources<'a>(
    entries: &[entry::Model],
    versions: &HashMap<(Uuid, i64), &'a version::Model>,
) -> (HashMap<Uuid, &'a str>, Vec<ProvenanceSource>) {
    let mut bodies = HashMap::new();
    let mut sources = Vec::new();
    for row in entries {
        if let Some(version_number) = row.latest_version
            && let Some(version) = versions.get(&(row.id, version_number))
        {
            if let Some(content) = version.content.as_deref() {
                bodies.insert(row.id, content);
            }
            sources.push(ProvenanceSource::from(*version));
        }
    }
    (bodies, sources)
}

fn count_proposals_by_entry(proposals: &[OpenProposalMeta]) -> HashMap<Uuid, u64> {
    let mut counts = HashMap::new();
    for row in proposals {
        *counts.entry(row.knowledge_id).or_insert(0) += 1;
    }
    counts
}

fn assemble_health(
    state: &LibraryState,
    role: SpaceRole,
    entries: &[entry::Model],
    data: &AssemblyData<'_>,
) -> ComputedHealth {
    let mut result = empty_health(role);
    let mut folders = BTreeMap::new();
    let mut party_iter = data.parties.iter();
    for row in entries {
        let Some(version_number) = row.latest_version else {
            continue;
        };
        let Some(version) = data.versions.get(&(row.id, version_number)) else {
            continue;
        };
        let Some(party) = party_iter.next() else {
            continue;
        };
        let flags = entry_flags_for(row, version, party, role, data);
        if row.path.contains('/') {
            record_folder(&mut folders, role, &row.path, &flags);
        }
        if !flags.is_empty() {
            result.flagged += 1;
            for flag in &flags {
                result.counts.record(flag.flag);
            }
            let summary = data.summaries.get(&(row.id, version_number)).cloned();
            let can_mark = can_mark_entry(role, data.person_id, party);
            let reads = data
                .agent_reads
                .get(&row.id)
                .copied()
                .unwrap_or(AgentReadsSummary {
                    reads: 0,
                    tasks: 0,
                    days: data.agent_reads_days,
                });
            result.ranked.push(build_ranked_item(
                state,
                row,
                version,
                (summary, can_mark, reads),
                flags,
            ));
        }
    }
    result.ranked.sort_by(|left, right| {
        left.sort_key
            .cmp(&right.sort_key)
            .then_with(|| left.id.cmp(&right.id))
    });
    result.folders = finish_folders(folders);
    result
}

fn entry_flags_for(
    row: &entry::Model,
    version: &version::Model,
    party: &VersionParty,
    role: SpaceRole,
    data: &AssemblyData<'_>,
) -> Vec<KnowledgeFlag> {
    let stats = data.link_stats.get(&row.id);
    let entry_marks = data.marks.get(&row.id).map_or(&[][..], Vec::as_slice);
    let review_date_passed = overdue_review_date(row, version, entry_marks, data.today_utc);
    let second_party_reviewed =
        party.second_party || has_second_party_mark(entry_marks, version.version);
    let unused = is_unused_eligible(
        row.created_at.date_naive(),
        data.today_utc,
        data.unused_days,
    ) && !data.read_recently.contains(&row.id);
    derive_flags(
        FlagInputs {
            open_proposals: data.proposal_counts.get(&row.id).copied().unwrap_or(0),
            broken_links: stats.map_or(0, |stats| stats.broken),
            review_date_passed,
            second_party_reviewed,
            nested: row.path.contains('/'),
            inbound_links: stats.map_or(0, |stats| stats.inbound.len() as u64),
            unused,
        },
        role,
    )
}

fn record_folder(
    folders: &mut BTreeMap<String, FolderAccumulator>,
    role: SpaceRole,
    path: &str,
    flags: &[KnowledgeFlag],
) {
    let folder_path = path.split('/').next().unwrap_or(path);
    let folder = folders
        .entry(folder_path.to_lowercase())
        .or_insert_with(|| FolderAccumulator {
            path: folder_path.to_owned(),
            name: derive_knowledge_display_name(folder_path),
            entries: 0,
            flagged: 0,
            counts: KnowledgeHealthCounts::empty_for(role),
        });
    folder.entries += 1;
    if !flags.is_empty() {
        folder.flagged += 1;
        for flag in flags {
            folder.counts.record(flag.flag);
        }
    }
}

fn finish_folders(folders: BTreeMap<String, FolderAccumulator>) -> Vec<KnowledgeHealthFolder> {
    folders
        .into_values()
        .filter(|folder| folder.flagged > 0)
        .map(|folder| KnowledgeHealthFolder {
            path: folder.path,
            name: folder.name,
            entries: folder.entries,
            counts: folder.counts,
        })
        .collect()
}

fn build_ranked_item(
    state: &LibraryState,
    row: &entry::Model,
    version: &version::Model,
    (marked_up_to_date, can_mark, agent_reads): (
        Option<KnowledgeMarkSummary>,
        bool,
        AgentReadsSummary,
    ),
    flags: Vec<KnowledgeFlag>,
) -> RankedItem {
    // Encode reads descending and severity ascending with no mutable path; ID breaks ties.
    let sort_key = format!(
        "{:020}:{}",
        u64::MAX - agent_reads.reads,
        flags[0].flag.rank()
    );
    RankedItem {
        id: row.id,
        sort_key,
        item: KnowledgeHealthItem {
            id: row.id.to_string(),
            key: format_key(KeyKind::Knowledge, row.number),
            path: row.path.clone(),
            name: display_name_or_derived(
                &row.path,
                row.display_name.as_deref(),
                row.derived_display_name.as_deref(),
            ),
            short_link: short_link(state.settings(), LinkKind::Knowledge, &row.link_token),
            rule: row.rule,
            version: version.version,
            changed_at: wire_time(version.created_at),
            review_date: row.review_date.map(|date| date.to_string()),
            marked_up_to_date,
            can_mark,
            agent_reads,
            flags,
        },
    }
}

fn paginate_items(
    ranked: Vec<RankedItem>,
    filters: &KnowledgeHealthFilters,
    options: &PageOptions,
    binding: &CursorBinding,
    after: Option<(String, Uuid)>,
) -> Page<KnowledgeHealthItem> {
    let mut filtered: Vec<RankedItem> = ranked
        .into_iter()
        .filter(|entry| matches_filters(entry, filters))
        .filter(|entry| match &after {
            None => true,
            Some((sort_key, id)) => (&entry.sort_key, entry.id) > (sort_key, *id),
        })
        .collect();
    let has_more = filtered.len() > options.page_size as usize;
    filtered.truncate(options.page_size as usize);
    let next_cursor = filtered
        .last()
        .filter(|_| has_more)
        .map(|entry| encode_keyset(binding, SortKey::Text(entry.sort_key.clone()), entry.id));
    Page {
        items: filtered.into_iter().map(|entry| entry.item).collect(),
        next_cursor,
    }
}

fn matches_filters(entry: &RankedItem, filters: &KnowledgeHealthFilters) -> bool {
    if let Some(flag) = filters.flag
        && !entry.item.flags.iter().any(|item| item.flag == flag)
    {
        return false;
    }
    if let Some(folder) = &filters.folder {
        let lower = entry.item.path.to_lowercase();
        let prefix = format!("{folder}/");
        if !lower.starts_with(&prefix) {
            return false;
        }
    }
    true
}

fn health_cursor_binding(
    caller: &Caller,
    tenant_id: Uuid,
    space_id: Uuid,
    filters: &KnowledgeHealthFilters,
) -> CursorBinding {
    let flag = filters.flag.map_or("", KnowledgeFlagCode::as_str);
    let folder = filters.folder.as_deref().unwrap_or("");
    let scope = format!(
        "knowledge-health:{tenant_id}:{space_id}:{}",
        sha256_hex(&format!("{flag}\0{folder}"))
    );
    cursor_binding(scope, 2, caller)
}

fn decode_health_cursor(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(String, Uuid)>, KnowledgeError> {
    let Some(position) = decode_keyset(binding, cursor, KnowledgeError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(sort_key) = position.sort_key else {
        return Err(KnowledgeError::InvalidCursor);
    };
    Ok(Some((sort_key, position.id)))
}
