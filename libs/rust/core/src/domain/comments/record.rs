use std::collections::HashSet;
use std::iter::once;

use lorebay_messages::{Message, Value, message};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{ColumnTrait, Condition, DatabaseTransaction, QueryFilter, QuerySelect};
use uuid::Uuid;

use super::super::agent_files::file_display_name;
use super::super::id::encode_task_id;
use super::super::key::{ItemRef, KeyKind, format_key, is_key_shaped};
use super::super::knowledge::find_entry_in_space;
use super::super::knowledge_proposals::proposal_visible;
use super::super::person_request_input::PersonRequestStatus;
use super::super::person_requests::{person_request_result, read_person_request};
use super::super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space, check_space_membership,
    read_operation_allowed, tenant_space,
};
use super::super::space_state::{SpaceEntry, open_space};
use super::super::task_access::{TaskAccessError, TaskCheck, resolve_task};
use super::super::tasks::{current_result_row, task_in_resolved_space};
use super::{
    CommentError, CommentRecordIds, CommentRecordKind, CommentRecordRef, CommentTarget,
    CommentVersion, check_comment_caller,
};
use crate::entity::{
    space, space_agent_file, space_agent_file_version as file_version, space_comment,
    space_knowledge, space_knowledge_proposal, space_task,
};
use crate::operation::OperationAccess;
use crate::repository::agent_file_version::live_file_versions;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, CommentRecordKey, CommentVersions,
    KnowledgeProposalRepository, KnowledgeVersionRepository, MemberRepository, PinLockRepository,
    RESULT_BATCH, TaskRepository, TaskResultRepository, lock_comments,
};
use crate::{
    CallTarget, Caller, CallerError, KnowledgeTarget, LibraryState, PersonRequestError, TaskError,
    Write, lock_tenant_for_write, messages,
};

pub(super) struct OpenRecord {
    pub key: CommentRecordKey,
    pub space: AuthorizedSpace,
    pub outer_id: Uuid,
    pub record: CommentRecordIds,
    pub label: Message,
    pub record_key: String,
    pub request_key: Option<String>,
    pub pending_proposal_rule_change: Option<bool>,
    latest_entry_version: Option<i64>,
    versions: Vec<CommentVersion>,
    revision: Option<i64>,
    unversioned: bool,
}

struct Record {
    outer_id: Uuid,
    id: Uuid,
    wire: CommentRecordIds,
    label: Message,
    record_key: String,
    request_key: Option<String>,
    pending_proposal_rule_change: Option<bool>,
    latest_entry_version: Option<i64>,
    versions: Vec<(Uuid, i64)>,
    revision: Option<i64>,
    unversioned: bool,
}

impl CommentRecordKind {
    pub(super) const fn read_operation(self) -> &'static str {
        match self {
            Self::Entry => "get_knowledge",
            Self::File => "get_file",
            Self::Proposal => "get_request",
            Self::Result => "get_task",
        }
    }
}

impl OpenRecord {
    pub fn require_editable(&self, row: &space_comment::Model) -> Result<(), CommentError> {
        if row.state == "text_removed" {
            return Err(CommentError::TextRemoved {
                number: row.number,
                label: self.label.clone(),
            });
        }
        Ok(())
    }

    pub fn requires_history(&self, id: Option<Uuid>) -> bool {
        self.versions
            .iter()
            .any(|version| version.id == id && Some(version.number) != self.latest_entry_version)
    }

    pub fn writable(&self) -> Result<(), CommentError> {
        if self.space.role == SpaceRole::Viewer {
            return Err(CommentError::ViewerWrite {
                space: self.space.space.name.clone(),
            });
        }
        Ok(())
    }

    pub fn version_ids(&self) -> Vec<Uuid> {
        self.versions
            .iter()
            .filter_map(|version| version.id)
            .collect()
    }

    pub fn version_filter<'a>(&self, ids: &'a [Uuid]) -> CommentVersions<'a> {
        if self.unversioned || self.revision.is_some() {
            CommentVersions::Unversioned
        } else if matches!(self.record.kind, CommentRecordKind::File) {
            CommentVersions::File(self.key.record_id)
        } else {
            CommentVersions::Listed(ids)
        }
    }

    pub async fn resolve_comment_versions(
        &mut self,
        tx: &DatabaseTransaction,
        rows: &[space_comment::Model],
        target: Option<i64>,
    ) -> Result<(), CommentError> {
        if !matches!(self.record.kind, CommentRecordKind::File) || self.unversioned {
            return Ok(());
        }
        let latest = self.versions.first().map(|version| version.number);
        let mut ids = rows
            .iter()
            .filter_map(|row| row.version_id)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        let target = target.filter(|number| Some(*number) != latest);
        for (index, chunk) in ids.chunks(RESULT_BATCH).chain(once(&[][..])).enumerate() {
            let number = target.filter(|_| index == 0);
            if chunk.is_empty() && number.is_none() {
                continue;
            }
            let mut selected =
                Condition::any().add(file_version::Column::Id.is_in(chunk.iter().copied()));
            if let Some(number) = number {
                selected = selected.add(file_version::Column::VersionNumber.eq(number));
            }
            let versions = live_file_versions(self.key.record_id)
                .filter(selected)
                .select_only()
                .columns([
                    file_version::Column::Id,
                    file_version::Column::VersionNumber,
                ])
                .into_tuple::<(Uuid, i64)>()
                .all(tx)
                .await?;
            self.versions
                .extend(versions.into_iter().map(|(id, number)| CommentVersion {
                    id: Some(id),
                    number,
                    is_latest: Some(number) == latest,
                }));
        }
        Ok(())
    }

    pub fn version_for_add(
        &self,
        number: Option<i64>,
    ) -> Result<Option<CommentVersion>, CommentError> {
        if let Some(revision) = self.revision {
            return number
                .is_none_or(|number| number == revision)
                .then(|| Some(proposal_version(revision, revision)))
                .ok_or(CommentError::NotFound);
        }
        if !self.unversioned
            && self.versions.is_empty()
            && matches!(
                self.record.kind,
                CommentRecordKind::File | CommentRecordKind::Result
            )
        {
            return Err(CommentError::NotOffered);
        }
        match (self.unversioned, number) {
            (true, None) => Ok(None),
            (_, Some(number)) => self
                .versions
                .iter()
                .copied()
                .find(|version| version.number == number)
                .map(Some)
                .ok_or(CommentError::NotFound),
            (false, None) => self
                .versions
                .iter()
                .copied()
                .find(|version| version.is_latest)
                .map(Some)
                .ok_or(CommentError::NotFound),
        }
    }

    pub fn version(&self, row: &space_comment::Model) -> Option<CommentVersion> {
        if let Some(revision) = self.revision {
            return row
                .version_number
                .map(|number| proposal_version(number, revision));
        }
        self.versions
            .iter()
            .copied()
            .find(|version| version.id == row.version_id)
    }

    pub fn version_visible(&self, row: &space_comment::Model) -> bool {
        self.unversioned && row.version_id.is_none() || self.version(row).is_some()
    }
}

/// Refuses a comment on a request once the caller can read that request.
pub async fn refuse_request_comments(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    request: &str,
) -> CommentError {
    if let Err(error) = check_comment_caller(state, caller) {
        return error;
    }
    match read_person_request(state, caller, space, request).await {
        Ok(_) => CommentError::NotOffered,
        Err(error) => request_error(error),
    }
}

pub(super) async fn open_record(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
) -> Result<OpenRecord, CommentError> {
    let space = check_space(access, caller, target.space, READ_ROLES).await?;
    open_record_in_space(access, state, caller, target, space).await
}

pub(in crate::domain) fn require_removal_owner(
    space: &AuthorizedSpace,
) -> Result<(), SpaceAccessError> {
    if space.role != SpaceRole::Owner {
        return Err(SpaceAccessError::CommentRemovalRoleRequired {
            space: space.space.name.clone(),
        });
    }
    Ok(())
}

pub(super) async fn open_removal_record(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
) -> Result<OpenRecord, CommentError> {
    let mut space = check_space_membership(access, caller, target.space, READ_ROLES, false).await?;
    require_removal_owner(&space)?;
    if let OperationAccess::Write(write) = access {
        // Hold the effective role through commit, taking the membership lock before record locks.
        let member = MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_person(space.space.id, caller.person_id())
            .await?
            .ok_or(CommentError::NotFound)?;
        space.role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
        require_removal_owner(&space)?;
        space.space = open_space(write, space.space.id, SpaceEntry::Target(space.role)).await?;
    }
    open_record_in_space(access, state, caller, target, space).await
}

async fn open_record_in_space(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    target: CommentTarget<'_>,
    space: AuthorizedSpace,
) -> Result<OpenRecord, CommentError> {
    let tx = access.handle().transaction();
    let operation = match target.record {
        CommentRecordRef::Entry(_) => CommentRecordKind::Entry,
        CommentRecordRef::File(_) => CommentRecordKind::File,
        CommentRecordRef::Proposal(_) => CommentRecordKind::Proposal,
        CommentRecordRef::Result(_) => CommentRecordKind::Result,
    }
    .read_operation();
    if !read_allowed(tx, state, caller, target.space, operation).await? {
        return Err(CommentError::NotFound);
    }
    let locked_outer = if matches!(access, OperationAccess::Write(_)) {
        let id = outer_id(tx, caller, &space.space, target.record).await?;
        lock_comments(tx, space.space.tenant_id, id).await?;
        Some(id)
    } else {
        None
    };
    let record = match target.record {
        CommentRecordRef::Entry(key) => {
            open_entry(tx, state, caller, &space, (target.space, key)).await?
        }
        CommentRecordRef::File(key) => open_file(tx, &space.space, key).await?,
        CommentRecordRef::Proposal(id) => {
            open_proposal(access, state, caller, &space, (target.space, id)).await?
        }
        CommentRecordRef::Result(key) => open_result(tx, caller, &space.space, key).await?,
    };
    if locked_outer.is_some_and(|id| id != record.outer_id) {
        return Err(CommentError::NotFound);
    }
    let versions = visible_versions(tx, &space.space, &record).await?;
    Ok(OpenRecord {
        key: CommentRecordKey {
            tenant_id: space.space.tenant_id,
            kind: record.wire.kind.as_str(),
            record_id: record.id,
        },
        space,
        outer_id: record.outer_id,
        record: record.wire,
        label: record.label,
        record_key: record.record_key,
        request_key: record.request_key,
        pending_proposal_rule_change: record.pending_proposal_rule_change,
        latest_entry_version: record.latest_entry_version,
        versions,
        revision: record.revision,
        unversioned: record.unversioned,
    })
}

async fn outer_id(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    record: CommentRecordRef<'_>,
) -> Result<Uuid, CommentError> {
    match record {
        CommentRecordRef::Entry(key) => Ok(entry_in_space(tx, space.id, key).await?.id),
        CommentRecordRef::File(key) => file_in_space(tx, space, key)
            .await?
            .task_id
            .ok_or(CommentError::NotFound),
        CommentRecordRef::Proposal(id) => {
            Ok(proposal_in_space(tx, space.id, id).await?.knowledge_id)
        }
        CommentRecordRef::Result(key) => Ok(result_task(tx, caller, space, key).await?.id),
    }
}

pub(in crate::domain) async fn lock_task_pins_and_comments(
    write: &Write<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<Option<Uuid>, TaskAccessError> {
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let path = match check.path_space {
        Some(key) => Some(tenant_space(tx, caller, key).await?.0),
        None => None,
    };
    let task = resolve_task(tx, caller, path.as_ref(), check.task_id)
        .await?
        .filter(|task| path.as_ref().is_none_or(|space| task.space_id == space.id));
    if let Some(task) = &task {
        PinLockRepository(tx)
            .lock(task.tenant_id, task.space_id)
            .await?;
        lock_comments(tx, task.tenant_id, task.id).await?;
    }
    Ok(task.map(|task| task.id))
}

async fn open_file(
    tx: &DatabaseTransaction,
    space: &space::Model,
    key: &str,
) -> Result<Record, CommentError> {
    let file = file_in_space(tx, space, key).await?;
    let task_id = file.task_id.ok_or(CommentError::NotFound)?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&task_id.to_string())
        .await?
        .filter(|task| task.space_id == space.id)
        .ok_or(CommentError::NotFound)?;
    let link = file.link_address.is_some();
    let versions = if link {
        Vec::new()
    } else {
        let latest = AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .latest_live_version((file.tenant_id, file.id))
            .await?
            .ok_or(CommentError::NotFound)?;
        vec![latest]
    };
    #[expect(clippy::disallowed_methods, reason = "file display name")]
    let label = Message::verbatim(file_display_name(&file));
    Ok(Record {
        outer_id: task.id,
        id: file.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::File,
            id: file.id.to_string(),
        },
        label,
        record_key: format_key(KeyKind::File, file.number),
        request_key: None,
        pending_proposal_rule_change: None,
        latest_entry_version: None,
        versions,
        revision: None,
        unversioned: link,
    })
}

async fn open_result(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    key: &str,
) -> Result<Record, CommentError> {
    let task = result_task(tx, caller, space, key).await?;
    let current = current_result_row(tx, &task).await?;
    let history = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .list(&task.id.to_string(), None, i64::MAX.unsigned_abs())
        .await?;
    let current_id = current.as_ref().map(|row| row.id);
    let versions = current
        .into_iter()
        .chain(history.into_iter().filter(|row| Some(row.id) != current_id))
        .map(|row| (row.id, row.version))
        .collect();
    Ok(Record {
        id: task.id,
        outer_id: task.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::Result,
            id: encode_task_id(task.random_id),
        },
        label: message!(
            messages,
            "comment-label-result",
            task = Value::Text(format_key(KeyKind::Task, task.number)),
        ),
        record_key: format_key(KeyKind::Task, task.number),
        request_key: None,
        pending_proposal_rule_change: None,
        latest_entry_version: None,
        versions,
        revision: None,
        unversioned: false,
    })
}

async fn read_allowed(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    operation: &'static str,
) -> anyhow::Result<bool> {
    read_operation_allowed(tx, state, caller, CallTarget::Space(space), operation).await
}

async fn open_entry(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    space: &AuthorizedSpace,
    (space_ref, key): (&str, &str),
) -> Result<Record, CommentError> {
    let entry = entry_in_space(tx, space.space.id, key).await?;
    let latest = entry.latest_version.ok_or(CommentError::NotFound)?;
    let mut versions = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .identities(entry.id)
        .await?;
    if versions.len() > 1
        && !read_allowed(tx, state, caller, space_ref, "get_knowledge_history").await?
    {
        versions.retain(|(_, number)| *number == latest);
    }
    #[expect(clippy::disallowed_methods, reason = "Knowledge entry key")]
    let label = Message::verbatim(format_key(KeyKind::Knowledge, entry.number));
    Ok(Record {
        outer_id: entry.id,
        id: entry.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::Entry,
            id: entry.id.to_string(),
        },
        label,
        record_key: format_key(KeyKind::Knowledge, entry.number),
        request_key: None,
        pending_proposal_rule_change: None,
        latest_entry_version: Some(latest),
        versions,
        revision: None,
        unversioned: false,
    })
}

async fn open_proposal(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    space: &AuthorizedSpace,
    (space_ref, id): (&str, &str),
) -> Result<Record, CommentError> {
    let handle = access.handle();
    let tx = handle.transaction();
    let child = proposal_in_space(tx, space.space.id, id).await?;
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        Some(&space.space.id.to_string()),
        ItemRef::Id(&child.request_id.to_string()),
    )
    .await
    .map_err(request_error)?;
    let child_id = child.id.to_string();
    let proposal = request
        .details
        .proposals
        .iter()
        .find(|proposal| proposal.id == child_id)
        .ok_or(CommentError::NotFound)?;
    let pending_proposal_rule_change = if proposal.status == PersonRequestStatus::Pending {
        Some(pending_rule_change(tx, state, caller, (space, space_ref, child.id)).await?)
    } else {
        None
    };
    let key = proposal
        .target
        .key
        .as_deref()
        .ok_or(CommentError::NotFound)?;
    Ok(Record {
        outer_id: child.knowledge_id,
        id: child.id,
        wire: CommentRecordIds {
            kind: CommentRecordKind::Proposal,
            id: child_id,
        },
        label: message!(
            messages,
            "comment-label-proposal",
            key = Value::Text(key.to_owned()),
        ),
        record_key: key.to_owned(),
        request_key: request.details.key.clone(),
        pending_proposal_rule_change,
        latest_entry_version: None,
        versions: Vec::new(),
        revision: Some(proposal.revision),
        unversioned: false,
    })
}

async fn pending_rule_change(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    (space, space_ref, child_id): (&AuthorizedSpace, &str, Uuid),
) -> Result<bool, CommentError> {
    if !read_allowed(tx, state, caller, space_ref, "list_knowledge_proposals").await? {
        return Err(CommentError::NotFound);
    }
    let open = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .open_meta(space.space.id, child_id)
        .await?
        .ok_or(CommentError::NotFound)?;
    let rule_change = open.entry_rule || open.new_rule.is_some();
    if !proposal_visible(space.role, rule_change) {
        return Err(CommentError::NotFound);
    }
    Ok(rule_change)
}

fn proposal_version(number: i64, current: i64) -> CommentVersion {
    CommentVersion {
        id: None,
        number,
        is_latest: number == current,
    }
}

async fn entry_in_space(
    tx: &DatabaseTransaction,
    space: Uuid,
    key: &str,
) -> Result<space_knowledge::Model, CommentError> {
    if !is_key_shaped(KeyKind::Knowledge, key) {
        return Err(CommentError::NotFound);
    }
    let target = KnowledgeTarget::from_reference(key.to_ascii_uppercase())
        .map_err(|_| CommentError::NotFound)?;
    find_entry_in_space(tx, &space.to_string(), &target)
        .await?
        .ok_or(CommentError::NotFound)
}

async fn proposal_in_space(
    tx: &DatabaseTransaction,
    space: Uuid,
    id: &str,
) -> Result<space_knowledge_proposal::Model, CommentError> {
    KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .in_space(space, id)
        .await?
        .ok_or(CommentError::NotFound)
}

fn request_error(error: PersonRequestError) -> CommentError {
    match error {
        PersonRequestError::NotFound
        | PersonRequestError::Access(
            SpaceAccessError::NotFound
            | SpaceAccessError::PermissionRequired
            | SpaceAccessError::ViewerOnly { .. },
        )
        | PersonRequestError::Caller(CallerError::Refused(_)) => CommentError::NotFound,
        PersonRequestError::Access(error) => error.into(),
        PersonRequestError::Caller(error) => error.into(),
        PersonRequestError::Database(error) => error.into(),
        other => CommentError::Internal(other.into()),
    }
}

async fn file_in_space(
    tx: &DatabaseTransaction,
    space: &space::Model,
    key: &str,
) -> Result<space_agent_file::Model, CommentError> {
    AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_space(&space.id.to_string(), ItemRef::parse(KeyKind::File, key))
        .await?
        .filter(|file| file.completed_at.is_some() || file.latest_version.is_some())
        .ok_or(CommentError::NotFound)
}

async fn result_task(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    key: &str,
) -> Result<space_task::Model, CommentError> {
    task_in_resolved_space(tx, caller, space, key)
        .await
        .map_err(|error| match error {
            TaskError::NotFound | TaskError::Access(TaskAccessError::NotFound) => {
                CommentError::NotFound
            }
            other => CommentError::Internal(other.into()),
        })
}

async fn visible_versions(
    tx: &DatabaseTransaction,
    space: &space::Model,
    record: &Record,
) -> Result<Vec<CommentVersion>, CommentError> {
    let mut scopes = vec![
        Scope {
            kind: ScopeKind::Tenant,
            id: space.tenant_id,
        },
        Scope {
            kind: ScopeKind::Space,
            id: space.id,
        },
        Scope {
            kind: ScopeKind::Record,
            id: record.outer_id,
        },
    ];
    if matches!(record.wire.kind, CommentRecordKind::File) {
        scopes.push(Scope {
            kind: ScopeKind::File,
            id: record.id,
        });
    }
    if matches!(record.wire.kind, CommentRecordKind::Proposal) {
        scopes.push(Scope {
            kind: ScopeKind::Record,
            id: record.id,
        });
    }
    scopes.extend(record.versions.iter().map(|(id, _)| Scope {
        kind: ScopeKind::Version,
        id: *id,
    }));
    let mut erased = HashSet::new();
    for tombstone in covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
    {
        if tombstone.cause == ErasureCause::Removal
            && !matches!(record.wire.kind, CommentRecordKind::File)
        {
            continue;
        }
        if tombstone.scope.kind != ScopeKind::Version {
            return Err(CommentError::NotFound);
        }
        erased.insert(tombstone.scope.id);
    }
    Ok(record
        .versions
        .iter()
        .filter(|(id, _)| !erased.contains(id))
        .enumerate()
        .map(|(index, (id, number))| CommentVersion {
            id: Some(*id),
            number: *number,
            is_latest: record
                .latest_entry_version
                .map_or(index == 0, |latest| *number == latest),
        })
        .collect())
}
