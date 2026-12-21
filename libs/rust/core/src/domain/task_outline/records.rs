use std::collections::BTreeMap;
use std::iter::empty;

use chrono::{DateTime, Utc};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use uuid::Uuid;

use super::super::key::{KeyKind, format_key};
use super::super::person_request_list::{
    PersonRequestListItem, RequestProjectionMode, project_requests_at,
};
use super::super::space_access::read_operation_allowed;
use super::super::task_leases::task_episodes;
use super::super::tasks::{named_task, names_for, parents_for, readable_task};
use super::{
    Chapter, OutlineRead, PersonRequest, Position, TaskError, TaskOutlineContent as Content,
    TaskOutlineHeader, TaskSummary, can_read_live_task, wire_time,
};
use crate::entity::space_person_request;
use crate::repository::{TaskRepository, TaskSnapshot};
use crate::{
    CallTarget, PersonRequestStatus, RequestAudience, TargetKind, TaskState, encode_task_id,
};

pub(super) enum Record {
    Checkpoint,
    Content(Content),
}

pub(super) type Records = BTreeMap<Position, Record>;

struct ChapterRecords<'a> {
    chapters: &'a [Chapter],
    selected: Option<i64>,
    records: Records,
}

impl ChapterRecords<'_> {
    fn contains(&self, at: i64) -> bool {
        self.selected
            .is_none_or(|selected| selected == OutlineRead::chapter_at(self.chapters, at))
    }

    fn push(&mut self, kind: u8, at: i64, id: Uuid, content: Content) {
        let chapter = OutlineRead::chapter_at(self.chapters, at);
        if self.selected.is_none_or(|selected| selected == chapter) {
            self.records
                .insert((chapter, kind, at, id), Record::Content(content));
        }
    }
}

impl OutlineRead<'_> {
    pub(super) async fn records(
        &self,
        chapters: &[Chapter],
    ) -> Result<(Option<TaskOutlineHeader>, Records), TaskError> {
        let mut records = ChapterRecords {
            chapters,
            selected: self.chapter,
            records: Records::new(),
        };
        let latest = chapters.last().map(|chapter| chapter.heading.number);
        let db_now = super::super::live_database_now(self.handle.transaction()).await?;
        let (summary, children) = self.task_summaries(&mut records, db_now).await?;
        let mut header = self.chapter.is_none().then_some(TaskOutlineHeader {
            summary,
            started_at: self.task.started_at.map(wire_time),
            ended_at: self.task.ended_at.map(wire_time),
            latest_chapter: latest,
            waits: Vec::new(),
            children,
            request_links: Vec::new(),
        });
        if latest.is_some() {
            if let Some(chapter) = self.chapter
                && let Some(row) = chapters
                    .iter()
                    .find(|c| c.heading.number == chapter && chapter > 1)
            {
                records
                    .records
                    .insert((chapter, 1, row.heading.at, row.id), Record::Checkpoint);
            }
            self.request_records(&mut records, header.as_mut(), db_now)
                .await?;
        }
        Ok((header, records.records))
    }

    async fn task_summaries(
        &self,
        records: &mut ChapterRecords<'_>,
        db_now: DateTime<Utc>,
    ) -> Result<(TaskSummary, Vec<TaskSummary>), TaskError> {
        let tx = self.handle.transaction();
        let timers = &self.state.settings().task_timers;
        let mut ids = if records.chapters.is_empty() {
            Vec::new()
        } else {
            self.repo().children().await?
        };
        ids.push(self.task.id);
        let snapshot = TaskSnapshot::for_tasks(tx, &ids, db_now, timers.claim_lease).await?;
        let tasks = TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build()
            .by_ids(&ids)
            .await?;
        let names = names_for(&self.caller.tenant_id, self.handle, &tasks, empty()).await?;
        let parents = parents_for(self.handle, &tasks).await?;
        let episodes = task_episodes(tx, &tasks).await?;
        let empty = Default::default();
        let now = self.state.now_millis()?;
        let mut summary = None;
        let mut children = Vec::new();
        for row in tasks {
            let (id, created) = (row.id, wire_time(row.created_at));
            if id != self.task.id
                && !can_read_live_task(self.state, self.handle, self.caller, &row).await?
            {
                continue;
            }
            let pause = episodes.get(&row.space_id).unwrap_or(&empty);
            let mut task = named_task(row, &names, (now, pause, timers), true, &parents)?;
            if id == self.task.id
                && let Some(parent) = &task.parent
                && !self.parent_visible(parent.task_id.expose()).await?
            {
                task.parent = None;
            }
            let task = TaskSummary::from(task);
            if id == self.task.id {
                summary = Some(task);
            } else {
                if matches!(task.state, TaskState::Waiting | TaskState::Failed) {
                    children.push(task.clone());
                }
                records.push(3, created, id, Content::Child(Box::new(task)));
            }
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

    async fn record_visible(
        &self,
        kind: TargetKind,
        id: &str,
        operation: &'static str,
    ) -> Result<bool, TaskError> {
        let tx = self.handle.transaction();
        let id_value = Uuid::parse_str(id).map_err(anyhow::Error::from)?;
        let scope = Scope {
            kind: ScopeKind::Record,
            id: id_value,
        };
        Ok(read_operation_allowed(
            tx,
            self.state,
            self.caller,
            CallTarget::Object(kind, id),
            operation,
        )
        .await?
            && covering_tombstones(tx, &[scope])
                .await
                .map_err(anyhow::Error::from)?
                .iter()
                .all(|row| row.cause == ErasureCause::Removal))
    }

    async fn linked_records_visible(
        &self,
        details: &PersonRequestListItem,
    ) -> Result<bool, TaskError> {
        for proposal in &details.proposals {
            if !self
                .record_visible(TargetKind::KnowledgeProposal, &proposal.id, "get_request")
                .await?
                || !self
                    .record_visible(
                        TargetKind::KnowledgeEntry,
                        &proposal.target.id,
                        "get_knowledge",
                    )
                    .await?
            {
                return Ok(false);
            }
            if let Some(duplicate) = &proposal.decline_duplicate_of
                && !self
                    .record_visible(TargetKind::KnowledgeEntry, &duplicate.id, "get_knowledge")
                    .await?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn request_records(
        &self,
        records: &mut ChapterRecords<'_>,
        mut header: Option<&mut TaskOutlineHeader>,
        now: DateTime<Utc>,
    ) -> Result<(), TaskError> {
        let tx = self.handle.transaction();
        let space = self.task.space_id.to_string();
        if !read_operation_allowed(
            tx,
            self.state,
            self.caller,
            CallTarget::Space(&space),
            "get_request",
        )
        .await?
        {
            return Ok(());
        }
        let shared =
            self.state.request_audience(tx, self.caller).await? == RequestAudience::SharedChannel;
        let mut rows = Vec::new();
        for row in self.repo().requests().await? {
            let in_chapter = records.contains(wire_time(row.created_at))
                || row
                    .decided_at
                    .is_some_and(|at| records.contains(wire_time(at)));
            if in_chapter
                && self
                    .record_visible(TargetKind::Request, &row.id.to_string(), "get_request")
                    .await?
            {
                rows.push(row);
            }
        }
        let items = project_requests_at(
            (self.handle, self.state),
            &self.caller.tenant_id,
            Some(self.caller),
            &rows,
            (RequestProjectionMode::Full, now),
        )
        .await
        .map_err(anyhow::Error::from)?;
        for (row, details) in rows.into_iter().zip(items) {
            if self.linked_records_visible(&details).await? {
                self.add_request(records, header.as_deref_mut(), (row, details), shared);
            }
        }
        Ok(())
    }

    fn add_request(
        &self,
        records: &mut ChapterRecords<'_>,
        header: Option<&mut TaskOutlineHeader>,
        (row, details): (space_person_request::Model, PersonRequestListItem),
        shared: bool,
    ) {
        let at = wire_time(row.created_at);
        let pending = details.status == PersonRequestStatus::Pending;
        if shared {
            if let Some(key) = details.key {
                if pending && let Some(header) = header {
                    header.request_links.push(key.clone());
                }
                records.push(2, at, row.id, Content::RequestLink(key));
            }
            return;
        }
        let mut request = PersonRequest {
            decided_by: details
                .resolution
                .as_ref()
                .map(|resolution| resolution.by.name.clone()),
            decided_at: row.decided_at.map(wire_time),
            from_task_id: Some(encode_task_id(self.task.random_id).into()),
            from_task_key: Some(format_key(KeyKind::Task, self.task.number)),
            details: Box::new(details),
        };
        if pending && let Some(header) = header {
            header.waits.push(request.clone());
        }
        if let Some(answer_at) = request.decided_at.take() {
            let answer = PersonRequest {
                decided_at: Some(answer_at),
                ..request.clone()
            };
            records.push(4, answer_at, row.id, Content::Outcome(Box::new(answer)));
        }
        request.details.resolution = None;
        request.decided_by = None;
        records.push(2, at, row.id, Content::Request(Box::new(request)));
    }
}
