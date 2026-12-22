use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use uuid::Uuid;

use super::super::key::{KeyKind, format_key};
use super::super::people::people_names;
use super::super::person_request_list::{
    PersonRequestListItem, RequestProjectionMode, project_requests_at,
};
use super::super::space_access::read_operation_allowed;
use super::super::stored::require_stored_id;
use super::super::task_list::summaries;
use super::super::tasks::readable_task;
use super::changes::{Changes, reset};
use super::{
    Chapter, OutlineOrder, OutlineRead, PersonRequest, Position, TaskError,
    TaskOutlineContent as Content, TaskOutlineHeader, TaskSummary, can_read_live_task, wire_time,
};
use crate::entity::space_person_request;
use crate::repository::{RESULT_BATCH, TaskRepository, TaskSnapshot};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, CallerError, PersonRequestStatus,
    RequestAudience, TargetKind, TaskState, TaskWaitingRequest, encode_task_id,
};

mod work;

pub(super) type Records = BTreeMap<Position, Content>;

struct ChapterRecords<'a> {
    chapters: &'a [Chapter],
    selected: Option<i64>,
    affected: Option<&'a BTreeSet<i64>>,
    changes: Option<&'a Changes>,
    records: Records,
}

impl ChapterRecords<'_> {
    fn contains(&self, at: i64) -> bool {
        self.accepts(OutlineRead::chapter_at(self.chapters, at))
    }

    fn accepts(&self, chapter: i64) -> bool {
        self.selected.is_none_or(|selected| selected == chapter)
            && self
                .affected
                .is_none_or(|affected| affected.contains(&chapter))
    }

    fn shelves(&self) -> bool {
        self.selected.is_none() && self.affected.is_none()
    }

    fn request_changed(&self, id: Uuid) -> bool {
        self.changes
            .is_some_and(|delta| delta.requests.contains(&id))
    }

    fn push(&mut self, kind: OutlineOrder, at: i64, id: Uuid, content: Content) {
        let chapter = OutlineRead::chapter_at(self.chapters, at);
        if self.accepts(chapter) {
            self.records.insert((chapter, kind as u8, at, id), content);
        }
    }
}

impl OutlineRead<'_> {
    pub(super) async fn records(
        &self,
        chapters: &[Chapter],
        affected: Option<&BTreeSet<i64>>,
        changes: Option<&Changes>,
    ) -> Result<(Option<TaskOutlineHeader>, Records), TaskError> {
        let mut records = ChapterRecords {
            chapters,
            selected: self.chapter,
            affected,
            changes,
            records: Records::new(),
        };
        let latest = chapters.last().map(|chapter| chapter.heading.number);
        let db_now = super::super::live_database_now(self.handle.transaction()).await?;
        let mut audience = None;
        let needs_records =
            latest.is_some() && affected.is_none_or(|chapters| !chapters.is_empty());
        if latest.is_some() && self.space_allows("get_request").await? {
            let result = self
                .state
                .request_audience(self.handle.transaction(), self.caller)
                .await;
            audience = Some(result.map_err(|error| {
                error
                    .downcast::<CallerError>()
                    .map_or_else(TaskError::Internal, TaskError::Caller)
            })?);
        }
        let (summary, children) = self.task_summaries(&mut records, db_now, audience).await?;
        let mut header = TaskOutlineHeader {
            summary,
            started_at: self.task.started_at.map(wire_time),
            ended_at: self.task.ended_at.map(wire_time),
            latest_chapter: latest,
            files: Vec::new(),
            draft: None,
            waits: Vec::new(),
            proposals: Vec::new(),
            children,
            request_links: Vec::new(),
        };
        if needs_records && let Some(audience) = audience {
            self.request_records(&mut records, &mut header, db_now, audience)
                .await?;
        }
        if needs_records {
            self.work_records(&mut records, &mut header).await?;
        }
        Ok((self.chapter.is_none().then_some(header), records.records))
    }

    async fn task_summaries(
        &self,
        records: &mut ChapterRecords<'_>,
        db_now: DateTime<Utc>,
        audience: Option<RequestAudience>,
    ) -> Result<(TaskSummary, Vec<TaskSummary>), TaskError> {
        let tx = self.handle.transaction();
        let timers = &self.state.settings().task_timers;
        let mut ids = self.visible_children(records).await?;
        ids.push(self.task.id);
        let snapshot = TaskSnapshot::for_tasks(tx, &ids, db_now, timers.claim_lease).await?;
        let mut tasks = TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build()
            .by_ids(&ids)
            .await?;
        tasks.sort_unstable_by_key(|row| (wire_time(row.created_at), row.id));
        let keys = tasks
            .iter()
            .map(|row| (row.id, wire_time(row.created_at)))
            .collect::<Vec<_>>();
        let now = self.state.now_millis()?;
        let summaries = summaries(self.handle, self.caller, tasks, (now, db_now, timers)).await?;
        let visible = self.visible_summary_requests(&summaries, audience).await?;
        let can_show_request = |request: &TaskWaitingRequest| {
            require_stored_id(&request.id).is_ok_and(|id| visible.contains(&Target::Request(id)))
        };
        let mut summary = None;
        let mut children = Vec::new();
        for ((id, created), mut task) in keys.into_iter().zip(summaries) {
            task.review_request = task.review_request.filter(can_show_request);
            if id == self.task.id {
                if let Some(parent) = &task.parent
                    && !self.parent_visible(parent.task_id.expose()).await?
                {
                    task.parent = None;
                }
                task.waiting_request = None;
                summary = Some(task);
                continue;
            }
            task.waiting_request = task.waiting_request.filter(can_show_request);
            if matches!(task.state, TaskState::Waiting | TaskState::Failed) {
                children.push(task.clone());
            }
            records.push(
                OutlineOrder::Child,
                created,
                id,
                Content::Child(Box::new(task)),
            );
        }
        Ok((summary.ok_or(TaskError::NotFound)?, children))
    }

    async fn parent_visible(&self, parent: &str) -> Result<bool, TaskError> {
        match readable_task(self.handle, self.caller, parent).await {
            Ok(parent) => can_read_live_task(self.state, self.handle, self.caller, &parent).await,
            Err(error) if matches!(error.code(), "task.not_found" | "space.not_found") => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn space_allows(&self, operation: &'static str) -> Result<bool, TaskError> {
        Ok(read_operation_allowed(
            self.handle.transaction(),
            self.state,
            self.caller,
            CallTarget::Space(&self.task.space_id.to_string()),
            operation,
        )
        .await?)
    }

    async fn visible_children(&self, records: &ChapterRecords<'_>) -> Result<Vec<Uuid>, TaskError> {
        if records.chapters.is_empty() {
            return Ok(Vec::new());
        }
        let targets = self
            .repo()
            .children()
            .await?
            .into_iter()
            .filter(|(_, _, at)| records.contains(wire_time(*at)))
            .map(|(id, public, _)| Target::Task(id, public));
        let visible = self.visible(targets).await?;
        Ok(visible.into_iter().map(Target::id).collect())
    }

    async fn visible_summary_requests(
        &self,
        tasks: &[TaskSummary],
        audience: Option<RequestAudience>,
    ) -> Result<BTreeSet<Target>, TaskError> {
        if audience != Some(RequestAudience::Direct) {
            return Ok(BTreeSet::new());
        }
        let targets = tasks
            .iter()
            .flat_map(|task| task.waiting_request.iter().chain(&task.review_request))
            .map(|request| require_stored_id(&request.id).map(Target::Request))
            .collect::<Result<Vec<_>, _>>()?;
        self.visible(targets).await
    }

    async fn visible(
        &self,
        targets: impl IntoIterator<Item = Target>,
    ) -> Result<BTreeSet<Target>, TaskError> {
        self.policy_allowed(self.unerased(targets).await?).await
    }

    async fn unerased(
        &self,
        targets: impl IntoIterator<Item = Target>,
    ) -> Result<BTreeSet<Target>, TaskError> {
        let tx = self.handle.transaction();
        let mut targets: BTreeSet<_> = targets.into_iter().collect();
        let scopes = targets
            .iter()
            .map(|target| Scope {
                kind: ScopeKind::Record,
                id: target.id(),
            })
            .collect::<Vec<_>>();
        let erased: BTreeSet<_> = covering_tombstones(tx, &scopes)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .filter(|row| row.cause != ErasureCause::Removal)
            .map(|row| row.scope.id)
            .collect();
        targets.retain(|target| !erased.contains(&target.id()));
        Ok(targets)
    }

    async fn policy_allowed(
        &self,
        targets: BTreeSet<Target>,
    ) -> Result<BTreeSet<Target>, TaskError> {
        let tx = self.handle.transaction();
        let targets = targets.into_iter().collect::<Vec<_>>();
        let mut allowed = BTreeSet::new();
        for batch in targets.chunks(RESULT_BATCH) {
            let keys = batch.iter().map(|target| target.call()).collect::<Vec<_>>();
            let calls = keys
                .iter()
                .map(|(kind, id, operation)| CallContext {
                    caller: self.caller,
                    operation: CallOperation::Read(operation),
                    target: CallTarget::Object(*kind, id),
                    space: None,
                    person_add: None,
                    new_agent: false,
                })
                .collect::<Vec<_>>();
            let decisions = self.state.allow_caller_policy_batch(tx, &calls).await?;
            allowed.extend(batch.iter().copied().zip(decisions).filter_map(
                |(target, decision)| matches!(decision, Allowance::Allowed).then_some(target),
            ));
        }
        Ok(allowed)
    }

    async fn request_records(
        &self,
        records: &mut ChapterRecords<'_>,
        header: &mut TaskOutlineHeader,
        now: DateTime<Utc>,
        audience: RequestAudience,
    ) -> Result<(), TaskError> {
        let (rows, visible) = self.outline_requests(records, audience).await?;
        let items = project_requests_at(
            (self.handle, self.state),
            &self.caller.tenant_id,
            Some(self.caller),
            &rows,
            (RequestProjectionMode::Full, now),
        )
        .await
        .map_err(anyhow::Error::from)?;
        let links = items
            .iter()
            .map(linked_targets)
            .collect::<Result<Vec<_>, _>>()?;
        let live = self.unerased(links.iter().flatten().copied()).await?;
        let allowed = if !live.is_empty() && self.space_allows("get_knowledge").await? {
            self.policy_allowed(live.clone()).await?
        } else {
            BTreeSet::new()
        };
        let ids = rows
            .iter()
            .filter_map(|row| row.decided_by.map(|id| id.to_string()))
            .collect::<Vec<_>>();
        let deciders =
            people_names(self.handle.transaction(), &self.caller.tenant_id, &ids).await?;
        for ((row, details), targets) in rows.into_iter().zip(items).zip(links) {
            if targets.iter().any(|target| !live.contains(target)) {
                continue;
            }
            if !visible.contains(&Target::Request(row.id))
                || targets.iter().any(|target| !allowed.contains(target))
            {
                if records.request_changed(row.id) {
                    return Err(reset());
                }
                continue;
            }
            let resolution = details.resolution.as_ref();
            let decided_by = row
                .decided_by
                .and_then(|id| deciders.get(&id.to_string()).cloned());
            let request = PersonRequest {
                decided_by: resolution.map(|r| r.by.name.clone()).or(decided_by),
                decided_at: resolution
                    .map(|r| r.resolved_at.0.timestamp_millis())
                    .or(row.decided_at.map(wire_time)),
                from_task_id: Some(encode_task_id(self.task.random_id).into()),
                from_task_key: Some(format_key(KeyKind::Task, self.task.number)),
                details: Box::new(details),
            };
            add_request(records, header, row.id, request, audience);
        }
        Ok(())
    }

    async fn outline_requests(
        &self,
        records: &ChapterRecords<'_>,
        audience: RequestAudience,
    ) -> Result<(Vec<space_person_request::Model>, BTreeSet<Target>), TaskError> {
        let mut rows = self.repo().requests().await?;
        let in_chapter = |at| records.contains(wire_time(at));
        rows.retain(|row| {
            (audience != RequestAudience::SharedChannel || row.number.is_some())
                && (row.status == "pending"
                    || in_chapter(row.created_at)
                    || row.decided_at.is_some_and(in_chapter))
        });
        let live = self
            .unerased(rows.iter().map(|row| Target::Request(row.id)))
            .await?;
        let visible = self.policy_allowed(live.clone()).await?;
        // A changed request can require a reset only if its linked records would be visible absent policy.
        rows.retain(|row| {
            let target = Target::Request(row.id);
            visible.contains(&target) || (records.request_changed(row.id) && live.contains(&target))
        });
        Ok((rows, visible))
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Target {
    Entry(Uuid),
    File(Uuid),
    Proposal(Uuid),
    Request(Uuid),
    Task(Uuid, Uuid),
}

impl Target {
    fn id(self) -> Uuid {
        match self {
            Self::Entry(id)
            | Self::File(id)
            | Self::Proposal(id)
            | Self::Request(id)
            | Self::Task(id, _) => id,
        }
    }

    fn call(self) -> (TargetKind, String, &'static str) {
        match self {
            Self::Entry(id) => (TargetKind::KnowledgeEntry, id.to_string(), "get_knowledge"),
            Self::File(id) => (TargetKind::File, id.to_string(), "get_file"),
            Self::Proposal(id) => (TargetKind::KnowledgeProposal, id.to_string(), "get_request"),
            Self::Request(id) => (TargetKind::Request, id.to_string(), "get_request"),
            Self::Task(_, public) => (TargetKind::Task, encode_task_id(public), "get_task"),
        }
    }
}

fn linked_targets(details: &PersonRequestListItem) -> Result<Vec<Target>, TaskError> {
    let mut targets = Vec::new();
    for proposal in &details.proposals {
        targets.push(Target::Proposal(require_stored_id(&proposal.id)?));
        targets.push(Target::Entry(require_stored_id(&proposal.target.id)?));
        if let Some(duplicate) = &proposal.decline_duplicate_of {
            targets.push(Target::Entry(require_stored_id(&duplicate.id)?));
        }
    }
    Ok(targets)
}

fn add_request(
    records: &mut ChapterRecords<'_>,
    header: &mut TaskOutlineHeader,
    id: Uuid,
    mut request: PersonRequest,
    audience: RequestAudience,
) {
    let at = request.details.created_at;
    let pending = request.details.status == PersonRequestStatus::Pending;
    let pending_proposal = pending && request.details.kind == "proposal";
    let shelf = pending && records.shelves();
    if audience == RequestAudience::SharedChannel {
        if let Some(key) = request.details.key {
            if shelf {
                header.request_links.push(key.clone());
            }
            if !pending_proposal {
                records.push(OutlineOrder::Request, at, id, Content::RequestLink(key));
            }
        }
        return;
    }
    if pending_proposal {
        if shelf {
            header.proposals.push(request);
        }
        return;
    }
    if shelf {
        header.waits.push(request.clone());
    }
    if let Some(answer_at) = request.decided_at {
        records.push(
            OutlineOrder::Outcome,
            answer_at,
            id,
            Content::Outcome(Box::new(request.clone())),
        );
    }
    request.details.resolution = None;
    request.decided_at = None;
    request.decided_by = None;
    records.push(
        OutlineOrder::Request,
        at,
        id,
        Content::Request(Box::new(request)),
    );
}
