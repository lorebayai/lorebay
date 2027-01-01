use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{Scope, ScopeKind, Tombstone, covering_tombstones};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{Condition, ConnectionTrait, DatabaseTransaction, DbErr, FromQueryResult, JoinType};
use serde::Serialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::AgentMark;
use super::agent_file_reports::LinkReports;
use super::agent_file_stores::{file_scopes, read_file_detail, read_file_text, version_scopes};
use super::agent_files::{file_adder, file_person_names, path_file};
use super::agent_names::{agent_name, agent_names_for_caller};
use super::attached_addresses::{AttachedAddress, attached_file_at};
use super::file_gone::{erased_values_with_by, gone_code, gone_line, tombstone_rank};
use super::file_scan::classify_file_kind;
use super::goals::{GoalError, GoalText, current_checks};
use super::id::{decode_task_id, encode_task_id};
use super::key::{ItemRef, KeyKind, format_key, parse_key};
use super::knowledge::resolved_display_name;
use super::knowledge_proposals::{KnowledgeProposalActor, KnowledgeProposalVendor};
use super::live::{ReadRecord, readable_live_goals, readable_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::{PeopleFlags, names_and_former, people_with_former};
use super::request_decide::live_database_now;
use super::space_access::{READ_ROLES, check_space};
use super::spaces::space_identity;
use super::task_marks::{add_agent_marks, agent_mark, file_slot, vendor_marks};
use super::task_state::TaskState;
use super::turned_down::TurnedDown;
use crate::domain::stored::{require_stored_id, stored_micros, valid_wire_time, wire_time};
use crate::entity::{
    space_agent_file, space_agent_file_report, space_agent_file_version, space_goal, space_task,
    space_task_result as result, space_task_result_deliverable as line,
};
use crate::events::tombstone_read_error;
use crate::operation::OperationAccess;
use crate::repository::agent_file_version::FileVersionHistoryRow;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalCheckRepository, GoalFindingRepository,
    GoalRepository, KnowledgeRepository, PersonRequestRepository, RESULT_BATCH,
    RankedFileListRequest, SpaceFileAfter, SpaceFileListRequest, TaskFileAfter, TaskRepository,
    listed_file_condition, live_version_condition, task_file_rank, unique_uuids,
};
use crate::{
    AgentFile, AgentFileError, AgentFileRead, AgentFileRole, AgentVendorMark, CallTarget, Caller,
    FileAt, FileStreams, FileVersionState, LibraryState, OperationHandle, Page, PageOptions,
    SpaceIdentity, TargetKind, TaskReviewState,
};

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceFileFilters {
    pub name: Option<String>,
    pub task: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileTaskIdentity {
    pub task_id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
}

impl FileTaskIdentity {
    pub(super) fn from_model(task: space_task::Model, settings: &crate::LibrarySettings) -> Self {
        Self {
            task_id: encode_task_id(task.random_id),
            key: format_key(KeyKind::Task, task.number),
            short_link: super::short_links::short_link(
                settings,
                super::short_links::LinkKind::Task,
                &task.link_token,
            ),
            title: task.title,
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceFileSummary {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceIdentity>,
    #[serde(flatten)]
    pub file: AgentFile,
    pub name: String,
    pub title: String,
    pub kind: String,
}

/// What a group of the library's files is listed under: their task, check or Knowledge entry.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FileGroupHeading {
    Check {
        goal: AttachmentGoal,
        check: AttachmentCheck,
    },
    Entry {
        entry: AttachmentEntry,
    },
    Task {
        task: FileTaskIdentity,
    },
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileGroup {
    #[serde(flatten)]
    pub heading: FileGroupHeading,
    pub files: Vec<SpaceFileSummary>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RankedSpaceFile {
    pub task: FileTaskIdentity,
    pub file: SpaceFileSummary,
    pub to_review: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Check,
    Entry,
    Proposal,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachmentEntry {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachmentProposal {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[schema(value_type = String, format = "uuid")]
    pub request_id: Uuid,
    pub request_key: String,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachmentGoal {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachmentCheck {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileAttachment {
    pub kind: AttachmentKind,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<AttachmentGoal>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<AttachmentCheck>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<AttachmentEntry>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<AttachmentProposal>,
    pub attached_by: super::FileAdder,
    pub attached_at: lorebay_http::ApiTime,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EvidenceFor {
    pub goal: AttachmentGoal,
    pub check: AttachmentCheck,
    pub wording: GoalText,
    pub state: String,
    pub state_line: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileDetail {
    #[serde(flatten)]
    pub file: SpaceFileSummary,
    pub space: SpaceIdentity,
    pub task: Option<FileTaskIdentity>,
    pub attached_to: Option<FileAttachment>,
    pub versions: Vec<FileVersion>,
    #[builder(default = Vec::new())]
    #[serde(skip)]
    pub evidence_for: Vec<EvidenceFor>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FileDetailBody {
    Erased(ErasedFileVersion),
    Live(Box<AgentFileDetail>),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ErasedFileVersion {
    pub number: u64,
    pub tombstone: String,
    pub tombstone_code: String,
    pub tombstone_values: Map<String, Value>,
}

pub type FileVersionActor = KnowledgeProposalActor;
pub type FileVersionVendor = KnowledgeProposalVendor;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileVersionAuthor {
    Agent {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        vendor: Option<FileVersionVendor>,
        #[serde(rename = "for")]
        for_person: FileVersionActor,
    },
    Person {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        former: bool,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FileVersion {
    Erased(ErasedFileVersion),
    Live {
        id: String,
        number: u64,
        created_at: i64,
        author: FileVersionAuthor,
        size: i64,
        hash: String,
        scanned: bool,
        state: FileVersionState,
        #[serde(skip_serializing_if = "Option::is_none")]
        restored_from: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        restored_from_version: Option<u64>,
    },
}

pub async fn list_space_files(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: SpaceFileFilters,
) -> Result<Page<FileGroup>, AgentFileError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                let mut page =
                    list_file_page(state, handle, caller, space, (&options, &filters)).await?;
                let files = page.items.iter_mut().flat_map(|group| &mut group.files);
                let slots = files
                    .filter_map(|summary| file_slot(&mut summary.file))
                    .collect();
                add_agent_marks(state, handle.transaction(), &caller.tenant_id, slots).await?;
                Ok(page)
            },
        )
        .await
}

pub async fn list_space_files_ranked(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: SpaceFileFilters,
) -> Result<Page<RankedSpaceFile>, AgentFileError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                let mut page =
                    list_ranked_file_page(state, handle, caller, space, (&options, &filters))
                        .await?;
                let slots = page
                    .items
                    .iter_mut()
                    .filter_map(|item| file_slot(&mut item.file.file))
                    .collect();
                add_agent_marks(state, handle.transaction(), &caller.tenant_id, slots).await?;
                Ok(page)
            },
        )
        .await
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceFileTasks {
    pub items: Vec<FileTaskIdentity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<FileTaskIdentity>,
}

pub async fn list_space_file_tasks(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    selected_task: Option<&str>,
) -> Result<SpaceFileTasks, AgentFileError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                read_space_file_tasks(
                    (state, handle, caller),
                    space,
                    options.page_size as usize,
                    selected_task,
                )
                .await
            },
        )
        .await
}

pub async fn list_task_files(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    task_id: &str,
    options: PageOptions,
) -> Result<Page<SpaceFileSummary>, AgentFileError> {
    options.validate(state.settings().core.pages.largest)?;
    let scope =
        serde_json::to_string(&(&caller.tenant_id, space, task_id)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("task-files:{}", sha256_hex(&scope)), 1, caller);
    let after = task_file_after(&binding, options.cursor.as_deref())?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                list_task_file_page(
                    handle,
                    (state.settings(), caller),
                    (space, task_id),
                    TaskFileRead {
                        options: &options,
                        after,
                        binding: &binding,
                    },
                )
                .await
            },
        )
        .await
}

/// Reads a file's metadata and version history without fetching or decrypting its text.
pub async fn read_space_file_detail(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
    version: Option<i64>,
) -> Result<FileDetailBody, AgentFileError> {
    let (detail, _) = state
        .run_read(
            caller,
            "get_file",
            CallTarget::Space(at.space),
            async |handle| {
                let file = space_file_at(handle, caller, at).await?;
                read_file_detail(state, handle.transaction(), caller, &file, version).await
            },
        )
        .await?;
    Ok(detail)
}

/// Reads a file link, falling back to the current version when the requested version isn't kept.
pub async fn read_linked_file(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
    version: Option<i64>,
) -> Result<(FileDetailBody, Option<u64>), AgentFileError> {
    state
        .run_read(
            caller,
            "get_file",
            CallTarget::Space(at.space),
            async |handle| {
                let file = space_file_at(handle, caller, at).await?;
                let out_of_range = version.is_some_and(|number| {
                    number > 0 && file.latest_version.is_some_and(|latest| number > latest)
                });
                let selected = if out_of_range { None } else { version };
                let tx = handle.transaction();
                let (mut detail, _) = read_file_detail(state, tx, caller, &file, selected).await?;
                let not_kept = out_of_range
                    || (version.is_some() && matches!(detail, FileDetailBody::Erased(_)));
                if not_kept && !out_of_range {
                    (detail, _) = read_file_detail(state, tx, caller, &file, None).await?;
                }
                let asked = if not_kept && matches!(detail, FileDetailBody::Live(_)) {
                    version.and_then(|number| u64::try_from(number).ok())
                } else {
                    None
                };
                Ok((detail, asked))
            },
        )
        .await
}

pub async fn read_space_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    at: FileAt<'_>,
    version: Option<i64>,
) -> Result<AgentFileRead, AgentFileError> {
    let (detail, text) = state
        .run_read(
            caller,
            "get_file",
            CallTarget::Space(at.space),
            async |handle| {
                let tx = handle.transaction();
                let file = space_file_at(handle, caller, at).await?;
                let (mut detail, text) =
                    read_file_detail(state, tx, caller, &file, version).await?;
                if let FileDetailBody::Live(live) = &mut detail {
                    live.evidence_for = load_evidence_for(state, tx, caller, &file, live).await?;
                }
                Ok::<_, AgentFileError>((detail, text))
            },
        )
        .await?;
    let limit = state.settings().core.files.scanned_text;
    read_file_text(streams, detail, None, text, limit).await
}

pub(super) async fn space_file_at(
    handle: OperationHandle<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<space_agent_file::Model, AgentFileError> {
    if let Some(address) = AttachedAddress::parse(at.file) {
        return attached_file_at(handle, caller, at.space, address).await;
    }
    let Some((task, name)) = at.file.split_once('/') else {
        return path_file(
            handle,
            caller,
            at.space,
            ItemRef::parse(KeyKind::File, at.file),
        )
        .await;
    };
    let space = check_space(OperationAccess::Read(handle), caller, at.space, READ_ROLES).await?;
    let ItemRef::Key(number) = ItemRef::parse(KeyKind::Task, task) else {
        return Err(AgentFileError::NotFound);
    };
    let tx = handle.transaction();
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_number(&space.space.id.to_string(), number)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_task_and_name(task.id, name, false)
        .await?
        .ok_or(AgentFileError::NotFound)
}

pub(super) async fn file_detail_with_capture(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    file: space_agent_file::Model,
    version: Option<&space_agent_file_version::Model>,
) -> Result<(AgentFileDetail, Option<space_agent_file_version::Model>), AgentFileError> {
    let identity = space_identity(
        OperationHandle::Read(tx, &state.settings().catalogs),
        &file.space_id.to_string(),
    )
    .await?;
    if let Some(goal_id) = file.goal_id {
        let detail =
            check_file_detail(state, tx, caller, (file, version, identity, goal_id)).await?;
        return Ok((detail, None));
    }
    if file.knowledge_id.is_some() {
        let (attachment, people) =
            super::knowledge_files::load_knowledge_attachment(tx, caller, &file, version).await?;
        let detail =
            attached_file_detail((state, tx), (file, version, identity), (attachment, people))
                .await?;
        return Ok((detail, None));
    }
    let task_id = file.task_id.ok_or(AgentFileError::NotFound)?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&task_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let people = file_person_names(tx, &caller.tenant_id, from_ref(&file), version).await?;
    let names = agent_names_for_caller(tx, &[task.space_id], caller).await?;
    let turned_down = TurnedDown::load(tx, from_ref(&file)).await?;
    let reports = LinkReports::load(tx, from_ref(&file)).await?;
    let id = file.id;
    let shown = version.map_or(file.agent_id, |row| row.agent_id);
    let (mut versions, mark, former) = file_history(state, tx, (&file, shown), &names).await?;
    for version in &mut versions {
        turned_down.mark_version(id, version);
    }
    let mut summary = file_summary(
        file,
        version,
        task.number,
        (&names, &people),
        state.settings(),
    )?;
    turned_down.mark(id, &mut summary.file);
    reports.mark(id, &mut summary.file);
    let capture_version = reports.capture_version(id).cloned();
    summary.file.agent_mark = mark;
    mark_former(&mut summary.file, &former);
    Ok((
        AgentFileDetail {
            file: summary,
            space: identity,
            task: Some(FileTaskIdentity::from_model(task, state.settings())),
            attached_to: None,
            versions,
            evidence_for: Vec::new(),
        },
        capture_version,
    ))
}

async fn check_file_detail(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (file, version, identity, goal_id): (
        space_agent_file::Model,
        Option<&space_agent_file_version::Model>,
        SpaceIdentity,
        Uuid,
    ),
) -> Result<AgentFileDetail, AgentFileError> {
    let (attached_to, people) =
        load_check_attachment(tx, caller, (&file, version, goal_id)).await?;
    attached_file_detail(
        (state, tx),
        (file, version, identity),
        (attached_to, people),
    )
    .await
}

async fn attached_file_detail(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    (file, version, identity): (
        space_agent_file::Model,
        Option<&space_agent_file_version::Model>,
        SpaceIdentity,
    ),
    (attached_to, people): (FileAttachment, HashMap<String, (String, bool)>),
) -> Result<AgentFileDetail, AgentFileError> {
    let names = HashMap::new();
    let (versions, _, former) = file_history(state, tx, (&file, None), &names).await?;
    let mut summary = attached_summary(file, version, (&names, &people), state.settings())?;
    mark_former(&mut summary.file, &former);
    Ok(AgentFileDetail {
        file: summary,
        space: identity,
        task: None,
        attached_to: Some(attached_to),
        versions,
        evidence_for: Vec::new(),
    })
}

/// A person's attached file goes by its name under its check or entry, not by a task's key.
fn attached_summary(
    file: space_agent_file::Model,
    stored: Option<&space_agent_file_version::Model>,
    (names, people): (&HashMap<Uuid, String>, &PeopleFlags),
    settings: &crate::LibrarySettings,
) -> Result<SpaceFileSummary, AgentFileError> {
    let name = file
        .knowledge_name
        .clone()
        .or_else(|| file.proposal_name.clone())
        .or_else(|| file.check_name.clone())
        .or_else(|| file.file_name.clone())
        .ok_or_else(|| DbErr::Type("Missing attached file name".into()))?;
    let kind = classify_file_kind(&name).to_owned();
    Ok(SpaceFileSummary {
        space: None,
        name: name.clone(),
        title: name,
        kind,
        file: AgentFile::from_row(file, stored, names, people, settings)?,
    })
}

async fn load_check_attachment(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (file, version, goal_id): (
        &space_agent_file::Model,
        Option<&space_agent_file_version::Model>,
        Uuid,
    ),
) -> Result<(FileAttachment, HashMap<String, (String, bool)>), AgentFileError> {
    let goal = GoalRepository::builder()
        .connection(tx)
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let check_id = file.check_id.ok_or(AgentFileError::NotFound)?;
    let check_number = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .find(|row| row.id == check_id)
        .ok_or(AgentFileError::NotFound)?
        .number;
    let finding = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .by_evidence_file(file.tenant_id, file.id)
        .await?;
    let attacher_id = version
        .and_then(|v| v.person_id)
        .or_else(|| finding.as_ref().map(|f| f.person_id))
        .ok_or(AgentFileError::NotFound)?;
    let attached_at = version
        .and_then(|v| v.completed_at)
        .or_else(|| finding.as_ref().map(|f| f.created_at))
        .ok_or(AgentFileError::NotFound)?;
    let people = people_with_former(tx, &caller.tenant_id, &[attacher_id.to_string()]).await?;
    let attached_by = file_adder(Some(attacher_id), &people)?;
    let attachment = FileAttachment {
        kind: AttachmentKind::Check,
        goal: Some(AttachmentGoal {
            id: goal.id,
            key: format_key(KeyKind::Goal, goal.number),
            title: goal.title,
        }),
        check: Some(AttachmentCheck {
            id: check_id,
            key: format_key(KeyKind::Check, check_number),
        }),
        entry: None,
        proposal: None,
        attached_by,
        attached_at: lorebay_http::ApiTime(attached_at.to_utc()),
    };
    Ok((attachment, people))
}

/// Marks the people a file's page names who have left the tenant.
pub(super) fn mark_former(file: &mut AgentFile, former: &HashSet<String>) {
    if let Some(adder) = &mut file.added_by {
        adder.former = former.contains(&adder.id);
    }
    if let Some(link) = &mut file.link {
        link.recorded_for_former = former.contains(&link.recorded_for_person_id);
    }
}

/// The file's versions, the mark of the agent it is shown under, and who among their people left.
pub(super) async fn file_history(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    (file, shown): (&space_agent_file::Model, Option<Uuid>),
    names: &HashMap<Uuid, String>,
) -> Result<(Vec<FileVersion>, Option<Box<AgentMark>>, HashSet<String>), AgentFileError> {
    let tenant = file.tenant_id.to_string();
    // A link has no versions.
    let Some(latest) = file.latest_version else {
        let (mark, former) = link_history_mark(state, tx, (file, shown), &tenant).await?;
        return Ok((Vec::new(), mark, former));
    };
    let rows = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .history(file.id, latest)
        .await?;
    let versions = history_tombstones(tx, file, &rows).await?;
    let live = versions
        .iter()
        .filter(|(_, tombstone)| tombstone.is_none())
        .map(|(row, _)| *row);
    let agents: Vec<_> = live
        .clone()
        .filter_map(|row| row.agent_id)
        .chain(shown)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let now = live_database_now(tx).await?;
    let marks = vendor_marks(state, tx, file.tenant_id, &agents, now).await?;
    let shown_mark = shown.and_then(|id| marks.get(&id));
    let people: Vec<_> = live
        .filter_map(|row| row.person_id)
        .chain(versions.iter().filter_map(|(row, _)| row.deleted_by))
        .chain(versions.iter().filter_map(|(row, _)| row.removed_by))
        .chain(shown_mark.map(|mark| mark.sponsor_id))
        .map(|id| id.to_string())
        .collect();
    let people_map = people_with_former(tx, &tenant, &people).await?;
    let (names_only, former) = split_people_map(&people_map);
    let mark = agent_mark(shown_mark, &names_only, &former)?;
    let versions = versions
        .into_iter()
        .map(|(row, tombstone)| {
            let mut version = FileVersion::from_row(row, tombstone, names, &people_map, &marks)?;
            version.mark_former(&former);
            Ok(version)
        })
        .collect::<Result<_, AgentFileError>>()?;
    Ok((versions, mark, former))
}

async fn link_history_mark(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    (file, shown): (&space_agent_file::Model, Option<Uuid>),
    tenant: &str,
) -> Result<(Option<Box<AgentMark>>, HashSet<String>), AgentFileError> {
    let marks = vendor_marks(
        state,
        tx,
        file.tenant_id,
        shown.as_slice(),
        state.read_time(),
    )
    .await?;
    let found = shown.and_then(|id| marks.get(&id));
    let sponsor: Vec<_> = found
        .map(|mark| mark.sponsor_id)
        .into_iter()
        .chain(file.recorded_for_person_id)
        .map(|id| id.to_string())
        .collect();
    let (people, former) = names_and_former(tx, tenant, &sponsor).await?;
    Ok((agent_mark(found, &people, &former)?, former))
}

fn split_people_map(
    people_map: &HashMap<String, (String, bool)>,
) -> (HashMap<String, String>, HashSet<String>) {
    let mut names_only = HashMap::with_capacity(people_map.len());
    let mut former = HashSet::new();
    for (id, (name, left)) in people_map {
        names_only.insert(id.clone(), name.clone());
        if *left {
            former.insert(id.clone());
        }
    }
    (names_only, former)
}

async fn history_tombstones<'a>(
    tx: &DatabaseTransaction,
    file: &space_agent_file::Model,
    rows: &'a [FileVersionHistoryRow],
) -> Result<
    Vec<(
        &'a FileVersionHistoryRow,
        Option<(&'a str, Option<DateTime<FixedOffset>>)>,
    )>,
    DbErr,
> {
    let parents = file_scopes(file.tenant_id, file);
    let version_scope = |row: &FileVersionHistoryRow| Scope {
        kind: ScopeKind::Version,
        id: row.id,
    };
    let covered = FileVisibility::load_covered(
        tx,
        parents
            .iter()
            .copied()
            .chain(rows.iter().map(version_scope)),
    )
    .await?;
    let parent_tombstone = parents
        .iter()
        .find_map(|scope| covered.get(scope).copied())
        .map(|(code, at)| (code, Some(at)));
    Ok(rows
        .iter()
        .map(|row| {
            let tombstone = row
                .tombstone_code
                .as_deref()
                .map(|code| (code, row.erased_at))
                .or(parent_tombstone)
                .or_else(|| {
                    covered
                        .get(&version_scope(row))
                        .copied()
                        .map(|(code, at)| (code, Some(at)))
                });
            (row, tombstone)
        })
        .collect())
}

impl FileVersion {
    fn mark_former(&mut self, former: &HashSet<String>) {
        let Self::Live { author, .. } = self else {
            return;
        };
        match author {
            FileVersionAuthor::Agent { for_person, .. } => {
                for_person.former = former.contains(&for_person.id);
            }
            FileVersionAuthor::Person {
                id, former: left, ..
            } => *left = former.contains(id),
        }
    }

    fn from_row(
        row: &FileVersionHistoryRow,
        tombstone: Option<(&str, Option<DateTime<FixedOffset>>)>,
        names: &HashMap<Uuid, String>,
        people: &HashMap<String, (String, bool)>,
        marks: &HashMap<Uuid, AgentVendorMark>,
    ) -> Result<Self, AgentFileError> {
        let missing = || DbErr::Type("Incomplete file version".into());
        let number = row.version_number as u64;
        if let Some((code, erased_at)) = tombstone {
            let by = row
                .deleted_by
                .or(row.removed_by)
                .and_then(|id| people.get(&id.to_string()).map(|(name, _)| name.as_str()));
            let mut tombstone_values = erased_values_with_by(Some(number), erased_at, by);
            if let Some(reason) = &row.delete_reason {
                tombstone_values.insert("reason".into(), Value::String(reason.clone()));
            }
            return Ok(Self::Erased(ErasedFileVersion {
                number,
                tombstone: gone_line(code, &tombstone_values).english(),
                tombstone_code: code.to_owned(),
                tombstone_values,
            }));
        }
        let person = file_adder(row.person_id, people)?;
        let restored_from_version = row.restored_from.map(|source| source as u64);
        let restored_from = restored_from_version
            .map(|source| super::agent_files::restored_line(&person.name, source));
        let author = match row.agent_id {
            Some(agent) => FileVersionAuthor::Agent {
                id: agent.to_string(),
                name: agent_name(names, agent)?,
                vendor: marks.get(&agent).map(KnowledgeProposalVendor::from),
                for_person: FileVersionActor {
                    id: person.id,
                    name: person.name,
                    former: false,
                },
            },
            None => FileVersionAuthor::Person {
                id: person.id,
                name: person.name,
                former: false,
            },
        };
        Ok(Self::Live {
            id: row.id.to_string(),
            number,
            created_at: wire_time(row.completed_at.ok_or_else(missing)?),
            author,
            size: row.size.ok_or_else(missing)?,
            hash: row.content_hash.clone().ok_or_else(missing)?,
            scanned: row.scanned.ok_or_else(missing)?,
            state: FileVersionState::from_db(row.state.as_deref().ok_or_else(missing)?)?,
            restored_from,
            restored_from_version,
        })
    }
}

pub(super) fn file_summary(
    file: space_agent_file::Model,
    stored: Option<&space_agent_file_version::Model>,
    task_number: i64,
    (names, people): (&HashMap<Uuid, String>, &PeopleFlags),
    settings: &crate::LibrarySettings,
) -> Result<SpaceFileSummary, AgentFileError> {
    let task_key = format_key(KeyKind::Task, task_number);
    let (title, kind) = if let Some(address) = file.link_address.as_deref() {
        let title = file.link_title.as_deref().unwrap_or(address).to_owned();
        (title, "link".to_owned())
    } else {
        let file_name = file
            .file_name
            .as_deref()
            .ok_or_else(|| DbErr::Type("Missing file name".into()))?;
        (
            file_name.to_owned(),
            classify_file_kind(file_name).to_owned(),
        )
    };
    let name = format!("{task_key}/{title}");
    Ok(SpaceFileSummary {
        space: None,
        name,
        title,
        kind,
        file: AgentFile::from_row(file, stored, names, people, settings)?,
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskFileRead<'a> {
    options: &'a PageOptions,
    after: Option<TaskFileAfter>,
    binding: &'a CursorBinding,
}

fn task_file_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<TaskFileAfter>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(key) = position.sort_key else {
        return Err(AgentFileError::InvalidCursor);
    };
    let (rank, number) = key.split_once(':').ok_or(AgentFileError::InvalidCursor)?;
    let Ok(rank) = rank.parse::<i32>() else {
        return Err(AgentFileError::InvalidCursor);
    };
    let Ok(number) = number.parse::<i64>() else {
        return Err(AgentFileError::InvalidCursor);
    };
    if !(0..=2).contains(&rank) || number < 1 {
        return Err(AgentFileError::InvalidCursor);
    }
    Ok(Some(TaskFileAfter { rank, number }))
}

async fn list_task_file_page(
    handle: OperationHandle<'_>,
    (settings, caller): (&crate::LibrarySettings, &Caller),
    (space, task_id): (&str, &str),
    read: TaskFileRead<'_>,
) -> Result<Page<SpaceFileSummary>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    if decode_task_id(task_id).is_none() {
        return Err(AgentFileError::NotFound);
    }
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_random_id(task_id)
        .await?
        .filter(|task| task.space_id == authorized.space.id)
        .ok_or(AgentFileError::NotFound)?;
    let identity = authorized.identity(handle).await?;
    let space = authorized.space.id.to_string();
    let mut files = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build()
        .completed_page_for_task(&space, task.id, read.after, read.options.page_size + 1)
        .await?;
    let more = files.len() > read.options.page_size as usize;
    files.truncate(read.options.page_size as usize);
    let next_cursor = files.last().filter(|_| more).map(|file| {
        encode_keyset(
            read.binding,
            SortKey::Text(format!("{}:{}", task_file_rank(file), file.number)),
            file.id,
        )
    });
    let names =
        agent_names_for_caller(handle.transaction(), &[authorized.space.id], caller).await?;
    let versions = FileVisibility::load(handle.transaction(), &files).await?;
    let people = file_person_names(
        handle.transaction(),
        &caller.tenant_id,
        &files,
        versions.rows(),
    )
    .await?;
    let turned_down = TurnedDown::load(handle.transaction(), &files).await?;
    let reports = LinkReports::load(handle.transaction(), &files).await?;
    let items = files
        .into_iter()
        .filter(|file| versions.visible(file))
        .map(|file| {
            let id = file.id;
            let version = versions.version(id);
            file_summary(file, version, task.number, (&names, &people), settings).map(
                |mut summary| {
                    summary.space = Some(identity.clone());
                    turned_down.mark(id, &mut summary.file);
                    reports.mark(id, &mut summary.file);
                    summary
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page { items, next_cursor })
}

async fn resolve_task_selector(
    tasks: &TaskRepository<'_, DatabaseTransaction>,
    (tenant, space): (Uuid, Uuid),
    selector: &str,
    field: &'static str,
) -> Result<Option<Uuid>, AgentFileError> {
    let space_text = space.to_string();
    let found = match ItemRef::parse(KeyKind::Task, selector) {
        ItemRef::Key(number) => tasks.by_number(&space_text, number).await?,
        ItemRef::Id(id) if decode_task_id(id).is_some() => tasks.by_random_id(id).await?,
        _ => return Err(AgentFileError::InvalidFilter(field)),
    };
    Ok(found
        .filter(|row| row.tenant_id == tenant && row.space_id == space)
        .map(|row| row.id))
}

#[derive(Clone, Debug, Serialize)]
pub(super) enum FilterResolution {
    Empty,
    Matched(Option<Uuid>, Option<Vec<Uuid>>),
    Mismatch(Vec<Uuid>),
}

pub(super) async fn resolve_file_filters(
    tx: &DatabaseTransaction,
    scope: (Uuid, Uuid),
    filters: &SpaceFileFilters,
) -> Result<FilterResolution, AgentFileError> {
    let tasks = TaskRepository::builder().connection(tx).build();
    let mut task = None;
    if let Some(selector) = &filters.task {
        task = resolve_task_selector(&tasks, scope, selector, "task").await?;
        if task.is_none() {
            return Ok(FilterResolution::Empty);
        }
    }
    let Some(selector) = &filters.name else {
        return Ok(FilterResolution::Matched(task, None));
    };
    let repo = AgentFileRepository::builder().connection(tx).build();
    let files = if let Some((owner, name)) = selector.split_once('/') {
        if name.is_empty() || name.contains('\0') {
            return Err(AgentFileError::InvalidFilter("name"));
        }
        let Some(owner) = resolve_task_selector(&tasks, scope, owner, "name").await? else {
            return Ok(FilterResolution::Empty);
        };
        repo.search_files_named(scope, owner, name).await?
    } else if Uuid::try_parse(selector).is_ok() || parse_key(KeyKind::File, selector).is_some() {
        repo.in_space(
            &scope.1.to_string(),
            ItemRef::parse(KeyKind::File, selector),
        )
        .await?
        .into_iter()
        .collect()
    } else {
        return Err(AgentFileError::InvalidFilter("name"));
    };
    let scoped = files
        .iter()
        .filter(|row| row.tenant_id == scope.0 && row.space_id == scope.1 && row.task_id.is_some());
    let Some(owner) = scoped.clone().next().and_then(|file| file.task_id) else {
        return Ok(FilterResolution::Empty);
    };
    let ids = scoped.map(|file| file.id).collect::<Vec<_>>();
    if task.is_some_and(|task| task != owner) {
        return Ok(FilterResolution::Mismatch(ids));
    }
    Ok(FilterResolution::Matched(Some(owner), Some(ids)))
}

async fn resolve_list_filters(
    (state, tx, caller): BucketContext<'_>,
    scope: (Uuid, Uuid),
    filters: &SpaceFileFilters,
) -> Result<Option<(Option<Uuid>, Option<Vec<Uuid>>)>, AgentFileError> {
    match resolve_file_filters(tx, scope, filters).await? {
        FilterResolution::Matched(task, files) => Ok(Some((task, files))),
        FilterResolution::Empty => Ok(None),
        FilterResolution::Mismatch(ids) => {
            let mut rows = AgentFileRepository::builder()
                .connection(tx)
                .build()
                .search_candidates(scope, (None, Some(&ids)))
                .await?;
            filter_readable_files(state, tx, caller, scope, &mut rows).await?;
            let versions = FileVisibility::load(tx, &rows).await?;
            if rows.iter().any(|row| versions.visible(row)) {
                Err(AgentFileError::InvalidFilter("name"))
            } else {
                Ok(None)
            }
        }
    }
}

fn ranked_file_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(i32, i64, Uuid)>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(key) = position.sort_key else {
        return Err(AgentFileError::InvalidCursor);
    };
    let (priority, completed_at) = key.split_once(':').ok_or(AgentFileError::InvalidCursor)?;
    let priority = priority
        .parse::<i32>()
        .ok()
        .filter(|value| (0..=2).contains(value))
        .ok_or(AgentFileError::InvalidCursor)?;
    let completed_at = completed_at
        .parse::<i64>()
        .ok()
        .filter(|value| stored_micros(*value).is_some())
        .ok_or(AgentFileError::InvalidCursor)?;
    Ok(Some((priority, completed_at, position.id)))
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingFileIdRow {
    file_id: Option<Uuid>,
    file_version_number: Option<i64>,
}

fn version_of_line_condition() -> Condition {
    Condition::all()
        .add(
            Expr::col((
                space_agent_file_version::Entity,
                space_agent_file_version::Column::FileId,
            ))
            .equals((line::Entity, line::Column::FileId)),
        )
        .add(
            Expr::col((
                space_agent_file_version::Entity,
                space_agent_file_version::Column::VersionNumber,
            ))
            .equals((line::Entity, line::Column::FileVersionNumber)),
        )
}

fn waiting_deliverable_kind() -> Condition {
    let requested_live = Condition::all()
        .add(
            Expr::col((
                space_agent_file_version::Entity,
                space_agent_file_version::Column::Role,
            ))
            .eq(AgentFileRole::Requested.as_str()),
        )
        .add(live_version_condition());
    Condition::any()
        .add(
            Expr::col((
                space_agent_file::Entity,
                space_agent_file::Column::LinkAddress,
            ))
            .is_not_null(),
        )
        .add(requested_live)
}

fn waiting_deliverable_exists(tenant: Uuid, pending_tasks: &SelectStatement) -> Condition {
    let exists = Query::select()
        .expr(Expr::val(1))
        .from(line::Entity)
        .inner_join(
            result::Entity,
            Expr::col((result::Entity, result::Column::Id))
                .equals((line::Entity, line::Column::TaskResultId)),
        )
        .inner_join(
            space_task::Entity,
            Expr::col((space_task::Entity, space_task::Column::Id))
                .equals((result::Entity, result::Column::TaskId)),
        )
        .join(
            JoinType::LeftJoin,
            space_agent_file_version::Entity,
            version_of_line_condition(),
        )
        .and_where(
            Expr::col((line::Entity, line::Column::FileId))
                .equals((space_agent_file::Entity, space_agent_file::Column::Id)),
        )
        .and_where(Expr::col((result::Entity, result::Column::TenantId)).eq(tenant))
        .and_where(
            Expr::col((result::Entity, result::Column::TaskId)).in_subquery(pending_tasks.clone()),
        )
        .and_where(
            Expr::col((result::Entity, result::Column::ReviewState))
                .eq(TaskReviewState::Unreviewed.as_str()),
        )
        .and_where(
            Expr::col((space_task::Entity, space_task::Column::State))
                .ne(TaskState::Canceled.as_str()),
        )
        .and_where(
            Expr::col((result::Entity, result::Column::Version))
                .equals((space_task::Entity, space_task::Column::ResultVersion)),
        )
        .cond_where(waiting_deliverable_kind())
        .to_owned();
    Condition::all().add(Expr::exists(exists))
}

fn waiting_deliverables_query(
    tenant: Uuid,
    pending_tasks: &SelectStatement,
    file_ids: &[Uuid],
) -> SelectStatement {
    Query::select()
        .columns([
            (line::Entity, line::Column::FileId),
            (line::Entity, line::Column::FileVersionNumber),
        ])
        .from(line::Entity)
        .inner_join(
            result::Entity,
            Expr::col((result::Entity, result::Column::Id))
                .equals((line::Entity, line::Column::TaskResultId)),
        )
        .inner_join(
            space_task::Entity,
            Expr::col((space_task::Entity, space_task::Column::Id))
                .equals((result::Entity, result::Column::TaskId)),
        )
        .inner_join(
            space_agent_file::Entity,
            Expr::col((space_agent_file::Entity, space_agent_file::Column::Id))
                .equals((line::Entity, line::Column::FileId)),
        )
        .join(
            JoinType::LeftJoin,
            space_agent_file_version::Entity,
            version_of_line_condition(),
        )
        .and_where(Expr::col((result::Entity, result::Column::TenantId)).eq(tenant))
        .and_where(
            Expr::col((result::Entity, result::Column::TaskId)).in_subquery(pending_tasks.clone()),
        )
        .and_where(Expr::col((line::Entity, line::Column::FileId)).is_in(file_ids.iter().copied()))
        .and_where(
            Expr::col((result::Entity, result::Column::ReviewState))
                .eq(TaskReviewState::Unreviewed.as_str()),
        )
        .and_where(
            Expr::col((space_task::Entity, space_task::Column::State))
                .ne(TaskState::Canceled.as_str()),
        )
        .and_where(
            Expr::col((result::Entity, result::Column::Version))
                .equals((space_task::Entity, space_task::Column::ResultVersion)),
        )
        .cond_where(listed_file_condition())
        .cond_where(waiting_deliverable_kind())
        .to_owned()
}

async fn waiting_versions_for_page(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    pending_tasks: Option<&SelectStatement>,
    file_ids: &[Uuid],
) -> Result<WaitingVersions, AgentFileError> {
    let Some(pending_tasks) = pending_tasks else {
        return Ok(HashMap::new());
    };
    if file_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let backend = tx.get_database_backend();
    let mut out = HashMap::new();
    for chunk in file_ids.chunks(RESULT_BATCH) {
        let query = waiting_deliverables_query(tenant, pending_tasks, chunk);
        let rows = WaitingFileIdRow::find_by_statement(backend.build(&query))
            .all(tx)
            .await?;
        for row in rows {
            if let Some(file_id) = row.file_id {
                out.entry(file_id).or_insert(row.file_version_number);
            }
        }
    }
    Ok(out)
}

async fn pending_review_tasks_subquery(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant, space): (Uuid, Uuid),
    task_filter: Option<Uuid>,
) -> Result<Option<SelectStatement>, AgentFileError> {
    if caller.person().is_err() {
        return Ok(None);
    }
    let person = require_stored_id(caller.person_id())?;
    let now = live_database_now(tx).await?;
    let requests = PersonRequestRepository::builder().connection(tx).build();
    Ok(Some(
        requests
            .pending_result_tasks_query((tenant, space), person, task_filter, now)
            .await?,
    ))
}

async fn filter_readable_files(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    scope: (Uuid, Uuid),
    files: &mut Vec<space_agent_file::Model>,
) -> Result<(), AgentFileError> {
    if files.is_empty() {
        return Ok(());
    }
    let records = files
        .iter()
        .map(|file| ReadRecord {
            tenant_id: scope.0,
            space_id: scope.1,
            id: file.id,
            target_id: file.id.to_string(),
        })
        .collect();
    let allowed = readable_records(
        state,
        tx,
        Some(caller),
        ("get_file", TargetKind::File),
        records,
    )
    .await?;
    files.retain(|file| allowed.contains(&file.id));
    Ok(())
}

fn file_sort_key(file: &space_agent_file::Model) -> (i64, Uuid) {
    (
        file.completed_at
            .unwrap_or(file.created_at)
            .timestamp_micros(),
        file.id,
    )
}

type WaitingVersions = HashMap<Uuid, Option<i64>>;
type BucketFilters<'a> = ((Uuid, Uuid), Option<Uuid>, Option<&'a [Uuid]>);
type BucketCursor<'a> = (Option<&'a SelectStatement>, Option<(i64, Uuid)>, usize);
type WaitingCursor<'a> = (Option<&'a SelectStatement>, Option<(i32, i64, Uuid)>, usize);
type BucketContext<'a> = (&'a LibraryState, &'a DatabaseTransaction, &'a Caller);

async fn collect_ranked_bucket(
    (state, tx, caller): BucketContext<'_>,
    (scope, task_filter, file_filter): BucketFilters<'_>,
    (waiting_predicate, after, need): (Option<Condition>, Option<(i64, Uuid)>, usize),
) -> Result<Vec<space_agent_file::Model>, AgentFileError> {
    if need == 0 {
        return Ok(Vec::new());
    }
    let repo = AgentFileRepository::builder().connection(tx).build();
    let mut cursor = after;
    let mut out = Vec::with_capacity(need);
    let batch_size = need as u64;
    while out.len() < need {
        let mut batch = repo
            .recent_space_files(RankedFileListRequest {
                tenant: scope.0,
                space: scope.1,
                task: task_filter,
                files: file_filter,
                extra: waiting_predicate.clone(),
                after: cursor,
                limit: batch_size,
            })
            .await?;
        if batch.is_empty() {
            break;
        }
        let exhausted = batch.len() < batch_size as usize;
        cursor = batch.last().map(file_sort_key);
        filter_readable_files(state, tx, caller, scope, &mut batch).await?;
        for file in batch {
            out.push(file);
            if out.len() == need {
                break;
            }
        }
        if exhausted {
            break;
        }
    }
    Ok(out)
}

fn reported_file_condition(tenant: Uuid, space: Uuid) -> Condition {
    let reported = Query::select()
        .column(space_agent_file_report::Column::FileId)
        .from(space_agent_file_report::Entity)
        .and_where(Expr::col(space_agent_file_report::Column::TenantId).eq(tenant))
        .and_where(Expr::col(space_agent_file_report::Column::SpaceId).eq(space))
        .to_owned();
    Condition::all().add(
        Expr::col((space_agent_file::Entity, space_agent_file::Column::Id)).in_subquery(reported),
    )
}

async fn collect_waiting_bucket(
    context: BucketContext<'_>,
    filters: BucketFilters<'_>,
    (pending_tasks, after, need): WaitingCursor<'_>,
) -> Result<Vec<space_agent_file::Model>, AgentFileError> {
    let Some(pending_tasks) = pending_tasks else {
        return Ok(Vec::new());
    };
    if after.is_some_and(|(priority, _, _)| priority < 2) {
        return Ok(Vec::new());
    }
    let cursor = after
        .filter(|(priority, _, _)| *priority == 2)
        .map(|(_, at, id)| (at, id));
    let predicate = waiting_deliverable_exists(filters.0.0, pending_tasks);
    collect_ranked_bucket(context, filters, (Some(predicate), cursor, need)).await
}

async fn collect_reported_bucket(
    context: BucketContext<'_>,
    filters: BucketFilters<'_>,
    (pending_tasks, after, need): WaitingCursor<'_>,
) -> Result<Vec<space_agent_file::Model>, AgentFileError> {
    if after.is_some_and(|(priority, _, _)| priority == 0) {
        return Ok(Vec::new());
    }
    let cursor = after
        .filter(|(priority, _, _)| *priority == 1)
        .map(|(_, at, id)| (at, id));
    let mut predicate = reported_file_condition(filters.0.0, filters.0.1);
    if let Some(tasks) = pending_tasks {
        predicate = predicate.add(waiting_deliverable_exists(filters.0.0, tasks).not());
    }
    collect_ranked_bucket(context, filters, (Some(predicate), cursor, need)).await
}

async fn collect_recent_bucket(
    context: BucketContext<'_>,
    filters: BucketFilters<'_>,
    (pending_tasks, after, need): BucketCursor<'_>,
) -> Result<Vec<space_agent_file::Model>, AgentFileError> {
    let mut predicate = reported_file_condition(filters.0.0, filters.0.1).not();
    if let Some(tasks) = pending_tasks {
        predicate = Condition::all()
            .add(predicate)
            .add(waiting_deliverable_exists(filters.0.0, tasks).not());
    }
    collect_ranked_bucket(context, filters, (Some(predicate), after, need)).await
}

async fn load_submitted_versions(
    tx: &DatabaseTransaction,
    files: &[space_agent_file::Model],
    waiting: &WaitingVersions,
) -> Result<HashMap<(Uuid, i64), space_agent_file_version::Model>, DbErr> {
    let pairs: Vec<(Uuid, i64)> = files
        .iter()
        .filter(|file| file.link_address.is_none())
        .filter_map(|file| Some((file.id, (*waiting.get(&file.id)?)?)))
        .collect();
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_file_and_numbers(&pairs)
        .await
}

async fn build_ranked_items(
    tx: &DatabaseTransaction,
    (settings, caller, identity): (&crate::LibrarySettings, &Caller, &SpaceIdentity),
    (space, waiting): (Uuid, &WaitingVersions),
    files: Vec<space_agent_file::Model>,
) -> Result<Vec<RankedSpaceFile>, AgentFileError> {
    let task_ids: Vec<_> = files.iter().filter_map(|file| file.task_id).collect();
    let task_rows: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let names = agent_names_for_caller(tx, &[space], caller).await?;
    let versions = FileVisibility::load(tx, &files).await?;
    let submitted = load_submitted_versions(tx, &files, waiting).await?;
    let people = file_person_names(
        tx,
        &caller.tenant_id,
        &files,
        versions.rows().chain(submitted.values()),
    )
    .await?;
    let turned_down = TurnedDown::load(tx, &files).await?;
    let reports = LinkReports::load(tx, &files).await?;
    files
        .into_iter()
        .filter(|file| versions.visible(file))
        .map(|file| {
            let task = file
                .task_id
                .and_then(|id| task_rows.get(&id))
                .ok_or(AgentFileError::NotFound)?;
            let submitted_ver = waiting.get(&file.id).copied();
            let to_review = submitted_ver.is_some();
            let shown_version = submitted_ver
                .flatten()
                .filter(|_| file.link_address.is_none())
                .and_then(|number| submitted.get(&(file.id, number)))
                .or_else(|| versions.version(file.id));
            let mut summary = file_summary(
                file.clone(),
                shown_version,
                task.number,
                (&names, &people),
                settings,
            )?;
            summary.space = Some(identity.clone());
            turned_down.mark(file.id, &mut summary.file);
            reports.mark(file.id, &mut summary.file);
            Ok(RankedSpaceFile {
                task: FileTaskIdentity::from_model(task.clone(), settings),
                file: summary,
                to_review,
            })
        })
        .collect()
}

struct RankedPage {
    files: Vec<space_agent_file::Model>,
    waiting: WaitingVersions,
    more: bool,
    last_priority: Option<i32>,
}

async fn collect_ranked_page(
    (state, tx, caller): BucketContext<'_>,
    (scope, task_filter, file_filter): BucketFilters<'_>,
    (pending_tasks, after, page_size): WaitingCursor<'_>,
) -> Result<RankedPage, AgentFileError> {
    let need = page_size + 1;
    let ctx = (state, tx, caller);
    let filters = (scope, task_filter, file_filter);
    let mut files = collect_waiting_bucket(ctx, filters, (pending_tasks, after, need)).await?;
    let waiting_ids: HashSet<Uuid> = files.iter().map(|file| file.id).collect();
    let mut reported_ids: HashSet<Uuid> = HashSet::new();
    if files.len() < need {
        let left = need - files.len();
        let reported = collect_reported_bucket(ctx, filters, (pending_tasks, after, left)).await?;
        reported_ids.extend(reported.iter().map(|file| file.id));
        files.extend(reported);
    }
    if files.len() < need {
        let recent_after = after
            .filter(|(priority, _, _)| *priority == 0)
            .map(|(_, at, id)| (at, id));
        let left = need - files.len();
        let recent =
            collect_recent_bucket(ctx, filters, (pending_tasks, recent_after, left)).await?;
        files.extend(recent);
    }
    let more = files.len() > page_size;
    files.truncate(page_size);
    let last_priority = files.last().map(|file| {
        if waiting_ids.contains(&file.id) {
            2
        } else if reported_ids.contains(&file.id) {
            1
        } else {
            0
        }
    });
    let page_waiting_ids: Vec<Uuid> = files
        .iter()
        .filter(|file| waiting_ids.contains(&file.id))
        .map(|file| file.id)
        .collect();
    let waiting = waiting_versions_for_page(tx, scope.0, pending_tasks, &page_waiting_ids).await?;
    Ok(RankedPage {
        files,
        waiting,
        more,
        last_priority,
    })
}

const RANKED_FILE_CURSOR_VERSION: u16 = 2;

async fn list_ranked_file_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (options, filters): (&PageOptions, &SpaceFileFilters),
) -> Result<Page<RankedSpaceFile>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let identity = authorized.identity(handle).await?;
    let scope = (authorized.space.tenant_id, authorized.space.id);
    let tx = handle.transaction();
    let resolved = resolve_list_filters((state, tx, caller), scope, filters).await?;
    let bind_scope = serde_json::to_string(&(scope, &resolved)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("space-files-ranked:{}", sha256_hex(&bind_scope)),
        RANKED_FILE_CURSOR_VERSION,
        caller,
    );
    let after = ranked_file_after(&binding, options.cursor.as_deref())?;
    let Some((task_filter, file_filter)) = resolved else {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let pending_tasks = pending_review_tasks_subquery(tx, caller, scope, task_filter).await?;
    let RankedPage {
        files,
        waiting,
        more,
        last_priority,
    } = collect_ranked_page(
        (state, tx, caller),
        (scope, task_filter, file_filter.as_deref()),
        (pending_tasks.as_ref(), after, options.page_size as usize),
    )
    .await?;
    let next_cursor = files
        .last()
        .filter(|_| more)
        .zip(last_priority)
        .map(|(file, priority)| {
            let (at, id) = file_sort_key(file);
            let key = format!("{priority}:{at}");
            encode_keyset(&binding, SortKey::Text(key), id)
        });
    let items = build_ranked_items(
        tx,
        (state.settings(), caller, &identity),
        (scope.1, &waiting),
        files,
    )
    .await?;
    Ok(Page { items, next_cursor })
}

fn space_file_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<SpaceFileAfter>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Integer(completed_at) if valid_wire_time(completed_at) => {
            Ok(Some(SpaceFileAfter {
                group: position.id,
                completed_at,
            }))
        }
        _ => Err(AgentFileError::InvalidCursor),
    }
}

async fn build_file_groups(
    tx: &DatabaseTransaction,
    (settings, caller, identity): (&crate::LibrarySettings, &Caller, &SpaceIdentity),
    (scope, group_ids): ((Uuid, Uuid), &[Uuid]),
    files: Vec<space_agent_file::Model>,
) -> Result<Vec<(Uuid, FileGroup)>, AgentFileError> {
    let mut headings = group_headings(tx, (settings, scope.0), &files).await?;
    let names = agent_names_for_caller(tx, &[scope.1], caller).await?;
    let versions = FileVisibility::load(tx, &files).await?;
    let people = file_person_names(tx, &caller.tenant_id, &files, versions.rows()).await?;
    let turned_down = TurnedDown::load(tx, &files).await?;
    let reports = LinkReports::load(tx, &files).await?;
    let mut items = Vec::with_capacity(group_ids.len());
    for id in group_ids {
        let Some((heading, task_number)) = headings.remove(id) else {
            continue;
        };
        let states = (&versions, &turned_down, &reports);
        let files = group_files(
            (*id, task_number),
            &files,
            states,
            (&names, &people),
            (identity, settings),
        )?;
        if !files.is_empty() {
            items.push((*id, FileGroup { heading, files }));
        }
    }
    Ok(items)
}

fn group_of(file: &space_agent_file::Model) -> Option<Uuid> {
    file.task_id.or(file.check_id).or(file.knowledge_id)
}

/// Each group's heading, with the task's number where the group is a task's.
type GroupHeadings = HashMap<Uuid, (FileGroupHeading, Option<i64>)>;

async fn group_headings(
    tx: &DatabaseTransaction,
    (settings, tenant): (&crate::LibrarySettings, Uuid),
    files: &[space_agent_file::Model],
) -> Result<GroupHeadings, AgentFileError> {
    let task_ids: Vec<Uuid> = files.iter().filter_map(|file| file.task_id).collect();
    let mut headings: GroupHeadings = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&task_ids))
        .await?
        .into_iter()
        .map(|task| {
            let (id, number) = (task.id, task.number);
            let task = FileTaskIdentity::from_model(task, settings);
            (id, (FileGroupHeading::Task { task }, Some(number)))
        })
        .collect();
    headings.extend(check_headings(tx, tenant, files).await?);
    headings.extend(entry_headings(tx, files).await?);
    Ok(headings)
}

async fn check_headings(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    files: &[space_agent_file::Model],
) -> Result<GroupHeadings, AgentFileError> {
    let goal_ids: Vec<Uuid> = files.iter().filter_map(|file| file.goal_id).collect();
    let goals: HashMap<Uuid, space_goal::Model> = GoalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&goal_ids))
        .await?
        .into_iter()
        .map(|goal| (goal.id, goal))
        .collect();
    let wanted: HashSet<Uuid> = files.iter().filter_map(|file| file.check_id).collect();
    let checks = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, &goal_ids)
        .await?;
    Ok(checks
        .into_iter()
        .filter(|check| wanted.contains(&check.id))
        .filter_map(|check| {
            let goal = goals.get(&check.goal_id)?;
            let heading = FileGroupHeading::Check {
                goal: AttachmentGoal {
                    id: goal.id,
                    key: format_key(KeyKind::Goal, goal.number),
                    title: goal.title.clone(),
                },
                check: AttachmentCheck {
                    id: check.id,
                    key: format_key(KeyKind::Check, check.number),
                },
            };
            Some((check.id, (heading, None)))
        })
        .collect())
}

async fn entry_headings(
    tx: &DatabaseTransaction,
    files: &[space_agent_file::Model],
) -> Result<GroupHeadings, AgentFileError> {
    let entry_ids: Vec<Uuid> = files.iter().filter_map(|file| file.knowledge_id).collect();
    if entry_ids.is_empty() {
        return Ok(GroupHeadings::new());
    }
    let entries = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique_uuids(&entry_ids))
        .await?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            let heading = FileGroupHeading::Entry {
                entry: AttachmentEntry {
                    id: entry.id,
                    key: format_key(KeyKind::Knowledge, entry.number),
                    name: resolved_display_name(&entry),
                    path: entry.path,
                },
            };
            (entry.id, (heading, None))
        })
        .collect())
}

async fn collect_readable_file_task_ids(
    (state, tx, caller): BucketContext<'_>,
    scope: (Uuid, Uuid),
    limit: usize,
) -> Result<Vec<Uuid>, AgentFileError> {
    let repo = AgentFileRepository::builder().connection(tx).build();
    let mut cursor = None;
    let mut kept = Vec::with_capacity(limit);
    while kept.len() < limit {
        let batch = repo
            .space_file_tasks(SpaceFileListRequest {
                tenant: scope.0,
                space: scope.1,
                task: None,
                files: None,
                after: cursor,
                limit: limit as u64,
            })
            .await?;
        if batch.is_empty() {
            break;
        }
        let exhausted = batch.len() < limit;
        cursor = batch.last().map(|(task, at)| SpaceFileAfter {
            group: *task,
            completed_at: wire_time(*at),
        });
        let ids: Vec<Uuid> = batch.iter().map(|(id, _)| *id).collect();
        let mut files = repo.files_in_tasks(scope, None, &ids).await?;
        filter_readable_files(state, tx, caller, scope, &mut files).await?;
        let versions = FileVisibility::load(tx, &files).await?;
        let visible_tasks: HashSet<Uuid> = files
            .iter()
            .filter(|file| versions.visible(file))
            .filter_map(|file| file.task_id)
            .collect();
        for task_id in ids {
            if visible_tasks.contains(&task_id) {
                kept.push(task_id);
                if kept.len() == limit {
                    break;
                }
            }
        }
        if exhausted {
            break;
        }
    }
    Ok(kept)
}

async fn selected_file_task(
    (state, tx, caller): BucketContext<'_>,
    scope: (Uuid, Uuid),
    selector: &str,
    already_kept: &HashSet<Uuid>,
) -> Result<Option<Uuid>, AgentFileError> {
    let tasks = TaskRepository::builder().connection(tx).build();
    let Some(task_id) = resolve_task_selector(&tasks, scope, selector, "task").await? else {
        return Ok(None);
    };
    if already_kept.contains(&task_id) {
        return Ok(None);
    }
    let repo = AgentFileRepository::builder().connection(tx).build();
    let mut files = repo.files_in_tasks(scope, None, &[task_id]).await?;
    filter_readable_files(state, tx, caller, scope, &mut files).await?;
    let versions = FileVisibility::load(tx, &files).await?;
    Ok(files
        .iter()
        .any(|file| versions.visible(file))
        .then_some(task_id))
}

async fn read_space_file_tasks(
    (state, handle, caller): (&LibraryState, OperationHandle<'_>, &Caller),
    space: &str,
    limit: usize,
    selected_task: Option<&str>,
) -> Result<SpaceFileTasks, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let scope = (authorized.space.tenant_id, authorized.space.id);
    let tx = handle.transaction();
    let kept = collect_readable_file_task_ids((state, tx, caller), scope, limit).await?;
    let kept_set: HashSet<Uuid> = kept.iter().copied().collect();
    let extra_id = match selected_task {
        Some(selector) => {
            selected_file_task((state, tx, caller), scope, selector, &kept_set).await?
        }
        None => None,
    };
    let mut all_ids = kept.clone();
    if let Some(id) = extra_id {
        all_ids.push(id);
    }
    let task_rows: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&all_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let settings = state.settings();
    let items = kept
        .into_iter()
        .filter_map(|id| task_rows.get(&id).cloned())
        .map(|task| FileTaskIdentity::from_model(task, settings))
        .collect();
    let selected = extra_id
        .and_then(|id| task_rows.get(&id).cloned())
        .map(|task| FileTaskIdentity::from_model(task, settings));
    Ok(SpaceFileTasks { items, selected })
}

type FileGroupEntry = (Uuid, DateTime<FixedOffset>, FileGroup);

async fn collect_readable_file_groups(
    (state, tx, caller): BucketContext<'_>,
    (scope, task_filter, file_filter): BucketFilters<'_>,
    identity: &SpaceIdentity,
    (mut cursor, need): (Option<SpaceFileAfter>, usize),
) -> Result<Vec<FileGroupEntry>, AgentFileError> {
    let repository = AgentFileRepository::builder().connection(tx).build();
    let mut kept = Vec::new();
    while kept.len() < need {
        let batch = repository
            .space_file_groups(SpaceFileListRequest {
                tenant: scope.0,
                space: scope.1,
                task: task_filter,
                files: file_filter,
                after: cursor,
                limit: need as u64,
            })
            .await?;
        if batch.is_empty() {
            break;
        }
        let exhausted = batch.len() < need;
        cursor = batch.last().map(|(group, at)| SpaceFileAfter {
            group: *group,
            completed_at: wire_time(*at),
        });
        let ids: Vec<_> = batch.iter().map(|(id, _)| *id).collect();
        let mut files = repository.files_in_groups(scope, file_filter, &ids).await?;
        filter_readable_files(state, tx, caller, scope, &mut files).await?;
        let groups = build_file_groups(
            tx,
            (state.settings(), caller, identity),
            (scope, &ids),
            files,
        )
        .await?;
        let times: HashMap<Uuid, DateTime<FixedOffset>> = batch.into_iter().collect();
        for (id, group) in groups {
            if let Some(&at) = times.get(&id) {
                kept.push((id, at, group));
                if kept.len() == need {
                    break;
                }
            }
        }
        if exhausted {
            break;
        }
    }
    Ok(kept)
}

async fn list_file_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (options, filters): (&PageOptions, &SpaceFileFilters),
) -> Result<Page<FileGroup>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let identity = authorized.identity(handle).await?;
    let scope = (authorized.space.tenant_id, authorized.space.id);
    let tx = handle.transaction();
    let resolved = resolve_list_filters((state, tx, caller), scope, filters).await?;
    let bind_scope = serde_json::to_string(&(scope, &resolved)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("space-files:{}", sha256_hex(&bind_scope)),
        1,
        caller,
    );
    let after = space_file_after(&binding, options.cursor.as_deref())?;
    let Some((task_filter, file_filter)) = resolved else {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let mut kept_groups = collect_readable_file_groups(
        (state, tx, caller),
        (scope, task_filter, file_filter.as_deref()),
        &identity,
        (after, options.page_size as usize + 1),
    )
    .await?;
    let more = kept_groups.len() > options.page_size as usize;
    kept_groups.truncate(options.page_size as usize);
    let next_cursor = kept_groups
        .last()
        .filter(|_| more)
        .map(|(id, at, _)| encode_keyset(&binding, SortKey::Integer(wire_time(*at)), *id));
    let items = kept_groups.into_iter().map(|(_, _, group)| group).collect();
    Ok(Page { items, next_cursor })
}

fn group_files(
    (group, task_number): (Uuid, Option<i64>),
    files: &[space_agent_file::Model],
    (versions, turned_down, reports): (&FileVisibility, &TurnedDown, &LinkReports),
    (names, people): (&HashMap<Uuid, String>, &PeopleFlags),
    (identity, settings): (&SpaceIdentity, &crate::LibrarySettings),
) -> Result<Vec<SpaceFileSummary>, AgentFileError> {
    files
        .iter()
        .filter(|file| group_of(file) == Some(group) && versions.visible(file))
        .map(|file| {
            let version = versions.version(file.id);
            let mut summary = match task_number {
                Some(number) => {
                    file_summary(file.clone(), version, number, (names, people), settings)?
                }
                None => attached_summary(file.clone(), version, (names, people), settings)?,
            };
            summary.space = Some(identity.clone());
            turned_down.mark(file.id, &mut summary.file);
            reports.mark(file.id, &mut summary.file);
            Ok(summary)
        })
        .collect()
}

pub(super) struct FileVisibility {
    versions: HashMap<Uuid, space_agent_file_version::Model>,
    covered: HashMap<Scope, (&'static str, DateTime<FixedOffset>)>,
}

impl FileVisibility {
    pub(super) async fn load(
        tx: &impl ConnectionTrait,
        files: &[space_agent_file::Model],
    ) -> Result<Self, DbErr> {
        let versions = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .current_for_files(files)
            .await?;
        Self::with_versions(tx, files, versions).await
    }

    pub(super) async fn load_for_search(
        tx: &impl ConnectionTrait,
        files: &[space_agent_file::Model],
    ) -> Result<Self, DbErr> {
        let versions = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .latest_without_renditions(files)
            .await?;
        Self::with_versions(tx, files, versions).await
    }

    pub(super) async fn load_for_space_search(
        tx: &impl ConnectionTrait,
        scope: (Uuid, Uuid),
        files: &[space_agent_file::Model],
        filter_files: Option<&[Uuid]>,
    ) -> Result<Self, DbErr> {
        let versions = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .latest_for_search(scope, files, filter_files)
            .await?;
        Self::with_versions(tx, files, versions).await
    }

    pub(super) async fn load_locked(
        tx: &DatabaseTransaction,
        files: &[space_agent_file::Model],
    ) -> Result<Self, DbErr> {
        let versions = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .lock_latest_for_files(files)
            .await?;
        Self::with_versions(tx, files, versions).await
    }

    async fn with_versions(
        tx: &impl ConnectionTrait,
        files: &[space_agent_file::Model],
        versions: HashMap<Uuid, space_agent_file_version::Model>,
    ) -> Result<Self, DbErr> {
        let scopes = files
            .iter()
            .flat_map(|file| file_scopes(file.tenant_id, file))
            .chain(versions.values().map(|row| Scope {
                kind: ScopeKind::Version,
                id: row.id,
            }));
        let covered = Self::load_covered(tx, scopes).await?;
        Ok(Self { versions, covered })
    }

    pub(super) async fn load_covered(
        tx: &impl ConnectionTrait,
        scopes: impl IntoIterator<Item = Scope>,
    ) -> Result<HashMap<Scope, (&'static str, DateTime<FixedOffset>)>, DbErr> {
        let scopes = scopes.into_iter().collect::<Vec<_>>();
        let mut best: HashMap<Scope, Tombstone> = HashMap::new();
        for tombstone in covering_tombstones(tx, &scopes)
            .await
            .map_err(tombstone_read_error)?
        {
            let replace = best.get(&tombstone.scope).is_none_or(|current| {
                tombstone_rank(tombstone.cause) < tombstone_rank(current.cause)
            });
            if replace {
                best.insert(tombstone.scope, tombstone);
            }
        }
        Ok(best
            .into_iter()
            .map(|(scope, tombstone)| (scope, (gone_code(tombstone.cause), tombstone.created_at)))
            .collect())
    }

    pub(super) fn version(&self, file: Uuid) -> Option<&space_agent_file_version::Model> {
        self.versions.get(&file)
    }

    pub(super) fn rows(&self) -> impl Iterator<Item = &space_agent_file_version::Model> {
        self.versions.values()
    }

    pub(super) fn deliverable(&self, file: &space_agent_file::Model) -> bool {
        self.visible(file)
            && self
                .version(file.id)
                .is_none_or(|row| row.agent_id.is_some() || row.restored_agent_id.is_some())
    }

    pub(super) fn tombstone(&self, file: &space_agent_file::Model) -> Option<&str> {
        Self::tombstone_at(file, self.version(file.id), &self.covered).map(|(code, _)| code)
    }

    pub(super) fn tombstone_at<'a>(
        file: &space_agent_file::Model,
        version: Option<&'a space_agent_file_version::Model>,
        covered: &HashMap<Scope, (&'static str, DateTime<FixedOffset>)>,
    ) -> Option<(&'a str, Option<DateTime<FixedOffset>>)> {
        let scopes = version.map_or_else(|| file_scopes(file.tenant_id, file), version_scopes);
        version
            .and_then(|row| {
                row.tombstone_code
                    .as_deref()
                    .map(|code| (code, row.erased_at))
            })
            .or_else(|| {
                scopes.iter().find_map(|scope| {
                    covered
                        .get(scope)
                        .copied()
                        .map(|(code, at)| (code, Some(at)))
                })
            })
    }

    pub(super) fn visible(&self, file: &space_agent_file::Model) -> bool {
        (file.link_address.is_some()
            || self
                .version(file.id)
                .is_some_and(|version| version.completed_at.is_some()))
            && self.tombstone(file).is_none()
    }
}

async fn load_evidence_for(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    file: &space_agent_file::Model,
    live: &AgentFileDetail,
) -> Result<Vec<EvidenceFor>, AgentFileError> {
    let version_ids = if file.link_address.is_some() {
        file.link_capture_version_id
            .filter(|_| {
                live.file
                    .file
                    .link
                    .as_ref()
                    .and_then(|link| link.capture.as_ref())
                    .is_some()
            })
            .into_iter()
            .collect()
    } else {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .ids_for_file(file.tenant_id, file.id)
            .await?
    };
    let pairs = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .evidence_checks_for(file.tenant_id, file.id, &version_ids)
        .await?;
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_goal: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for (goal_id, check_id) in pairs {
        by_goal.entry(goal_id).or_default().insert(check_id);
    }
    let goal_ids: Vec<Uuid> = by_goal.keys().copied().collect();
    let goals = load_readable_goals(state, tx, caller, file, &goal_ids).await?;
    build_evidence_entries((state, tx, caller), &live.space.name, goals, &by_goal).await
}

async fn load_readable_goals(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    file: &space_agent_file::Model,
    goal_ids: &[Uuid],
) -> Result<Vec<space_goal::Model>, AgentFileError> {
    let repo = GoalRepository::builder()
        .token_space(caller.token_space())
        .connection(tx)
        .build();
    let mut goals = Vec::new();
    for chunk in unique_uuids(goal_ids).chunks(RESULT_BATCH) {
        goals.extend(repo.by_ids(chunk).await?);
    }
    goals.retain(|goal| goal.tenant_id == file.tenant_id && goal.space_id == file.space_id);
    if goals.is_empty() {
        return Ok(Vec::new());
    }
    let allowed =
        readable_live_goals(state.caller_policy(), tx, Some(caller), goals.iter()).await?;
    goals.retain(|goal| allowed.contains(&goal.id));
    goals.sort_by_key(|goal| goal.number);
    Ok(goals)
}

async fn build_evidence_entries(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    space_name: &str,
    goals: Vec<space_goal::Model>,
    by_goal: &HashMap<Uuid, HashSet<Uuid>>,
) -> Result<Vec<EvidenceFor>, AgentFileError> {
    let mut entries = Vec::new();
    // Board::load is single-goal; current_checks loads one goal at a time to match get_goal.
    for goal in goals {
        let Some(check_ids) = by_goal.get(&goal.id) else {
            continue;
        };
        let (title, mut checks) = current_checks((tx, state, caller), &goal, space_name)
            .await
            .map_err(map_goal_error)?;
        checks.retain(|(_, check)| check_ids.contains(&check.id));
        checks.sort_by_key(|(number, _)| *number);
        let goal_ref = AttachmentGoal {
            id: goal.id,
            key: format_key(KeyKind::Goal, goal.number),
            title,
        };
        for (_, check) in checks {
            entries.push(EvidenceFor {
                goal: goal_ref.clone(),
                check: AttachmentCheck {
                    id: check.id,
                    key: check.key,
                },
                wording: check.wording,
                state: check.state,
                state_line: check.state_line,
            });
        }
    }
    Ok(entries)
}

fn map_goal_error(error: GoalError) -> AgentFileError {
    match error {
        GoalError::Database(err) => AgentFileError::Database(err),
        other => AgentFileError::Internal(other.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranked_file_after_rejects_stale_v1_cursor() {
        let v1 = CursorBinding::builder()
            .list("space-files-ranked:abc")
            .caller("person:00000000-0000-0000-0000-000000000001")
            .version(1u16)
            .build();
        let current = CursorBinding::builder()
            .list("space-files-ranked:abc")
            .caller("person:00000000-0000-0000-0000-000000000001")
            .version(RANKED_FILE_CURSOR_VERSION)
            .build();
        let cursor = encode_keyset(&v1, SortKey::Text("1:1000".to_owned()), Uuid::nil());
        assert!(matches!(
            ranked_file_after(&current, Some(&cursor)),
            Err(AgentFileError::InvalidCursor)
        ));
    }
}
