use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{Scope, ScopeKind, Tombstone, covering_tombstones};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use serde::Serialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::AgentMark;
use super::agent_file_stores::{file_scopes, read_file_detail, read_file_text, version_scopes};
use super::agent_files::{file_adder, file_person_names, path_file};
use super::agent_names::{agent_name, agent_names_for_caller};
use super::file_gone::{erased_values_with_by, gone_code, gone_line, tombstone_rank};
use super::file_scan::classify_file_kind;
use super::id::{decode_task_id, encode_task_id};
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge_proposals::{KnowledgeProposalActor, KnowledgeProposalVendor};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::names_and_former;
use super::request_decide::live_database_now;
use super::space_access::{READ_ROLES, check_space};
use super::spaces::space_identity;
use super::task_marks::{add_agent_marks, agent_mark, file_slot, vendor_marks};
use super::turned_down::TurnedDown;
use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::{space_agent_file, space_agent_file_version, space_task};
use crate::events::tombstone_read_error;
use crate::operation::OperationAccess;
use crate::repository::agent_file_version::FileVersionHistoryRow;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalCheckRepository, GoalFindingRepository,
    GoalRepository, RESULT_BATCH, SpaceFileAfter, SpaceFileListRequest, TaskFileAfter,
    TaskRepository, task_file_rank,
};
use crate::{
    AgentFile, AgentFileError, AgentFileRead, AgentVendorMark, CallTarget, Caller, FileAt,
    FileStreams, FileVersionState, LibraryState, OperationHandle, Page, PageOptions, SpaceIdentity,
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

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFileGroup {
    pub task: FileTaskIdentity,
    pub files: Vec<SpaceFileSummary>,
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

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileDetail {
    #[serde(flatten)]
    pub file: SpaceFileSummary,
    pub space: SpaceIdentity,
    pub task: Option<FileTaskIdentity>,
    pub attached_to: Option<FileAttachment>,
    pub versions: Vec<FileVersion>,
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
) -> Result<Page<TaskFileGroup>, AgentFileError> {
    options.validate(state.settings().core.pages.largest)?;
    if let Some(name) = &filters.name {
        let (task, name) = name
            .split_once('/')
            .ok_or(AgentFileError::InvalidFilter("name"))?;
        if !matches!(ItemRef::parse(KeyKind::Task, task), ItemRef::Key(_))
            || name.is_empty()
            || name.contains('\0')
        {
            return Err(AgentFileError::InvalidFilter("name"));
        }
    }
    if let Some(task) = &filters.task {
        let valid = match ItemRef::parse(KeyKind::Task, task) {
            ItemRef::Key(_) => true,
            ItemRef::Id(id) => decode_task_id(id).is_some(),
        };
        if !valid {
            return Err(AgentFileError::InvalidFilter("task"));
        }
    }
    let scope = serde_json::to_string(&(&caller.tenant_id, space, &filters))
        .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("space-files:{}", sha256_hex(&scope)), 1, caller);
    let after = space_file_after(&binding, options.cursor.as_deref())?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                let read = FileRead {
                    options: &options,
                    filters: &filters,
                    after,
                    binding: &binding,
                };
                let mut page =
                    list_file_page(handle, state.settings(), caller, space, read).await?;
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
                let file = space_file_at(handle, caller, at).await?;
                read_file_detail(state, handle.transaction(), caller, &file, version).await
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

pub(super) async fn file_detail(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    file: space_agent_file::Model,
    version: Option<&space_agent_file_version::Model>,
) -> Result<AgentFileDetail, AgentFileError> {
    let identity = space_identity(
        OperationHandle::Read(tx, &state.settings().catalogs),
        &file.space_id.to_string(),
    )
    .await?;
    if let Some(goal_id) = file.goal_id {
        return check_file_detail(state, tx, caller, (file, version, identity, goal_id)).await;
    }
    if file.knowledge_id.is_some() {
        let (attachment, people) =
            super::knowledge_files::load_knowledge_attachment(tx, caller, &file, version).await?;
        return attached_file_detail((state, tx), (file, version, identity), (attachment, people))
            .await;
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
    summary.file.agent_mark = mark;
    mark_former(&mut summary.file, &former);
    Ok(AgentFileDetail {
        file: summary,
        space: identity,
        task: Some(FileTaskIdentity::from_model(task, state.settings())),
        attached_to: None,
        versions,
    })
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
    (attached_to, people): (FileAttachment, HashMap<String, String>),
) -> Result<AgentFileDetail, AgentFileError> {
    let names = HashMap::new();
    let (versions, _, former) = file_history(state, tx, (&file, None), &names).await?;
    let name = file
        .check_name
        .clone()
        .or_else(|| file.file_name.clone())
        .ok_or_else(|| DbErr::Type("Missing attached file name".into()))?;
    let kind = classify_file_kind(&name).to_owned();
    let mut summary = SpaceFileSummary {
        space: None,
        name: name.clone(),
        title: name,
        kind,
        file: AgentFile::from_row(file, version, &names, &people, state.settings())?,
    };
    mark_former(&mut summary.file, &former);
    Ok(AgentFileDetail {
        file: summary,
        space: identity,
        task: None,
        attached_to: Some(attached_to),
        versions,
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
) -> Result<(FileAttachment, HashMap<String, String>), AgentFileError> {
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
    let (people, former) =
        names_and_former(tx, &caller.tenant_id, &[attacher_id.to_string()]).await?;
    let mut attached_by = file_adder(Some(attacher_id), &people)?;
    attached_by.former = former.contains(&attached_by.id);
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
fn mark_former(file: &mut AgentFile, former: &HashSet<String>) {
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
        let (people, former) = names_and_former(tx, &tenant, &sponsor).await?;
        return Ok((Vec::new(), marked_agent(found, &people, &former)?, former));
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
    let (people, former) = names_and_former(tx, &tenant, &people).await?;
    let mark = marked_agent(shown_mark, &people, &former)?;
    let versions = versions
        .into_iter()
        .map(|(row, tombstone)| {
            let mut version = FileVersion::from_row(row, tombstone, names, &people, &marks)?;
            version.mark_former(&former);
            Ok(version)
        })
        .collect::<Result<_, AgentFileError>>()?;
    Ok((versions, mark, former))
}

fn marked_agent(
    found: Option<&AgentVendorMark>,
    people: &HashMap<String, String>,
    former: &HashSet<String>,
) -> Result<Option<Box<AgentMark>>, DbErr> {
    let mut mark = agent_mark(found, people)?;
    if let Some(mark) = &mut mark {
        mark.sponsor.former = former.contains(&mark.sponsor.id.to_string());
    }
    Ok(mark)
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
        people: &HashMap<String, String>,
        marks: &HashMap<Uuid, AgentVendorMark>,
    ) -> Result<Self, AgentFileError> {
        let missing = || DbErr::Type("Incomplete file version".into());
        let number = row.version_number as u64;
        if let Some((code, erased_at)) = tombstone {
            let by = row
                .deleted_by
                .or(row.removed_by)
                .and_then(|id| people.get(&id.to_string()).map(String::as_str));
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
    (names, people): (&HashMap<Uuid, String>, &HashMap<String, String>),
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
                    summary
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page { items, next_cursor })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileRead<'a> {
    options: &'a PageOptions,
    filters: &'a SpaceFileFilters,
    after: Option<SpaceFileAfter>,
    binding: &'a CursorBinding,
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
                task: position.id,
                completed_at,
            }))
        }
        _ => Err(AgentFileError::InvalidCursor),
    }
}

async fn list_file_page(
    handle: OperationHandle<'_>,
    settings: &crate::LibrarySettings,
    caller: &Caller,
    space: &str,
    read: FileRead<'_>,
) -> Result<Page<TaskFileGroup>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let identity = authorized.identity(handle).await?;
    let space = authorized.space.id.to_string();
    let tx = handle.transaction();
    let repository = AgentFileRepository::builder().connection(tx).build();
    let mut tasks = repository
        .space_file_tasks(SpaceFileListRequest {
            space: &space,
            filters: read.filters,
            after: read.after,
            limit: read.options.page_size + 1,
        })
        .await?;
    let more = tasks.len() > read.options.page_size as usize;
    tasks.truncate(read.options.page_size as usize);
    let next_cursor = tasks
        .last()
        .filter(|_| more)
        .map(|(id, at)| encode_keyset(read.binding, SortKey::Integer(wire_time(*at)), *id));
    let ids = tasks.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let files = repository
        .files_in_tasks(&space, read.filters, &ids)
        .await?;
    let task_rows: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let names = agent_names_for_caller(tx, &[authorized.space.id], caller).await?;
    let versions = FileVisibility::load(tx, &files).await?;
    let people = file_person_names(tx, &caller.tenant_id, &files, versions.rows()).await?;
    let turned_down = TurnedDown::load(tx, &files).await?;
    let mut items = Vec::with_capacity(tasks.len());
    for (id, _) in tasks {
        let task = task_rows.get(&id).ok_or(AgentFileError::NotFound)?;
        let states = (&versions, &turned_down);
        let group = task_file_group(
            task,
            &files,
            states,
            (&names, &people),
            (&identity, settings),
        )?;
        if !group.files.is_empty() {
            items.push(group);
        }
    }
    Ok(Page { items, next_cursor })
}

fn task_file_group(
    task: &space_task::Model,
    files: &[space_agent_file::Model],
    (versions, turned_down): (&FileVisibility, &TurnedDown),
    (names, people): (&HashMap<Uuid, String>, &HashMap<String, String>),
    (identity, settings): (&SpaceIdentity, &crate::LibrarySettings),
) -> Result<TaskFileGroup, AgentFileError> {
    let files = files
        .iter()
        .filter(|file| file.task_id == Some(task.id) && versions.visible(file))
        .map(|file| {
            let mut summary = file_summary(
                file.clone(),
                versions.version(file.id),
                task.number,
                (names, people),
                settings,
            )?;
            summary.space = Some(identity.clone());
            turned_down.mark(file.id, &mut summary.file);
            Ok(summary)
        })
        .collect::<Result<Vec<_>, AgentFileError>>()?;
    Ok(TaskFileGroup {
        task: FileTaskIdentity::from_model(task.clone(), settings),
        files,
    })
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
        for group in scopes.chunks(RESULT_BATCH) {
            for tombstone in covering_tombstones(tx, group)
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
