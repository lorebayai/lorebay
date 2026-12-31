use lorebay_messages::message;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{Reference, is_id_shaped};
use url::form_urlencoded;
use uuid::Uuid;

use super::super::agent_files::file_display_name;
use super::super::key::{ItemRef, KeyKind, is_key_shaped as key, parse_key};
use super::super::knowledge::{entry_removed_error, find_entry_in_space, resolved_display_name};
use super::super::knowledge_error::KnowledgeError;
use super::super::knowledge_proposals::proposal_visible;
use super::super::person_requests::request_in_space;
use super::super::short_links::{FoundLink, find_space_item_link};
use super::super::space_access::{
    AuthorizedSpace, check_caller_namespace, read_operation_allowed, tenant_space,
};
use super::super::stored::stored_id;
use super::super::tasks::task_in_resolved_space;
use super::{PinError, PinTargetKind};
use crate::caller_policy::target_space_row;
use crate::entity::{space_agent_file, space_agent_file_version, space_pin, space_task};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, KnowledgeProposalRepository, TaskRepository,
};
use crate::{
    CallTarget, Caller, KnowledgeTarget, LibraryState, OperationHandle, PersonRequest,
    PersonRequestError, PersonRequestStatus, SpaceAccessError, TaskError, decode_task_id, messages,
};

pub(in crate::domain) struct Target {
    pub kind: PinTargetKind,
    pub id: Uuid,
    pub outer: Uuid,
    pub outer_kind: Option<&'static str>,
    pub version: Option<Uuid>,
    pub name: String,
}

#[derive(Clone, Copy)]
enum FileSelection {
    Record,
    Version(Option<i64>),
}

pub(in crate::domain) struct Resolver<'a> {
    pub handle: OperationHandle<'a>,
    pub state: &'a LibraryState,
    pub caller: &'a Caller,
    pub space: &'a AuthorizedSpace,
    pub space_ref: &'a str,
}

impl Resolver<'_> {
    pub async fn add(&self, input: &str, version: Option<i64>) -> Result<Target, PinError> {
        if input.is_empty() || input.contains('\0') {
            return Err(PinError::InvalidTarget(message!(
                messages,
                "core-validation-failed-pin-target"
            )));
        }
        let base = self.state.settings().web_base.trim_end_matches('/');
        let path = input
            .strip_prefix(base)
            .filter(|path| path.starts_with('/'))
            .unwrap_or(input);
        let target = if path.starts_with('/') {
            self.address(path, version).await?
        } else if key(KeyKind::File, input) || key(KeyKind::Knowledge, input) || is_uuid(input) {
            match self
                .record_at(&record_identifier(input), FileSelection::Version(version))
                .await
            {
                Err(PinError::NotFound) if is_uuid(input) => {
                    self.refuse_request_or_proposal(input).await?
                }
                other => other?,
            }
        } else if key(KeyKind::Task, input) || decode_task_id(input).is_some() {
            return self.refuse_task(input).await;
        } else if key(KeyKind::Request, input) {
            self.request(input).await?;
            return Err(PinError::NotOffered);
        } else if is_id_shaped(input) {
            return Err(PinError::NotFound);
        } else {
            self.path(input, true, version).await?
        };
        Ok(target)
    }

    pub async fn record(&self, input: &str) -> Result<Target, PinError> {
        self.record_at(input, FileSelection::Record).await
    }

    pub async fn require_pinned_version(&self, row: &space_pin::Model) -> Result<(), PinError> {
        if let Some(id) = row.version_id {
            let version = AgentFileVersionRepository::builder()
                .connection(self.handle.transaction())
                .build()
                .by_id(id, false)
                .await?;
            if !version
                .is_some_and(|version| live_version(&version) && version.file_id == row.target_id)
            {
                return Err(PinError::NotFound);
            }
            self.require_live(&[scope(ScopeKind::Version, id)]).await?;
        }
        Ok(())
    }

    async fn record_at(&self, input: &str, selection: FileSelection) -> Result<Target, PinError> {
        let is_record = matches!(selection, FileSelection::Record);
        let id = stored_id(input).is_some();
        let file = parse_key(KeyKind::File, input).is_some();
        let entry = parse_key(KeyKind::Knowledge, input).is_some();
        let task = is_record && (key(KeyKind::Task, input) || decode_task_id(input).is_some());
        if !id && !file && !entry && !task {
            return Err(PinError::InvalidTarget(message!(
                messages,
                "core-validation-failed-pin-target-key"
            )));
        }
        if task {
            return self.live_view(input).await;
        }
        if id || file {
            match self.file(input, selection).await {
                Err(PinError::NotFound) if id => {}
                found => return found,
            }
        }
        if !matches!(selection, FileSelection::Version(Some(_))) && (id || entry) {
            match self
                .entry(KnowledgeTarget::new(None, Some(input.to_owned())))
                .await
            {
                Err(PinError::NotFound) if id => {}
                found => return found,
            }
        }
        if is_record && id {
            return self.live_view_by_id(input).await;
        }
        Err(PinError::NotFound)
    }

    async fn refuse_request_or_proposal(&self, input: &str) -> Result<Target, PinError> {
        match self.proposal(input).await {
            Err(PinError::NotFound) => {
                self.request(input).await?;
                Err(PinError::NotOffered)
            }
            refusal => refusal,
        }
    }

    async fn address(&self, path: &str, version: Option<i64>) -> Result<Target, PinError> {
        let path = path.split_once('#').map_or(path, |(path, _)| path);
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let path = path.trim_start_matches('/');
        if let Some((kind @ ("s" | "f" | "k"), token)) = path.split_once('/')
            && !token.contains('/')
        {
            return self.short_link((kind, token), query, version).await;
        }
        let tx = self.handle.transaction();
        let route: Vec<_> = path.splitn(4, '/').collect();
        let [namespace, space, kind, value] = route.as_slice() else {
            return Err(PinError::NotFound);
        };
        check_caller_namespace(tx, self.caller, namespace)
            .await
            .map_err(SpaceAccessError::from)?;
        if tenant_space(tx, self.caller, space).await?.0.id != self.space.space.id {
            return Err(PinError::NotFound);
        }
        let value = decode_address_value(value).ok_or_else(invalid_address)?;
        let value = value.as_str();
        match *kind {
            "files" => {
                let version = address_version(query, version)?;
                if key(KeyKind::File, value) || is_uuid(value) {
                    self.file(&record_identifier(value), FileSelection::Version(version))
                        .await
                } else if is_id_shaped(value) {
                    Err(PinError::NotFound)
                } else {
                    self.path(value, false, version).await
                }
            }
            "knowledge" if version.is_none() => {
                if let Some(proposal) = value.strip_prefix("proposals/") {
                    return self.proposal(proposal).await;
                }
                let reference = if key(KeyKind::Knowledge, value) {
                    value.to_ascii_uppercase()
                } else {
                    value.to_owned()
                };
                self.entry(KnowledgeTarget::from_reference(reference)).await
            }
            "tasks" => self.task_address(value, version).await,
            "requests" => {
                self.request(value).await?;
                Err(PinError::NotOffered)
            }
            _ => Err(PinError::NotFound),
        }
    }

    async fn short_link(
        &self,
        (kind, token): (&str, &str),
        query: &str,
        version: Option<i64>,
    ) -> Result<Target, PinError> {
        let tx = self.handle.transaction();
        if kind == "s" {
            let target = CallTarget::ShortLink(token);
            if self.allowed(target, "get_link").await?
                && target_space_row(tx, self.caller, target)
                    .await?
                    .is_some_and(|space| space.id == self.space.space.id)
            {
                return Err(PinError::NotOffered);
            }
            return Err(PinError::NotFound);
        }
        let version = if kind == "f" {
            address_version(query, version)?
        } else {
            if version.is_some()
                || form_urlencoded::parse(query.as_bytes()).any(|(key, _)| key == "v")
            {
                return Err(PinError::NotFound);
            }
            None
        };
        let space_id = self.space.space.id.to_string();
        match find_space_item_link(tx, (&self.caller.tenant_id, &space_id), kind, token).await? {
            Some(FoundLink::File { id, .. }) => {
                self.file(&id, FileSelection::Version(version)).await
            }
            Some(FoundLink::Knowledge { id, .. }) => {
                self.entry(KnowledgeTarget::new(None, Some(id))).await
            }
            _ => Err(PinError::NotFound),
        }
    }

    async fn task_address(&self, value: &str, version: Option<i64>) -> Result<Target, PinError> {
        if version.is_none()
            && let Some(task) = value.strip_suffix("/live")
            && (key(KeyKind::Task, task) || decode_task_id(task).is_some())
        {
            return self.live_view(task).await;
        }
        self.refuse_task(value).await
    }

    async fn path(
        &self,
        path: &str,
        include_entry: bool,
        version: Option<i64>,
    ) -> Result<Target, PinError> {
        let mut found = match path.split_once('/') {
            Some((task, name)) if key(KeyKind::Task, task) => {
                self.named_file(task, name, version).await?
            }
            _ => None,
        };
        if include_entry && version.is_none() {
            match self
                .entry(KnowledgeTarget::new(Some(path.to_owned()), None))
                .await
            {
                Ok(_) if found.is_some() => {
                    return Err(PinError::InvalidTarget(message!(
                        messages,
                        "core-validation-failed-pin-target-ambiguous"
                    )));
                }
                Ok(entry) => found = Some(entry),
                Err(PinError::NotFound) => {}
                Err(PinError::EntryRemoved) if found.is_some() => {}
                Err(error) => return Err(error),
            }
        }
        found.ok_or(PinError::NotFound)
    }

    async fn named_file(
        &self,
        task: &str,
        name: &str,
        version: Option<i64>,
    ) -> Result<Option<Target>, PinError> {
        if !self.allowed_in_space("get_file").await? {
            return Ok(None);
        }
        let task = match self.task(task).await {
            Err(PinError::NotFound) => return Ok(None),
            other => other?,
        };
        let row = AgentFileRepository::builder()
            .connection(self.handle.transaction())
            .build()
            .by_task_and_name(task.id, name, false)
            .await?;
        match row {
            Some(row) => self.select_file(row, version).await,
            None => Ok(None),
        }
    }

    async fn file(&self, input: &str, selection: FileSelection) -> Result<Target, PinError> {
        if !self.allowed_in_space("get_file").await? {
            return Err(PinError::NotFound);
        }
        let files = AgentFileRepository::builder()
            .connection(self.handle.transaction())
            .build();
        let file = files
            .in_space(
                &self.space.space.id.to_string(),
                ItemRef::parse(KeyKind::File, input),
            )
            .await?
            .ok_or(PinError::NotFound)?;
        if file.knowledge_id.is_some() && !files.attachment_readable(&file, None).await? {
            if matches!(selection, FileSelection::Version(_)) && !self.caller.is_agent() {
                let reader = (
                    super::super::stored::require_stored_id(self.caller.person_id())?,
                    self.space.role,
                );
                if files.attachment_readable(&file, Some(reader)).await? {
                    return Err(PinError::InOpenProposal {
                        name: file_display_name(&file),
                    });
                }
            }
            return Err(PinError::NotFound);
        }
        match selection {
            FileSelection::Record => {
                if file.latest_version.is_none() && file.completed_at.is_none() {
                    return Err(PinError::NotFound);
                }
                let target = file_target(&file, None);
                self.require_live(&file_target_scopes(&target).collect::<Vec<_>>())
                    .await?;
                Ok(target)
            }
            FileSelection::Version(version) => self
                .select_file(file, version)
                .await?
                .ok_or(PinError::NotFound),
        }
    }

    async fn select_file(
        &self,
        file: space_agent_file::Model,
        version: Option<i64>,
    ) -> Result<Option<Target>, PinError> {
        if version.is_some() && file.link_address.is_some() {
            return Ok(None);
        }
        let versions = AgentFileVersionRepository::builder()
            .connection(self.handle.transaction())
            .build();
        let scope = (file.tenant_id, file.id);
        let current = match version {
            Some(number) => Some(number),
            None => versions
                .latest_pin_visible_version(scope)
                .await?
                .map(|(_, number)| number),
        };
        let stored = match current {
            Some(number) => versions.in_tenant_by_file_and_number(scope, number).await?,
            None => None,
        };
        let version = match stored.as_ref().filter(|row| live_version(row)) {
            Some(row) => Some(row.id),
            None if file.link_address.is_some() => None,
            None => return Ok(None),
        };
        let target = file_target(&file, version);
        match self
            .require_live(&file_target_scopes(&target).collect::<Vec<_>>())
            .await
        {
            Ok(()) => Ok(Some(target)),
            Err(PinError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn entry(
        &self,
        target: Result<KnowledgeTarget, crate::KnowledgeInputError>,
    ) -> Result<Target, PinError> {
        let target = target.map_err(|_| PinError::NotFound)?;
        if !self.allowed_in_space("get_knowledge").await? {
            return Err(PinError::NotFound);
        }
        let entry = find_entry_in_space(
            self.handle.transaction(),
            &self.space.space.id.to_string(),
            &target,
        )
        .await?
        .filter(|entry| entry.latest_version.is_some())
        .ok_or(PinError::NotFound)?;
        self.require_live(&[scope(ScopeKind::Record, entry.id)])
            .await?;
        if entry.deleted_at.is_some() {
            return Err(
                match entry_removed_error(self.state, self.handle.transaction(), self.caller, entry)
                    .await
                {
                    KnowledgeError::EntryRemoved => PinError::EntryRemoved,
                    KnowledgeError::Internal(error) => PinError::Internal(error),
                    _ => PinError::NotFound,
                },
            );
        }
        Ok(Target {
            kind: PinTargetKind::Entry,
            id: entry.id,
            outer: entry.id,
            outer_kind: None,
            version: None,
            name: resolved_display_name(&entry),
        })
    }

    async fn task(&self, input: &str) -> Result<space_task::Model, PinError> {
        let normalized = if key(KeyKind::Task, input) {
            input.to_ascii_uppercase()
        } else {
            input.to_owned()
        };
        let task = task_in_resolved_space(
            self.handle.transaction(),
            self.caller,
            &self.space.space,
            &normalized,
        )
        .await
        .map_err(|error| match error {
            TaskError::NotFound | TaskError::Access(crate::TaskAccessError::NotFound) => {
                PinError::NotFound
            }
            other => PinError::Internal(other.into()),
        })?;
        self.require_live(&[scope(ScopeKind::Record, task.id)])
            .await?;
        Ok(task)
    }

    async fn live_view(&self, input: &str) -> Result<Target, PinError> {
        if !self.allowed_in_space("get_task").await? {
            return Err(PinError::NotFound);
        }
        Ok(live_view_target(&self.task(input).await?))
    }

    async fn live_view_by_id(&self, input: &str) -> Result<Target, PinError> {
        if !self.allowed_in_space("get_task").await? {
            return Err(PinError::NotFound);
        }
        let task = TaskRepository::builder()
            .connection(self.handle.transaction())
            .build()
            .by_id(input)
            .await?
            .filter(|task| task.space_id == self.space.space.id)
            .ok_or(PinError::NotFound)?;
        self.require_live(&[scope(ScopeKind::Record, task.id)])
            .await?;
        Ok(live_view_target(&task))
    }

    async fn refuse_task(&self, input: &str) -> Result<Target, PinError> {
        if !self.allowed_in_space("get_task").await? {
            return Err(PinError::NotFound);
        }
        self.task(input).await?;
        Err(PinError::NotOffered)
    }

    async fn request(&self, input: &str) -> Result<PersonRequest, PinError> {
        if !self.allowed_in_space("get_request").await? {
            return Err(PinError::NotFound);
        }
        let key = record_identifier(input);
        let (request, _) = request_in_space(
            (self.handle, self.state),
            self.caller,
            self.space_ref,
            ItemRef::parse(KeyKind::Request, &key),
        )
        .await
        .map_err(|error| match error {
            PersonRequestError::NotFound
            | PersonRequestError::Access(
                SpaceAccessError::NotFound
                | SpaceAccessError::PermissionRequired
                | SpaceAccessError::ViewerOnly { .. },
            )
            | PersonRequestError::Caller(crate::CallerError::Refused(_)) => PinError::NotFound,
            other => PinError::Internal(other.into()),
        })?;
        self.require_live(&[scope(
            ScopeKind::Record,
            Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?,
        )])
        .await?;
        Ok(request)
    }

    async fn proposal(&self, input: &str) -> Result<Target, PinError> {
        let proposals = KnowledgeProposalRepository::builder()
            .connection(self.handle.transaction())
            .build();
        let space = self.space.space.id;
        let child = proposals
            .in_space(space, &record_identifier(input))
            .await?
            .ok_or(PinError::NotFound)?;
        let request = self.request(&child.request_id.to_string()).await?;
        let visible = request
            .details
            .proposals
            .iter()
            .find(|proposal| proposal.id == child.id.to_string())
            .ok_or(PinError::NotFound)?;
        if visible.status == PersonRequestStatus::Pending {
            let open = proposals
                .open_meta(space, child.id)
                .await?
                .ok_or(PinError::NotFound)?;
            if !self.allowed_in_space("list_knowledge_proposals").await?
                || !proposal_visible(self.space.role, open.entry_rule || open.new_rule.is_some())
            {
                return Err(PinError::NotFound);
            }
        }
        self.require_live(&[
            scope(ScopeKind::Record, child.id),
            scope(ScopeKind::Record, child.knowledge_id),
        ])
        .await?;
        Err(PinError::NotOffered)
    }

    async fn allowed_in_space(&self, operation: &'static str) -> Result<bool, PinError> {
        self.allowed(CallTarget::Space(self.space_ref), operation)
            .await
    }

    async fn allowed(
        &self,
        target: CallTarget<'_>,
        operation: &'static str,
    ) -> Result<bool, PinError> {
        Ok(read_operation_allowed(
            self.handle.transaction(),
            self.state,
            self.caller,
            target,
            operation,
        )
        .await?)
    }

    async fn hidden(&self, scopes: &[Scope]) -> Result<Vec<Scope>, PinError> {
        Ok(covering_tombstones(self.handle.transaction(), scopes)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .filter(|row| row.cause != ErasureCause::Removal)
            .map(|row| row.scope)
            .collect())
    }

    async fn require_live(&self, scopes: &[Scope]) -> Result<(), PinError> {
        if !self.hidden(scopes).await?.is_empty() {
            return Err(PinError::NotFound);
        }
        Ok(())
    }
}

fn live_view_target(task: &space_task::Model) -> Target {
    Target {
        kind: PinTargetKind::LiveView,
        id: task.id,
        outer: task.id,
        outer_kind: Some("task"),
        version: None,
        name: task.title.clone(),
    }
}

fn file_target(file: &space_agent_file::Model, version: Option<Uuid>) -> Target {
    let kind = if file.link_address.is_some() {
        PinTargetKind::Link
    } else {
        PinTargetKind::File
    };
    let outer_kind = match (file.task_id, file.goal_id, file.knowledge_id) {
        (Some(_), None, None) => Some("task"),
        (None, Some(_), None) => Some("goal"),
        (None, None, Some(_)) => Some("knowledge"),
        _ => None,
    };
    Target {
        kind,
        id: file.id,
        outer: file
            .task_id
            .or(file.goal_id)
            .or(file.knowledge_id)
            .unwrap_or(file.id),
        outer_kind,
        version,
        name: file_display_name(file),
    }
}

fn live_version(row: &space_agent_file_version::Model) -> bool {
    row.completed_at.is_some() && row.refused_at.is_none() && row.erased_at.is_none()
}

fn scope(kind: ScopeKind, id: Uuid) -> Scope {
    Scope { kind, id }
}

fn file_target_scopes(target: &Target) -> impl Iterator<Item = Scope> {
    [
        Some(scope(ScopeKind::Record, target.outer)),
        Some(scope(ScopeKind::File, target.id)),
        target.version.map(|id| scope(ScopeKind::Version, id)),
    ]
    .into_iter()
    .flatten()
}

fn record_identifier(input: &str) -> String {
    if is_uuid(input) {
        input.to_owned()
    } else {
        input.to_ascii_uppercase()
    }
}

fn is_uuid(input: &str) -> bool {
    matches!(Reference::parse(input), Reference::Id(_))
}

fn address_version(query: &str, mut version: Option<i64>) -> Result<Option<i64>, PinError> {
    for (_, value) in form_urlencoded::parse(query.as_bytes()).filter(|(key, _)| key == "v") {
        let number = value
            .parse::<i64>()
            .ok()
            .filter(|number| *number > 0)
            .ok_or(PinError::InvalidVersion)?;
        if version.is_some_and(|version| version != number) {
            return Err(PinError::InvalidVersion);
        }
        version = Some(number);
    }
    Ok(version)
}

fn invalid_address() -> PinError {
    PinError::InvalidTarget(message!(
        messages,
        "core-validation-failed-pin-target-address"
    ))
}

fn decode_address_value(value: &str) -> Option<String> {
    let mut parts = value.split('%');
    let mut decoded = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let hex = part.get(..2)?;
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        decoded.push(u8::from_str_radix(hex, 16).ok()?);
        decoded.extend_from_slice(part.get(2..)?.as_bytes());
    }
    if decoded.is_empty() || decoded.contains(&0) {
        return None;
    }
    String::from_utf8(decoded).ok()
}
