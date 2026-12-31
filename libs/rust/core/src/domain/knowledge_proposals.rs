use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::message;
use lorebay_types::{CursorBinding, Reference, SortKey, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Serialize, Serializer};
use serde_json::Value;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_names::agent_names_for_caller;
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{display_name_or_derived, readable_entries, resolved_display_name};
use super::knowledge_diff::{
    KnowledgeProposalBefore, find_content_version, proposal_before, proposal_difference,
};
use super::knowledge_files::{ReviewFiles, file_ids, kept_files, review_files};
use super::knowledge_hash::proposal_hash;
use super::knowledge_held_edit::{self as held_edit, HeldEdits};
use super::knowledge_input::{
    derive_knowledge_display_name, derive_knowledge_title, validate_knowledge_path,
};
use super::knowledge_rules::{rules_effect, usage};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_request_list::{open_proposal_outdated, proposal_decision, proposal_outdated};
use super::request_decide::live_database_now;
use super::short_links::{LinkKind, request_short_link, short_link};
use super::space_access::{READ_ROLES, SpaceRole, check_space};
use super::stored::{require_stored_id, wire_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version,
};
use crate::messages;
use crate::operation::OperationAccess;
use crate::repository::active_space_holds;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeProposalViewRepository, KnowledgeRepository,
    KnowledgeVersionRepository, OpenProposalMeta, PersonRequestRepository, PublishedFolderEntryRow,
};
use crate::{
    AgentVendorMark, CallTarget, Caller, LibrarySettings, LibraryState, Page, PageOptions,
    PersonRequestError, RequestDecision, SpaceLimits, VendorStrength,
};

const MINUTES_PER_HOUR: u64 = 60;
const MINUTES_PER_DAY: u64 = 1440;
const BUCKET_THREE_DAYS_MAX_MINUTES: u64 = 5759;
const BUCKET_SEVEN_DAYS_MAX_MINUTES: u64 = 11519;
const TOP_LEVEL: &str = "Top level";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeProposalGrouping {
    #[default]
    Batch,
    Folder,
}

impl KnowledgeProposalGrouping {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Batch => "batch",
            Self::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct KnowledgeProposalFilters {
    pub by: KnowledgeProposalGrouping,
    batch: Option<String>,
    folder: Option<String>,
    held_edits: HeldEdits,
}

impl KnowledgeProposalFilters {
    pub fn new(
        by: Option<String>,
        batch: Option<String>,
        folder: Option<String>,
    ) -> Result<Self, PersonRequestError> {
        let by = match by.as_deref() {
            None => KnowledgeProposalGrouping::Batch,
            Some("batch") => KnowledgeProposalGrouping::Batch,
            Some("folder") => KnowledgeProposalGrouping::Folder,
            Some(_) => {
                return Err(PersonRequestError::Validation {
                    field: "by",
                    detail: message!(messages, "core-validation-failed-proposal-grouping"),
                });
            }
        };
        let batch = batch.map(validate_batch_filter).transpose()?;
        let folder = folder.map(validate_folder_filter).transpose()?;
        Ok(Self {
            by,
            batch,
            folder,
            held_edits: HeldEdits::Hidden,
        })
    }

    /// Opt-in for a single-batch step-up read; ignored without a batch filter.
    pub fn with_held_edits(mut self, include: bool) -> Self {
        if include && self.batch.is_some() {
            self.held_edits = HeldEdits::Shown;
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "section display priority is waiting_on_you, also_decide, own_party"
)]
pub enum KnowledgeProposalSection {
    WaitingOnYou,
    AlsoDecide,
    OwnParty,
}

impl KnowledgeProposalSection {
    const fn rank_byte(self) -> char {
        match self {
            Self::WaitingOnYou => '0',
            Self::AlsoDecide => '1',
            Self::OwnParty => '2',
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeProposalGroupKind {
    Batch,
    Folder,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalWaitBucket {
    pub label: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalWaits {
    pub total: u64,
    pub oldest_at: Option<ApiTime>,
    pub buckets: Vec<KnowledgeProposalWaitBucket>,
    pub line: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalLink {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalEntryRef {
    pub id: String,
    pub key: String,
    pub path: String,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalActor {
    pub id: String,
    pub name: String,
    /// Set by a file read when the person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalVendor {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub code: Option<String>,
    pub name: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_optional_strength"
    )]
    #[schema(value_type = Option<String>, nullable = false)]
    pub strength: Option<VendorStrength>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KnowledgeProposalProposer {
    Agent {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        vendor: Option<KnowledgeProposalVendor>,
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActor,
        at: ApiTime,
    },
    Lorebay {
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActor,
        at: ApiTime,
    },
    Person {
        id: String,
        name: String,
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActor,
        at: ApiTime,
    },
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalEntryFile {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalEntryAfter {
    pub path: String,
    pub name: String,
    pub summary: String,
    pub body: String,
    pub rule: bool,
    pub files: Vec<KnowledgeProposalEntryFile>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalChange {
    pub hash: String,
    pub entry: Option<KnowledgeProposalEntryAfter>,
    pub difference: Vec<String>,
    /// The files the change attaches, as this reader may see them.
    pub attached: Vec<KnowledgeProposalEntryFile>,
    pub removed: Vec<KnowledgeProposalEntryFile>,
    pub folder: Vec<String>,
    /// The difference's last row compares the text.
    pub text_changed: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalReview {
    pub id: String,
    pub title: String,
    pub request: KnowledgeProposalLink,
    pub entry: KnowledgeProposalEntryRef,
    pub proposed_by: KnowledgeProposalProposer,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revised_at: Option<ApiTime>,
    pub rationale: Option<String>,
    pub written_for: Option<i64>,
    pub state: String,
    pub out_of_date: bool,
    pub rule_change: bool,
    pub viewed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similar: Option<Vec<String>>,
    /// The entry in force; nothing for a new entry.
    pub before: Option<KnowledgeProposalBefore>,
    pub placement: String,
    pub effects: Vec<String>,
    pub change: KnowledgeProposalChange,
    pub decisions: Vec<RequestDecision>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalGroup {
    pub kind: KnowledgeProposalGroupKind,
    pub section: KnowledgeProposalSection,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<KnowledgeProposalLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewed_count: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_party_reason: Option<String>,
    pub hidden_rules: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_rules_line: Option<String>,
    pub proposals: Vec<KnowledgeProposalReview>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalsPage {
    pub waits: KnowledgeProposalWaits,
    pub other_people: u64,
    pub other_people_line: Option<String>,
    pub hidden_rules: u64,
    pub hidden_rules_line: Option<String>,
    pub page: Page<KnowledgeProposalGroup>,
}

pub async fn list_knowledge_proposals(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: KnowledgeProposalFilters,
) -> Result<KnowledgeProposalsPage, PersonRequestError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_knowledge_proposals",
            CallTarget::Space(space),
            async |handle| {
                let access =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                caller.person()?;
                let batch_id = match filters.batch.as_deref() {
                    Some(raw) => PersonRequestRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .read(
                            &access.space.id.to_string(),
                            ItemRef::parse(KeyKind::Request, raw),
                        )
                        .await?
                        .map(|row| row.id),
                    None => None,
                };
                let binding = scope_binding(&access.space.id, &filters, batch_id, caller)?;
                let after =
                    decode_proposal_cursor(&binding, options.cursor.as_deref(), filters.by)?;
                let reader_id = require_stored_id(&caller.person_id)?;
                let now = live_database_now(handle.transaction()).await?;
                let batch_ref = batch_id.map(|id| id.to_string());
                let batch_item = batch_ref
                    .as_deref()
                    .map(|raw| ItemRef::parse(KeyKind::Request, raw));
                let rows = if filters.batch.is_some() && batch_id.is_none() {
                    Vec::new()
                } else {
                    KnowledgeProposalRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .open_meta_in_space((access.space.id, batch_item), now)
                        .await?
                };
                let matched = filter_by_folder(rows, filters.folder.as_deref());
                let summary = classify_rows(matched, reader_id, access.role, now);
                let (page_groups, next_cursor) =
                    paginate_groups(&summary, filters.by, after.as_ref(), (&binding, &options));
                let items = hydrate_groups(
                    (handle.transaction(), state),
                    (caller, access.space.id, access.role, now),
                    (page_groups, filters.held_edits),
                )
                .await?;
                Ok(build_page(summary, Page { items, next_cursor }))
            },
        )
        .await
}

struct ClassifiedRow {
    meta: OpenProposalMeta,
    section: KnowledgeProposalSection,
    dest_folder_key: String,
    dest_folder_display: Option<String>,
    dest_path_key: String,
}

struct ClassifiedSummary {
    waits: KnowledgeProposalWaits,
    other_people: u64,
    hidden_rules: u64,
    visible: Vec<ClassifiedRow>,
    hidden_rules_by_request: HashMap<Uuid, u64>,
    hidden_rules_by_folder: HashMap<String, u64>,
}

struct PendingGroup {
    kind: KnowledgeProposalGroupKind,
    section: KnowledgeProposalSection,
    sort_text: String,
    tie_id: Uuid,
    folder_display: Option<String>,
    hidden_rules: u64,
    rows: Vec<ClassifiedRow>,
}

struct HydrateLookups {
    proposals: HashMap<Uuid, proposal::Model>,
    entries: HashMap<Uuid, entry::Model>,
    linkable_entries: HashSet<Uuid>,
    versions: Vec<version::Model>,
    files: ReviewFiles,
    folders: HashMap<String, Vec<PublishedFolderEntryRow>>,
    people: HashMap<String, String>,
    agents: HashMap<Uuid, String>,
    marks: HashMap<Uuid, AgentVendorMark>,
    viewed: HashMap<Uuid, String>,
    reader_id: Uuid,
    role: SpaceRole,
    current_rule_chars: u64,
    held: bool,
}

fn validate_batch_filter(raw: String) -> Result<String, PersonRequestError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(PersonRequestError::Validation {
            field: "batch",
            detail: message!(messages, "core-validation-failed-batch-filter"),
        });
    }
    match ItemRef::parse(KeyKind::Request, &raw) {
        ItemRef::Key(_) => Ok(raw),
        ItemRef::Id(id) if matches!(Reference::parse(id), Reference::Id(_)) => Ok(raw),
        ItemRef::Id(_) => Err(PersonRequestError::Validation {
            field: "batch",
            detail: message!(messages, "core-validation-failed-batch-filter"),
        }),
    }
}

fn validate_folder_filter(raw: String) -> Result<String, PersonRequestError> {
    let stripped = raw.strip_suffix('/').unwrap_or(&raw);
    validate_knowledge_path(stripped).map_err(|error| PersonRequestError::Validation {
        field: "folder",
        detail: error.message(),
    })?;
    Ok(stripped.to_lowercase())
}

fn parent_folder(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(folder, _)| folder)
}

fn scope_binding(
    space_id: &Uuid,
    filters: &KnowledgeProposalFilters,
    batch_id: Option<Uuid>,
    caller: &Caller,
) -> Result<CursorBinding, PersonRequestError> {
    let scope = serde_json::to_string(&(
        space_id.to_string(),
        filters.by.as_str(),
        (filters.batch.is_some(), batch_id),
        &filters.folder,
    ))
    .map_err(anyhow::Error::from)?;
    Ok(cursor_binding(
        format!(
            "knowledge-proposals:{}:{}",
            caller.tenant_id,
            sha256_hex(&scope)
        ),
        1,
        caller,
    ))
}

fn decode_proposal_cursor(
    binding: &CursorBinding,
    cursor: Option<&str>,
    by: KnowledgeProposalGrouping,
) -> Result<Option<(String, Uuid)>, PersonRequestError> {
    let Some(position) = decode_keyset(binding, cursor, PersonRequestError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(text) = position.sort_key else {
        return Err(PersonRequestError::InvalidCursor);
    };
    let valid = match by {
        KnowledgeProposalGrouping::Batch => {
            matches!(text.as_bytes().get(0..2), Some([b'0'..=b'2', b':']))
                && text.len() == 22
                && text[2..].bytes().all(|byte| byte.is_ascii_digit())
                && !position.id.is_nil()
        }
        KnowledgeProposalGrouping::Folder => {
            matches!(text.as_bytes().get(0..2), Some([b'0'..=b'2', b':'])) && position.id.is_nil()
        }
    };
    if !valid {
        return Err(PersonRequestError::InvalidCursor);
    }
    Ok(Some((text, position.id)))
}

fn filter_by_folder(
    rows: Vec<OpenProposalMeta>,
    folder_key: Option<&str>,
) -> Vec<OpenProposalMeta> {
    let Some(folder_key) = folder_key else {
        return rows;
    };
    rows.into_iter()
        .filter(|row| {
            let dest_path = row.new_path.as_deref().unwrap_or(&row.entry_path);
            parent_folder(dest_path).map(str::to_lowercase).as_deref() == Some(folder_key)
        })
        .collect()
}

fn classify_rows(
    rows: Vec<OpenProposalMeta>,
    reader_id: Uuid,
    role: SpaceRole,
    now: DateTime<Utc>,
) -> ClassifiedSummary {
    let waiting: Vec<_> = rows
        .iter()
        .filter(|meta| !open_proposal_outdated(meta))
        .cloned()
        .collect();
    let waits = build_waits(&waiting, now);
    let mut other_people = 0_u64;
    let mut hidden_rules = 0_u64;
    let mut visible = Vec::new();
    let mut hidden_rules_by_request: HashMap<Uuid, u64> = HashMap::new();
    let mut hidden_rules_by_folder: HashMap<String, u64> = HashMap::new();
    for meta in rows {
        let outdated = open_proposal_outdated(&meta);
        let dest_path = meta.new_path.as_deref().unwrap_or(&meta.entry_path);
        let dest_folder_display = parent_folder(dest_path).map(str::to_owned);
        let dest_folder_key = dest_folder_display
            .as_deref()
            .map(str::to_lowercase)
            .unwrap_or_default();
        let dest_path_key = dest_path.to_lowercase();
        let flags = RoleFlags {
            rule_change: meta.entry_rule || meta.new_rule.is_some(),
            own_party: meta.reverses_decision.is_none() && meta.requested_by == reader_id,
            waits_on_reader: meta.request_waits_on == Some(reader_id),
        };
        match classify_role(role, flags) {
            RowVisibility::HiddenOtherPeople => other_people += u64::from(!outdated),
            RowVisibility::HiddenRule if !outdated => {
                hidden_rules += 1;
                *hidden_rules_by_request.entry(meta.request_id).or_default() += 1;
                *hidden_rules_by_folder.entry(dest_folder_key).or_default() += 1;
            }
            RowVisibility::HiddenRule => {}
            RowVisibility::Visible { section } => visible.push(ClassifiedRow {
                meta,
                section,
                dest_folder_key,
                dest_folder_display,
                dest_path_key,
            }),
        }
    }
    ClassifiedSummary {
        waits,
        other_people,
        hidden_rules,
        visible,
        hidden_rules_by_request,
        hidden_rules_by_folder,
    }
}

struct RoleFlags {
    rule_change: bool,
    own_party: bool,
    waits_on_reader: bool,
}

enum RowVisibility {
    HiddenOtherPeople,
    HiddenRule,
    Visible { section: KnowledgeProposalSection },
}

/// Whether `role` acting as `reader_id` meets the role and own-party rules for `child`.
pub(super) fn proposal_allowed(
    role: SpaceRole,
    reader_id: Uuid,
    child: &proposal::Model,
    entry: &entry::Model,
    reverses_decision: Option<Uuid>,
) -> bool {
    match role {
        SpaceRole::Owner | SpaceRole::Admin => true,
        SpaceRole::Contributor => {
            !super::knowledge_rules::is_rule_change(entry, child)
                && (reverses_decision.is_some() || child.requested_by != reader_id)
        }
        SpaceRole::Viewer => false,
    }
}

/// Whether `child` counts toward `reader_id`'s viewed gate and batch viewed counts.
pub(super) fn proposal_viewable(
    role: SpaceRole,
    reader_id: Uuid,
    child: &proposal::Model,
    entry: &entry::Model,
    reverses_decision: Option<Uuid>,
) -> bool {
    child.status == "pending"
        && proposal_allowed(role, reader_id, child, entry, reverses_decision)
        && !proposal_outdated(child, entry)
}

pub(super) fn proposal_visible(role: SpaceRole, rule_change: bool) -> bool {
    match role {
        SpaceRole::Admin | SpaceRole::Owner => true,
        SpaceRole::Contributor => !rule_change,
        SpaceRole::Viewer => false,
    }
}

fn classify_role(role: SpaceRole, flags: RoleFlags) -> RowVisibility {
    if !proposal_visible(role, flags.rule_change) {
        return if role == SpaceRole::Viewer {
            RowVisibility::HiddenOtherPeople
        } else {
            RowVisibility::HiddenRule
        };
    }
    match role {
        SpaceRole::Contributor if flags.own_party => RowVisibility::Visible {
            section: KnowledgeProposalSection::OwnParty,
        },
        _ => RowVisibility::Visible {
            section: if flags.waits_on_reader {
                KnowledgeProposalSection::WaitingOnYou
            } else if !flags.own_party {
                KnowledgeProposalSection::AlsoDecide
            } else {
                KnowledgeProposalSection::OwnParty
            },
        },
    }
}

pub(super) fn build_waits(rows: &[OpenProposalMeta], now: DateTime<Utc>) -> KnowledgeProposalWaits {
    let total = rows.len() as u64;
    let oldest = rows.iter().map(|row| row.created_at).min();
    let Some(oldest_dt) = oldest else {
        return KnowledgeProposalWaits {
            total: 0,
            oldest_at: None,
            buckets: Vec::new(),
            line: None,
        };
    };
    let mut counts = [0_u64; 4];
    for row in rows {
        let minutes = wait_minutes(now, row.created_at);
        let idx = if minutes < MINUTES_PER_DAY {
            0
        } else if minutes <= BUCKET_THREE_DAYS_MAX_MINUTES {
            1
        } else if minutes <= BUCKET_SEVEN_DAYS_MAX_MINUTES {
            2
        } else {
            3
        };
        counts[idx] += 1;
    }
    let labels = ["today", "1–3 d", "4–7 d", "older"];
    let buckets: Vec<KnowledgeProposalWaitBucket> = labels
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(label, count)| KnowledgeProposalWaitBucket {
            label: label.to_owned(),
            count,
        })
        .collect();
    let oldest_minutes = wait_minutes(now, oldest_dt);
    let mut parts = vec![format!("oldest {}", age_text(oldest_minutes))];
    for bucket in &buckets {
        parts.push(format!("{} {}", bucket.label, bucket.count));
    }
    KnowledgeProposalWaits {
        total,
        oldest_at: Some(ApiTime(oldest_dt.into())),
        buckets,
        line: Some(parts.join(" · ")),
    }
}

fn wait_minutes(now: DateTime<Utc>, created_at: impl Into<DateTime<Utc>>) -> u64 {
    let elapsed = now.signed_duration_since(created_at.into()).num_minutes();
    u64::try_from(elapsed.max(0)).unwrap_or(0)
}

fn age_text(minutes: u64) -> String {
    if minutes >= MINUTES_PER_DAY {
        format!("{} d", minutes / MINUTES_PER_DAY)
    } else if minutes >= MINUTES_PER_HOUR {
        format!("{} h", minutes / MINUTES_PER_HOUR)
    } else {
        format!("{} min", minutes.max(1))
    }
}

fn paginate_groups(
    summary: &ClassifiedSummary,
    by: KnowledgeProposalGrouping,
    after: Option<&(String, Uuid)>,
    (binding, options): (&CursorBinding, &PageOptions),
) -> (Vec<PendingGroup>, Option<String>) {
    let mut groups = match by {
        KnowledgeProposalGrouping::Batch => group_by_batch(summary),
        KnowledgeProposalGrouping::Folder => group_by_folder(summary),
    };
    groups.sort_by(|left, right| {
        left.sort_text
            .as_bytes()
            .cmp(right.sort_text.as_bytes())
            .then_with(|| left.tie_id.cmp(&right.tie_id))
    });
    if let Some((after_text, after_id)) = after {
        groups.retain(|group| match by {
            KnowledgeProposalGrouping::Batch => {
                (group.sort_text.as_bytes(), group.tie_id) > (after_text.as_bytes(), *after_id)
            }
            KnowledgeProposalGrouping::Folder => group.sort_text.as_bytes() > after_text.as_bytes(),
        });
    }
    let page_size = options.page_size as usize;
    let has_more = groups.len() > page_size;
    groups.truncate(page_size);
    let next_cursor = groups.last().filter(|_| has_more).map(|group| {
        encode_keyset(
            binding,
            SortKey::Text(group.sort_text.clone()),
            group.tie_id,
        )
    });
    (groups, next_cursor)
}

fn group_by_batch(summary: &ClassifiedSummary) -> Vec<PendingGroup> {
    let mut grouped: BTreeMap<Uuid, Vec<ClassifiedRow>> = BTreeMap::new();
    for row in &summary.visible {
        grouped
            .entry(row.meta.request_id)
            .or_default()
            .push(ClassifiedRow {
                meta: row.meta.clone(),
                section: row.section,
                dest_folder_key: row.dest_folder_key.clone(),
                dest_folder_display: row.dest_folder_display.clone(),
                dest_path_key: row.dest_path_key.clone(),
            });
    }
    grouped
        .into_iter()
        .map(|(request_id, mut rows)| {
            rows.sort_by(|left, right| {
                left.meta
                    .created_at
                    .cmp(&right.meta.created_at)
                    .then_with(|| left.meta.id.cmp(&right.meta.id))
            });
            let section = rows
                .iter()
                .map(|row| row.section)
                .min()
                .unwrap_or(KnowledgeProposalSection::OwnParty);
            let micros = u64::try_from(rows[0].meta.request_created_at.timestamp_micros().max(0))
                .unwrap_or(0);
            let sort_text = format!("{}:{micros:020}", section.rank_byte());
            let hidden_rules = summary
                .hidden_rules_by_request
                .get(&request_id)
                .copied()
                .unwrap_or(0);
            PendingGroup {
                kind: KnowledgeProposalGroupKind::Batch,
                section,
                sort_text,
                tie_id: request_id,
                folder_display: None,
                hidden_rules,
                rows,
            }
        })
        .collect()
}

fn group_by_folder(summary: &ClassifiedSummary) -> Vec<PendingGroup> {
    let mut grouped: BTreeMap<(KnowledgeProposalSection, String), Vec<ClassifiedRow>> =
        BTreeMap::new();
    for row in &summary.visible {
        grouped
            .entry((row.section, row.dest_folder_key.clone()))
            .or_default()
            .push(ClassifiedRow {
                meta: row.meta.clone(),
                section: row.section,
                dest_folder_key: row.dest_folder_key.clone(),
                dest_folder_display: row.dest_folder_display.clone(),
                dest_path_key: row.dest_path_key.clone(),
            });
    }
    let mut seen_folders = BTreeSet::new();
    grouped
        .into_iter()
        .map(|((section, folder_key), mut rows)| {
            rows.sort_by(|left, right| {
                left.dest_path_key
                    .as_bytes()
                    .cmp(right.dest_path_key.as_bytes())
                    .then_with(|| left.meta.id.cmp(&right.meta.id))
            });
            let hidden_rules = if seen_folders.insert(folder_key.clone()) {
                summary
                    .hidden_rules_by_folder
                    .get(&folder_key)
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            let folder_display = rows[0].dest_folder_display.clone();
            let sort_text = format!("{}:{folder_key}", section.rank_byte());
            PendingGroup {
                kind: KnowledgeProposalGroupKind::Folder,
                section,
                sort_text,
                tie_id: Uuid::nil(),
                folder_display,
                hidden_rules,
                rows,
            }
        })
        .collect()
}

async fn hydrate_groups(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    (caller, space_id, role, now): (&Caller, Uuid, SpaceRole, DateTime<Utc>),
    (mut groups, held_edits): (Vec<PendingGroup>, HeldEdits),
) -> Result<Vec<KnowledgeProposalGroup>, PersonRequestError> {
    if groups.is_empty() {
        return Ok(Vec::new());
    }
    let lookups = load_lookups(
        (transaction, state),
        (caller, space_id, role, now),
        (&mut groups, held_edits),
    )
    .await?;
    let state = state.clone();
    // Comparing long texts takes CPU for longer than an async worker may be held.
    spawn_blocking(move || {
        groups
            .into_iter()
            .map(|group| build_group(group, role, (&lookups, state.settings())))
            .collect()
    })
    .await
    .map_err(anyhow::Error::from)?
}

struct LookupIds {
    proposals: Vec<Uuid>,
    knowledge: Vec<Uuid>,
    people: Vec<String>,
    agents: Vec<Uuid>,
    folders: Vec<String>,
}

fn collect_lookup_ids(groups: &[PendingGroup]) -> LookupIds {
    let mut proposals = Vec::new();
    let mut knowledge = BTreeSet::new();
    let mut people = BTreeSet::new();
    let mut agents = BTreeSet::new();
    let mut folders = BTreeSet::new();
    for group in groups {
        for row in &group.rows {
            proposals.push(row.meta.id);
            knowledge.insert(row.meta.knowledge_id);
            people.insert(row.meta.requested_by.to_string());
            if let Some(waits_on) = row.meta.request_waits_on {
                people.insert(waits_on.to_string());
            }
            if let Some(agent_id) = row.meta.requester_agent_id {
                agents.insert(agent_id);
            }
            folders.insert(row.dest_folder_key.clone());
        }
    }
    LookupIds {
        proposals,
        knowledge: knowledge.into_iter().collect(),
        people: people.into_iter().collect(),
        agents: agents.into_iter().collect(),
        folders: folders.into_iter().collect(),
    }
}

async fn load_lookups(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    (caller, space_id, role, now): (&Caller, Uuid, SpaceRole, DateTime<Utc>),
    (groups, held_edits): (&mut [PendingGroup], HeldEdits),
) -> Result<HydrateLookups, PersonRequestError> {
    let tenant_id = caller.tenant_id.as_str();
    let tenant_uuid = require_stored_id(tenant_id)?;
    let ids = collect_lookup_ids(groups);
    let knowledge_repo = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let entries: HashMap<Uuid, entry::Model> = knowledge_repo
        .by_ids(&ids.knowledge)
        .await?
        .into_iter()
        .map(|model| (model.id, model))
        .collect();
    let proposals =
        load_effective_proposals(transaction, &ids.proposals, caller, (&entries, held_edits))
            .await?;
    let folder_list = effective_folders(groups, (&proposals, &entries), &ids.folders, held_edits);
    let linkable_entries =
        review_entry_links((transaction, state), Some(caller), entries.values()).await?;
    let (versions, files) = load_comparison_material(
        (transaction, state.settings(), caller),
        &proposals,
        &entries,
    )
    .await?;
    let (_, current_rule_chars) = knowledge_repo.rules_usage(&space_id.to_string()).await?;
    let folder_rows = knowledge_repo
        .published_in_folders(space_id, &folder_list)
        .await?;
    let people = people_names(transaction, tenant_id, &ids.people).await?;
    let agents = agent_names_for_caller(transaction, &[space_id], caller).await?;
    let marks = state
        .agent_vendor_marks(transaction, tenant_uuid, &ids.agents, now)
        .await?;
    let held = !active_space_holds(transaction, [(tenant_uuid, space_id)])
        .await?
        .is_empty();
    let viewed = load_viewed_hashes(transaction, caller, &ids.proposals).await?;
    Ok(HydrateLookups {
        held,
        proposals,
        entries,
        linkable_entries,
        versions,
        files,
        folders: group_folder_rows(folder_rows),
        people,
        agents,
        marks,
        viewed,
        reader_id: require_stored_id(caller.person_id())?,
        role,
        current_rule_chars,
    })
}

async fn load_viewed_hashes(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    proposal_ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, PersonRequestError> {
    if caller.is_agent() {
        return Ok(HashMap::new());
    }
    Ok(KnowledgeProposalViewRepository::builder()
        .connection(transaction)
        .build()
        .viewed_for(
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(caller.person_id())?,
            proposal_ids,
        )
        .await?)
}

async fn load_comparison_material(
    (transaction, settings, caller): (&DatabaseTransaction, &LibrarySettings, &Caller),
    proposals: &HashMap<Uuid, proposal::Model>,
    entries: &HashMap<Uuid, entry::Model>,
) -> Result<(Vec<version::Model>, ReviewFiles), PersonRequestError> {
    let pairs = collect_version_pairs(proposals, entries);
    let versions = KnowledgeVersionRepository::builder()
        .connection(transaction)
        .build()
        .by_pairs(&pairs)
        .await?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let mut files = review_files(
        (transaction, settings, Some(caller)),
        tenant,
        proposals.values(),
        &versions,
    )
    .await?;
    let kept = removed_entry_file_ids(entries, &versions)?;
    files.extend(kept_files(transaction, settings, tenant, &kept).await?);
    Ok((versions, files))
}

fn removed_entry_file_ids(
    entries: &HashMap<Uuid, entry::Model>,
    versions: &[version::Model],
) -> Result<Vec<Uuid>, DbErr> {
    let mut ids = Vec::new();
    for version in versions {
        let kept = entries.get(&version.knowledge_id).is_some_and(|entry| {
            entry.deleted_at.is_some() && files_version(entry) == Some(version.version)
        });
        if kept {
            ids.extend(file_ids(version.file_ids.as_ref())?);
        }
    }
    Ok(ids)
}

async fn load_effective_proposals(
    transaction: &DatabaseTransaction,
    ids: &[Uuid],
    caller: &Caller,
    (entries, held_edits): (&HashMap<Uuid, entry::Model>, HeldEdits),
) -> Result<HashMap<Uuid, proposal::Model>, PersonRequestError> {
    let rows = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(ids)
        .await?;
    Ok(rows
        .into_iter()
        .map(|mut model| {
            // A due Not me lists its proposal as open before the settle stores that.
            "pending".clone_into(&mut model.status);
            let effective = if held_edits == HeldEdits::Shown {
                held_edit::seen(&model, Some(caller), entries.get(&model.knowledge_id)).into_owned()
            } else {
                model
            };
            (effective.id, effective)
        })
        .collect())
}

fn effective_folders(
    groups: &mut [PendingGroup],
    (proposals, entries): (
        &HashMap<Uuid, proposal::Model>,
        &HashMap<Uuid, entry::Model>,
    ),
    fallback: &[String],
    held_edits: HeldEdits,
) -> Vec<String> {
    if held_edits != HeldEdits::Shown {
        return fallback.to_vec();
    }
    let mut keys = BTreeSet::new();
    for group in groups.iter_mut() {
        for row in &mut group.rows {
            if let (Some(child), Some(entry)) = (
                proposals.get(&row.meta.id),
                entries.get(&row.meta.knowledge_id),
            ) {
                let dest_path = child.new_path.as_deref().unwrap_or(&entry.path);
                row.dest_folder_display = parent_folder(dest_path).map(str::to_owned);
                row.dest_folder_key = row
                    .dest_folder_display
                    .as_deref()
                    .map(str::to_lowercase)
                    .unwrap_or_default();
                row.dest_path_key = dest_path.to_lowercase();
            }
            keys.insert(row.dest_folder_key.clone());
        }
    }
    keys.into_iter().collect()
}

pub(super) async fn review_entry_links<'a>(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    caller: Option<&Caller>,
    entries: impl IntoIterator<Item = &'a entry::Model>,
) -> anyhow::Result<HashSet<Uuid>> {
    if !state
        .settings()
        .released
        .contains(crate::SHORT_LINKS_SURFACE)
    {
        return Ok(HashSet::new());
    }
    let mut seen = HashSet::new();
    let live_entries: Vec<_> = entries
        .into_iter()
        .filter(|entry| entry.deleted_at.is_none() && seen.insert(entry.id))
        .cloned()
        .collect();
    Ok(readable_entries(state, transaction, caller, live_entries)
        .await?
        .into_iter()
        .map(|entry| entry.id)
        .collect())
}

fn collect_version_pairs(
    proposals: &HashMap<Uuid, proposal::Model>,
    entries: &HashMap<Uuid, entry::Model>,
) -> Vec<(Uuid, i64)> {
    let mut pairs = BTreeSet::new();
    for child in proposals.values() {
        if let Some(version) = child.base_version {
            pairs.insert((child.knowledge_id, version));
        }
        if let Some(entry) = entries.get(&child.knowledge_id) {
            let versions = [entry.latest_version, files_version(entry)];
            pairs.extend(versions.into_iter().flatten().map(|v| (entry.id, v)));
        }
    }
    pairs.into_iter().collect()
}

/// A deletion row lists no files, so a removed entry's are on the row before it.
fn files_version(entry: &entry::Model) -> Option<i64> {
    let before_deletion = i64::from(entry.deleted_at.is_some());
    entry.latest_version.map(|latest| latest - before_deletion)
}

fn group_folder_rows(
    rows: Vec<PublishedFolderEntryRow>,
) -> HashMap<String, Vec<PublishedFolderEntryRow>> {
    let mut grouped: HashMap<String, Vec<PublishedFolderEntryRow>> = HashMap::new();
    for row in rows {
        let folder_key = parent_folder(&row.path)
            .map(str::to_lowercase)
            .unwrap_or_default();
        grouped.entry(folder_key).or_default().push(row);
    }
    grouped
}

fn build_group(
    group: PendingGroup,
    role: SpaceRole,
    (lookups, settings): (&HydrateLookups, &LibrarySettings),
) -> Result<KnowledgeProposalGroup, PersonRequestError> {
    let mut reviews = Vec::with_capacity(group.rows.len());
    for row in &group.rows {
        reviews.push(build_review(row, lookups, settings)?);
    }
    let approvable = reviews
        .iter()
        .filter(|review| offers_approval(review))
        .count();
    let viewed_approvable = reviews
        .iter()
        .filter(|review| offers_approval(review) && review.viewed)
        .count();
    let first = &group.rows[0].meta;
    let title = match group.kind {
        KnowledgeProposalGroupKind::Batch => {
            let proposer = proposer_label(first, lookups)?;
            let word = if reviews.len() == 1 {
                "change"
            } else {
                "changes"
            };
            format!("{} Knowledge {word} from {proposer}", reviews.len())
        }
        KnowledgeProposalGroupKind::Folder => group
            .folder_display
            .as_deref()
            .map(derive_knowledge_display_name)
            .unwrap_or_else(|| TOP_LEVEL.to_owned()),
    };
    let request = match group.kind {
        KnowledgeProposalGroupKind::Batch => Some(request_link(settings, first)?),
        KnowledgeProposalGroupKind::Folder => None,
    };
    let folder = match group.kind {
        KnowledgeProposalGroupKind::Folder => Some(group.folder_display.unwrap_or_default()),
        KnowledgeProposalGroupKind::Batch => None,
    };
    let viewed_count = (group.kind == KnowledgeProposalGroupKind::Batch && approvable > 0)
        .then(|| format!("{viewed_approvable} of {approvable} viewed"));
    let own_party_reason = (role == SpaceRole::Contributor
        && group.section == KnowledgeProposalSection::OwnParty)
        .then(|| {
            if first.requester_agent_id.is_some() {
                "Your agent proposed this, so an owner or admin approves it".to_owned()
            } else {
                "You proposed this, so an owner or admin approves it".to_owned()
            }
        });
    Ok(KnowledgeProposalGroup {
        kind: group.kind,
        section: group.section,
        title,
        request,
        folder,
        viewed_count,
        own_party_reason,
        hidden_rules: group.hidden_rules,
        hidden_rules_line: hidden_rules_line(group.hidden_rules),
        proposals: reviews,
    })
}

fn proposer_label(
    meta: &OpenProposalMeta,
    lookups: &HydrateLookups,
) -> Result<String, PersonRequestError> {
    if meta.reverses_decision.is_some() {
        return Ok("Lorebay".into());
    }
    if let Some(agent_id) = meta.requester_agent_id
        && let Some(name) = lookups.agents.get(&agent_id)
    {
        return Ok(name.clone());
    }
    lookups
        .people
        .get(&meta.requested_by.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Person name is missing").into())
}

fn request_link(
    settings: &LibrarySettings,
    meta: &OpenProposalMeta,
) -> Result<KnowledgeProposalLink, PersonRequestError> {
    let number = meta
        .request_number
        .ok_or_else(|| anyhow::anyhow!("Proposal request number is missing"))?;
    Ok(KnowledgeProposalLink {
        id: meta.request_id.to_string(),
        key: format_key(KeyKind::Request, number),
        short_link: request_short_link(settings, &meta.request_link_token),
    })
}

struct ResolvedTarget<'a> {
    dest_path: &'a str,
    after_name: String,
    title: String,
    after_summary: &'a str,
    after_body: &'a str,
}

fn resolve_target<'a>(
    child: &'a proposal::Model,
    entry: &'a entry::Model,
    latest_version: Option<&'a version::Model>,
) -> ResolvedTarget<'a> {
    let dest_path = child.new_path.as_deref().unwrap_or(&entry.path);
    let dest_display = if child.clear_display_name {
        None
    } else if child.action == "create" {
        child.new_display_name.as_deref()
    } else {
        child
            .new_display_name
            .as_deref()
            .or(entry.display_name.as_deref())
    };
    let after_summary = child
        .new_summary
        .as_deref()
        .or_else(|| latest_version.and_then(|version| version.summary.as_deref()))
        .unwrap_or_default();
    let after_body = child
        .new_content
        .as_deref()
        .or_else(|| latest_version.and_then(|version| version.content.as_deref()))
        .unwrap_or_default();
    let after_name = dest_display
        .map(str::to_owned)
        .unwrap_or_else(|| derive_knowledge_title(dest_path, Some(after_body)));
    let title = if child.action == "delete" {
        resolved_display_name(entry)
    } else {
        after_name.clone()
    };
    ResolvedTarget {
        dest_path,
        after_name,
        title,
        after_summary,
        after_body,
    }
}

fn build_review(
    row: &ClassifiedRow,
    lookups: &HydrateLookups,
    settings: &LibrarySettings,
) -> Result<KnowledgeProposalReview, PersonRequestError> {
    let child = lookups
        .proposals
        .get(&row.meta.id)
        .ok_or_else(|| anyhow::anyhow!("Proposal is missing"))?;
    let entry = lookups
        .entries
        .get(&row.meta.knowledge_id)
        .ok_or_else(|| anyhow::anyhow!("Knowledge entry is missing"))?;
    let base_hash_version = find_content_version(&lookups.versions, entry.id, child.base_version);
    let latest_num = entry.latest_version.or(child.base_version);
    let latest_version = find_content_version(&lookups.versions, entry.id, latest_num);
    let hash = proposal_hash(child, entry, base_hash_version)?;
    let rule_change = super::knowledge_rules::is_rule_change(entry, child);
    let resolved = resolve_target(child, entry, latest_version);
    let siblings: Vec<&PublishedFolderEntryRow> = lookups
        .folders
        .get(&row.dest_folder_key)
        .map(|items| items.iter().filter(|item| item.id != entry.id).collect())
        .unwrap_or_default();
    let (placement, folder) = placement_and_folder(
        (child, entry, resolved.dest_path, &resolved.after_name),
        &row.dest_path_key,
        (&siblings, settings.core.spaces.neighbors_shown),
    );
    let rights = approval_rights(row, lookups, (child, entry), rule_change);
    let viewed = review_viewed(lookups, &rights, child.id, &hash);
    let reverses = row.meta.reverses_decision;
    let change_extra = (
        resolved.after_summary,
        resolved.after_body,
        hash.clone(),
        folder,
    );
    let parts = ReviewParts {
        title: resolved.title,
        rule_change,
        before: proposal_before(child, entry, &lookups.versions),
        placement,
        effects: review_effects(
            row,
            (child, entry),
            latest_version,
            resolved.after_body,
            (lookups, settings),
        ),
        change: build_change(
            (child, entry, resolved.dest_path, resolved.after_name),
            change_extra,
            (&lookups.versions, settings.core.spaces, &lookups.files),
        ),
        viewed,
        proposed_by: build_proposer(child, lookups, reverses)?,
        decisions: build_decisions(child, &hash, rights, lookups.held, reverses),
    };
    assemble_review(row, child, entry, parts, (settings, lookups))
}

fn review_effects(
    row: &ClassifiedRow,
    (child, entry): (&proposal::Model, &entry::Model),
    latest_version: Option<&version::Model>,
    after_body: &str,
    (lookups, settings): (&HydrateLookups, &LibrarySettings),
) -> Vec<String> {
    let served = super::step_ups::step_up_served(settings);
    proposal_effects(
        (child, entry),
        latest_version,
        after_body,
        (
            lookups.current_rule_chars,
            !served && !unfit_reversal(row, child, entry),
            settings.core.texts.rules as u64,
        ),
    )
}

fn review_viewed(
    lookups: &HydrateLookups,
    rights: &ApprovalRights,
    proposal_id: Uuid,
    hash: &str,
) -> bool {
    matches!(rights, ApprovalRights::Approvable { .. })
        && lookups
            .viewed
            .get(&proposal_id)
            .is_some_and(|stored| stored == hash)
}

fn approval_rights(
    row: &ClassifiedRow,
    lookups: &HydrateLookups,
    (child, entry): (&proposal::Model, &entry::Model),
    rule_change: bool,
) -> ApprovalRights {
    let reverses = row.meta.reverses_decision;
    let viewable = if row.meta.status == "approved" && reverses.is_none() {
        // An effectively reopened approval resets its base when the due hold settles.
        proposal_allowed(lookups.role, lookups.reader_id, child, entry, reverses)
    } else {
        proposal_viewable(lookups.role, lookups.reader_id, child, entry, reverses)
    };
    if viewable {
        ApprovalRights::Approvable { rule_change }
    } else {
        ApprovalRights::DeclineOnly
    }
}

fn unfit_reversal(row: &ClassifiedRow, child: &proposal::Model, entry: &entry::Model) -> bool {
    row.meta.reverses_decision.is_some() && proposal_outdated(child, entry)
}

fn offers_approval(review: &KnowledgeProposalReview) -> bool {
    review
        .decisions
        .iter()
        .any(|decision| decision.operation == "approve_knowledge")
}

struct ReviewParts {
    title: String,
    rule_change: bool,
    before: Option<KnowledgeProposalBefore>,
    placement: String,
    effects: Vec<String>,
    change: KnowledgeProposalChange,
    viewed: bool,
    proposed_by: KnowledgeProposalProposer,
    decisions: Vec<RequestDecision>,
}

fn assemble_review(
    row: &ClassifiedRow,
    child: &proposal::Model,
    entry: &entry::Model,
    parts: ReviewParts,
    (settings, lookups): (&LibrarySettings, &HydrateLookups),
) -> Result<KnowledgeProposalReview, PersonRequestError> {
    Ok(KnowledgeProposalReview {
        id: child.id.to_string(),
        title: parts.title,
        request: request_link(settings, &row.meta)?,
        entry: KnowledgeProposalEntryRef {
            id: entry.id.to_string(),
            key: format_key(KeyKind::Knowledge, entry.number),
            path: entry.path.clone(),
            short_link: lookups
                .linkable_entries
                .contains(&entry.id)
                .then(|| short_link(settings, LinkKind::Knowledge, &entry.link_token))
                .flatten(),
        },
        proposed_by: parts.proposed_by,
        revised_at: child.revised_at.map(|at| ApiTime(wire_time_dt(at))),
        rationale: child.rationale.clone(),
        written_for: child.base_version,
        state: "open".to_owned(),
        out_of_date: open_proposal_outdated(&row.meta),
        rule_change: parts.rule_change,
        viewed: parts.viewed,
        similar: None,
        before: parts.before,
        placement: parts.placement,
        effects: parts.effects,
        change: parts.change,
        decisions: parts.decisions,
    })
}

fn build_proposer(
    child: &proposal::Model,
    lookups: &HydrateLookups,
    reverses: Option<Uuid>,
) -> Result<KnowledgeProposalProposer, PersonRequestError> {
    let person_name = lookups
        .people
        .get(&child.requested_by.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Person name is missing"))?;
    let for_person = KnowledgeProposalActor {
        id: child.requested_by.to_string(),
        name: person_name.clone(),
        former: false,
    };
    let at = ApiTime(wire_time_dt(child.created_at));
    if reverses.is_some() {
        return Ok(KnowledgeProposalProposer::Lorebay { for_person, at });
    }
    if let Some(agent_id) = child.requester_agent_id {
        let name = lookups
            .agents
            .get(&agent_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Agent name is missing"))?;
        let vendor = lookups
            .marks
            .get(&agent_id)
            .map(KnowledgeProposalVendor::from);
        Ok(KnowledgeProposalProposer::Agent {
            id: agent_id.to_string(),
            name,
            vendor,
            for_person,
            at,
        })
    } else {
        Ok(KnowledgeProposalProposer::Person {
            id: child.requested_by.to_string(),
            name: person_name,
            for_person,
            at,
        })
    }
}

fn serialize_optional_strength<S: Serializer>(
    value: &Option<VendorStrength>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(strength) => serializer.serialize_str(strength.as_str()),
        None => serializer.serialize_none(),
    }
}

fn wire_time_dt(time: DateTimeWithTimeZone) -> DateTime<Utc> {
    let _ = wire_time(time);
    time.with_timezone(&Utc)
}

impl From<&AgentVendorMark> for KnowledgeProposalVendor {
    fn from(mark: &AgentVendorMark) -> Self {
        // A live sign-in that only describes itself vouches for no code.
        let code = mark
            .vendor_code
            .clone()
            .filter(|_| mark.strength != Some(VendorStrength::SelfDescribed));
        Self {
            code,
            name: mark.vendor_name.clone(),
            strength: mark.strength,
        }
    }
}

fn placement_and_folder(
    (child, entry, dest_path, after_name): (&proposal::Model, &entry::Model, &str, &str),
    dest_path_key: &str,
    (siblings, shown): (&[&PublishedFolderEntryRow], usize),
) -> (String, Vec<String>) {
    let pos = siblings.partition_point(|sibling| sibling.path_key.as_str() < dest_path_key);
    let prev = pos
        .checked_sub(1)
        .and_then(|idx| siblings.get(idx))
        .map(|s| {
            display_name_or_derived(
                &s.path,
                s.display_name.as_deref(),
                s.derived_display_name.as_deref(),
            )
        });
    let next = siblings.get(pos).map(|s| {
        display_name_or_derived(
            &s.path,
            s.display_name.as_deref(),
            s.derived_display_name.as_deref(),
        )
    });
    let neighbors = match (prev, next) {
        (Some(p), Some(n)) => format!(", between {p} and {n}"),
        (Some(p), None) => format!(", after {p}"),
        (None, Some(n)) => format!(", before {n}"),
        (None, None) => String::new(),
    };
    let dest_folder = parent_folder(dest_path);
    let folder_label = dest_folder
        .map(derive_knowledge_display_name)
        .unwrap_or_else(|| TOP_LEVEL.to_owned());
    let old_folder = parent_folder(&entry.path);
    let old_folder_key = old_folder.map(str::to_lowercase).unwrap_or_default();
    let dest_folder_key = dest_folder.map(str::to_lowercase).unwrap_or_default();
    let placement = match child.action.as_str() {
        "create" => {
            if siblings.is_empty() && dest_folder.is_some() {
                format!("Creates {folder_label}")
            } else {
                format!("Joins {folder_label} ({}){neighbors}", siblings.len())
            }
        }
        "delete" => format!("Removes from {folder_label} ({})", siblings.len() + 1),
        _ if old_folder_key != dest_folder_key => {
            if siblings.is_empty() && dest_folder.is_some() {
                let old_label = old_folder
                    .map(derive_knowledge_display_name)
                    .unwrap_or_else(|| TOP_LEVEL.to_owned());
                format!("Moves from {old_label} to new {folder_label}")
            } else {
                format!("Moves to {folder_label} ({}){neighbors}", siblings.len())
            }
        }
        _ => format!("Updates {folder_label} ({}){neighbors}", siblings.len() + 1),
    };
    let folder = folder_window(child.action.as_str(), after_name, pos, (siblings, shown));
    (placement, folder)
}

fn folder_window(
    action: &str,
    after_name: &str,
    pos: usize,
    (siblings, shown): (&[&PublishedFolderEntryRow], usize),
) -> Vec<String> {
    let mut names: Vec<String> = siblings
        .iter()
        .map(|s| {
            display_name_or_derived(
                &s.path,
                s.display_name.as_deref(),
                s.derived_display_name.as_deref(),
            )
        })
        .collect();
    if action != "delete" {
        names.insert(pos, after_name.to_owned());
    }
    let total = names.len();
    if total <= shown {
        return names;
    }
    let center = pos.min(total - 1);
    let start = center.saturating_sub(shown / 2).min(total - shown);
    names[start..start + shown].to_vec()
}

fn proposal_effects(
    (child, entry): (&proposal::Model, &entry::Model),
    latest_version: Option<&version::Model>,
    after_body: &str,
    (current_rule_chars, show_unapprovable_rule_note, rules_limit): (u64, bool, u64),
) -> Vec<String> {
    let old_is_rule = entry.rule && entry.deleted_at.is_none() && entry.latest_version.is_some();
    let old_chars = if old_is_rule {
        latest_version
            .and_then(|version| version.content.as_deref())
            .map_or(0, |content| content.chars().count() as u64)
    } else {
        0
    };
    let new_is_rule = child.action != "delete" && child.new_rule.unwrap_or(entry.rule);
    let new_chars = if new_is_rule {
        after_body.chars().count() as u64
    } else {
        0
    };
    let mut effects = Vec::new();
    if old_is_rule || new_is_rule {
        let after_chars = current_rule_chars
            .saturating_sub(old_chars)
            .saturating_add(new_chars);
        let before_share = usage(0, current_rule_chars, rules_limit).share;
        let after_share = usage(0, after_chars, rules_limit).share;
        effects.push(rules_effect(before_share, after_share, new_is_rule));
    }
    // The page offers no way to approve a Rule change, so it says why; an unfit reversal only dismisses.
    if show_unapprovable_rule_note && super::knowledge_rules::is_rule_change(entry, child) {
        effects.push(super::knowledge_rules::RULE_STEP_UP_UNAVAILABLE_DETAIL.to_owned());
    }
    effects
}

fn build_change(
    (child, entry, dest_path, after_name): (&proposal::Model, &entry::Model, &str, String),
    (after_summary, after_body, hash, folder): (&str, &str, String, Vec<String>),
    (versions, limits, files): (&[version::Model], SpaceLimits, &ReviewFiles),
) -> KnowledgeProposalChange {
    let entry_after = if child.action == "delete" {
        None
    } else {
        Some(KnowledgeProposalEntryAfter {
            path: dest_path.to_owned(),
            name: after_name,
            summary: after_summary.to_owned(),
            body: after_body.to_owned(),
            rule: child.new_rule.unwrap_or(entry.rule),
            files: files_after(child, entry, versions, files),
        })
    };
    let diff = proposal_difference(child, entry, (versions, limits, files));
    KnowledgeProposalChange {
        hash,
        entry: entry_after,
        difference: diff.rows,
        attached: listed_files(child.attached_file_ids.as_ref(), files),
        removed: listed_files(child.removed_file_ids.as_ref(), files),
        folder,
        text_changed: diff.text_changed,
    }
}

fn listed_files(ids: Option<&Value>, files: &ReviewFiles) -> Vec<KnowledgeProposalEntryFile> {
    file_ids(ids)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| files.get(&id).map(|file| file.file.clone()))
        .collect()
}

fn files_after(
    child: &proposal::Model,
    entry: &entry::Model,
    versions: &[version::Model],
    files: &ReviewFiles,
) -> Vec<KnowledgeProposalEntryFile> {
    // Not the version whose text is in force: erasing text leaves each row's files.
    let current = versions
        .iter()
        .find(|version| {
            version.knowledge_id == entry.id && files_version(entry) == Some(version.version)
        })
        .and_then(|version| version.file_ids.as_ref());
    let removed = file_ids(child.removed_file_ids.as_ref()).unwrap_or_default();
    file_ids(current)
        .unwrap_or_default()
        .into_iter()
        .filter(|id| !removed.contains(id))
        .chain(file_ids(child.attached_file_ids.as_ref()).unwrap_or_default())
        .filter_map(|id| {
            files
                .get(&id)
                .filter(|file| file.live)
                .map(|file| file.file.clone())
        })
        .collect()
}

enum ApprovalRights {
    Approvable { rule_change: bool },
    DeclineOnly,
}

fn build_decisions(
    child: &proposal::Model,
    hash: &str,
    rights: ApprovalRights,
    held: bool,
    reverses: Option<Uuid>,
) -> Vec<RequestDecision> {
    if held {
        return Vec::new();
    }
    let mut decisions = Vec::new();
    if let ApprovalRights::Approvable { rule_change } = rights {
        decisions.push(proposal_decision(
            "approve_knowledge",
            "Approve",
            child,
            hash,
            rule_change,
        ));
    }
    decisions.push(proposal_decision(
        if reverses.is_some() {
            "dismiss_knowledge"
        } else {
            "decline_knowledge"
        },
        if reverses.is_some() {
            "Dismiss"
        } else {
            "Decline"
        },
        child,
        hash,
        false,
    ));
    decisions
}

fn hidden_rules_line(count: u64) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 Rule change waits for an owner or admin".to_owned()),
        _ => Some(format!("{count} Rule changes wait for an owner or admin")),
    }
}

fn other_people_line(count: u64, has_visible: bool) -> Option<String> {
    if count == 0 {
        return None;
    }
    let word = if count == 1 { "change" } else { "changes" };
    Some(if has_visible {
        format!("{count} more {word} waiting on other people")
    } else {
        format!("{count} {word} waiting on other people")
    })
}

fn build_page(
    summary: ClassifiedSummary,
    page: Page<KnowledgeProposalGroup>,
) -> KnowledgeProposalsPage {
    let has_visible = !page.items.is_empty();
    KnowledgeProposalsPage {
        waits: summary.waits,
        other_people: summary.other_people,
        other_people_line: other_people_line(summary.other_people, has_visible),
        hidden_rules: summary.hidden_rules,
        hidden_rules_line: hidden_rules_line(summary.hidden_rules),
        page,
    }
}
