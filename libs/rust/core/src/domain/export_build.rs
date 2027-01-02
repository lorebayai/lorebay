use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{self, Write as IoWrite};
use std::iter::once;
use std::mem::{replace, take};
use std::panic::AssertUnwindSafe;
use std::pin::pin;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bytes::Bytes;
use chrono::{DateTime, Datelike, Timelike, Utc};
use futures_util::stream::{self, FuturesUnordered};
use futures_util::{FutureExt, StreamExt, TryStreamExt, future::BoxFuture};
use lorebay_http::ApiTime;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode};
use lorebay_messages::{Value as MsgValue, message};
use lorebay_storage::{
    ByteStream, Location, ObjectHeader, ObjectKind, PART_LEN, Part, PartBounds, PurgeClass,
    ScopeChain, ScopeKey, ScopeKind, StorageError, Upload, covering_tombstones,
    lock_scope_for_publish, matching_tombstone_up_to, non_removal_tombstones, queue_erased_bytes,
    record_bytes, seal_part, sealed_len, take_bytes,
};
use lorebay_types::shown_characters;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select, Set,
    sea_query::{Expr, SelectStatement},
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::select;
use tokio::time::{MissedTickBehavior, interval};
use typed_builder::TypedBuilder;
use uuid::Uuid;
use zip::write::{SimpleFileOptions, StreamWriter};
use zip::{CompressionMethod, DateTime as ZipDateTime, ZipWriter};

use super::ApprovalValue;
use super::agent_file_stores::{content_bytes, version_location, version_scopes};
use super::agent_names::former_person_name;
use super::control_knowledge::{erase_entry_prompt, erase_target};
use super::export_comments::{ExportCommentTarget, read_record_comments};
use super::export_goals::GoalExportBatch;
use super::export_revocation::revoke;
use super::export_storage::{lapse_exports, location};
use super::export_tasks::{ExportTask, read_tasks};
use super::exports::{KEPT_PAST_EXPIRY, export_scopes, tenant_scope};
use super::key::{KeyKind, format_key};
use super::knowledge_hash::resolved_proposal_title;
use super::knowledge_provenance::{KnowledgeProvenance, ProvenanceSource, read_export_provenance};
use super::metrics::workflow_metrics;
use super::people::people_with_former;
use super::person_request_list::{
    RequestAgentNames, TakenBackRequestDecision, computed_requests, duplicate_entries,
    expired_voids, format_decline_reason, knowledge_decision_outcome, project_picks, relay_voider,
    reopen_voided_proposals, request_agents, request_reason, taken_back_decisions,
};
use super::person_requests::{person_is_party, withhold_change_words};
use super::request_decide::{database_now, decision_label, decision_outcome, live_database_now};
use super::space_hold::EffectivePick;
use super::stored_reason::{
    DecodedText, HostWordsColumn, decode_approval_value_item, decode_option_item,
    decode_request_prompt,
};
use super::task_result_sections::DecisionItem;
use super::task_review::TaskReviewState;
use super::task_verdicts::decline_category;
use super::task_verified::VerifiedItemState;
use crate::entity::{
    event, export, space, space_agent_file as file, space_agent_file_version as version,
    space_goal, space_knowledge as knowledge, space_knowledge_proposal as proposal,
    space_knowledge_version as knowledge_version, space_person_request as request,
    space_request_hold as request_hold, space_request_relay as request_relay, space_task as task,
};
use crate::operation::object_refs;
use crate::repository::non_capture_file_condition;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, ExportContent, ExportRepository,
    GoalRepository, KnowledgeProposalRepository, KnowledgeVersionRepository,
    RequestRelayRepository, TaskRepository, TaskVerdictRepository, TenantRepository,
    contents_match, current_identity_query, grouped_space_counts, live_versions,
};
use crate::{
    Actor, ActorChannel, AgentFileError, COMMENTS_SURFACE, CommentRecordKind, DeclineReason,
    EXPORT_CREATED, EXPORT_READY, FileStreams, LibraryState, OperationHandle, ParentTask,
    PersonRequestPerson, Refs, ResultDeliverable, Task, TaskDeclineReason, TaskFailure,
    TaskResultVersion, TaskState, TenantError, Write, WriteOperation, display_name_or_derived,
    lock_tenant_for_write, messages, require_live_tenant,
};

const BUILD_EXPORTS_LEASE: LeaseKey = LeaseKey::new(17);

/// Builds export ZIPs and schedules expired bytes for deletion.
pub struct BuildExportsJob;

impl Job for BuildExportsJob {
    fn key(&self) -> &str {
        "core.build_exports"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(BUILD_EXPORTS_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let state = context
                .parts()
                .get::<LibraryState>()
                .context("Core state is missing")?;
            let streams = context
                .parts()
                .get::<FileStreams>()
                .context("File streams are missing")?;
            Schedule {
                context,
                state: &state,
                streams: &streams,
                builds: FuturesUnordered::new(),
                building: HashSet::new(),
                attempted: HashMap::new(),
                next_expiry: Instant::now(),
            }
            .run()
            .await;
            Ok(())
        })
    }
}

/// An ended build's export and namespace.
type Built = (Uuid, Uuid);

// Builds are polled here, never spawned: dropping the job drops them before its lease is freed.
struct Schedule<'a> {
    context: &'a JobContext,
    state: &'a LibraryState,
    streams: &'a FileStreams,
    builds: FuturesUnordered<BoxFuture<'a, Built>>,
    building: HashSet<Uuid>,
    attempted: HashMap<Uuid, Instant>,
    next_expiry: Instant,
}

impl Schedule<'_> {
    async fn run(mut self) {
        let context = self.context;
        let mut ticks = interval(self.state.settings().core.paces.export_build);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            select! {
                biased;
                () = context.stopped() => break,
                Some(built) = self.builds.next() => self.free(built),
                _ = ticks.tick() => self.remove_expired().await,
            }
            self.fill().await;
        }
        while self.builds.next().await.is_some() {}
    }

    // A build parked in a transaction holds SQLite's only connection until it is polled again.
    async fn beside_builds<T>(&mut self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        loop {
            select! {
                output = &mut work => return output,
                Some(built) = self.builds.next() => self.free(built),
            }
        }
    }

    fn free(&mut self, (export_id, tenant_id): Built) {
        self.building.remove(&tenant_id);
        self.attempted.insert(export_id, Instant::now());
    }

    async fn remove_expired(&mut self) {
        if Instant::now() < self.next_expiry {
            return;
        }
        let (context, state) = (self.context, self.state);
        let removal = context.step(state.run_write(async |write| lapse_exports(write).await));
        let delay = match self.beside_builds(removal).await {
            Ok(true) => Duration::ZERO,
            Ok(false) => context.clean_up_every(),
            Err(error) => {
                tracing::warn!(%error, "could not clean up expired exports");
                self.state.settings().core.paces.export_retry
            }
        };
        self.next_expiry = Instant::now() + delay;
    }

    async fn fill(&mut self) {
        while !self.context.is_stopping()
            && self.builds.len() < self.state.settings().core.exports_at_once.get()
        {
            let running = self.builds.len();
            match self.next_waiting().await {
                Some(_) if self.context.is_stopping() => return,
                Some(row) => {
                    self.building.insert(row.tenant_id);
                    let build = build(self.context, self.state, self.streams, row);
                    self.builds.push(build.boxed());
                }
                // A build that ended during the read may have let its namespace's next export in.
                None if self.builds.len() == running => return,
                None => {}
            }
        }
    }

    async fn next_waiting(&mut self) -> Option<export::Model> {
        self.attempted
            .retain(|_, at| at.elapsed() < self.state.settings().core.paces.export_retry);
        let skipped = self.attempted.keys().copied().collect();
        let busy = self.building.iter().copied().collect();
        let (context, state) = (self.context, self.state);
        let read = context.step(state.run_server_read(async |handle| {
            let tx = handle.transaction();
            let now = database_now(tx).await?;
            let repo = ExportRepository::builder().connection(tx).build();
            Ok::<_, anyhow::Error>(repo.next(now, skipped, busy).await?)
        }));
        self.beside_builds(read).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not find the next export");
            None
        })
    }
}

enum BuildEnd {
    Built,
    Skipped,
}

impl BuildEnd {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Built => "ok",
            Self::Skipped => "skipped",
        }
    }
}

// A failure or panic ends this build alone.
async fn build(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    row: export::Model,
) -> Built {
    let started = Instant::now();
    let built = AssertUnwindSafe(build_export(context, state, streams, &row));
    let result = built.catch_unwind().await;
    let elapsed = started.elapsed();
    let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let outcome = match result {
        Ok(Ok(end)) => {
            let outcome = end.as_str();
            tracing::info!(
                export_id = %row.id,
                outcome,
                duration_ms,
                "export build finished"
            );
            outcome
        }
        Ok(Err(error)) => {
            tracing::warn!(export_id = %row.id, duration_ms, %error, "could not build export");
            "failed"
        }
        Err(_) => {
            tracing::error!(export_id = %row.id, duration_ms, "export build panicked");
            "panicked"
        }
    };
    workflow_metrics().export_build(outcome, elapsed);
    (row.id, row.tenant_id)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ExportPerson {
    pub id: Uuid,
    pub name: String,
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

pub(super) fn build_export_people(
    ids: impl IntoIterator<Item = Uuid>,
    people: &HashMap<String, (String, bool)>,
) -> Vec<ExportPerson> {
    let mut map = BTreeMap::<Uuid, ExportPerson>::new();
    for id in ids {
        if let Some((name, former)) = people.get(&id.to_string()) {
            map.entry(id).or_insert_with(|| {
                ExportPerson::builder()
                    .id(id)
                    .name(name.clone())
                    .former(*former)
                    .build()
            });
        }
    }
    map.into_values().collect()
}

pub(super) async fn load_export_people<C: ConnectionTrait>(
    tx: &C,
    tenant: &str,
    ids: Vec<Uuid>,
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let ids: Vec<Uuid> = ids
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let key_ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let loaded = people_with_former(tx, tenant, &key_ids).await?;
    Ok(ids
        .into_iter()
        .map(|id| {
            let key = id.to_string();
            let entry = loaded
                .get(&key)
                .cloned()
                .unwrap_or_else(|| ("a former member".to_owned(), true));
            (key, entry)
        })
        .collect())
}

struct ExportSpace {
    id: Uuid,
    title: String,
    slug: String,
    state: String,
    archived_at: Option<DateTime<Utc>>,
    archived_by: Option<Uuid>,
    archived_by_name: Option<String>,
    archived_by_former: bool,
}

struct Source {
    namespace: String,
    spaces: Vec<ExportSpace>,
    total: i64,
    /// Whom to mail once the export is ready.
    recipient: Option<Uuid>,
}

async fn build_export(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    row: &export::Model,
) -> Result<BuildEnd> {
    let source = context
        .step(state.run_server_read(async |handle| export_source(handle, row).await))
        .await?;
    let Some(source) = source else {
        return Ok(BuildEnd::Skipped);
    };
    let attempt = BuildAttempt {
        row,
        recipient: source.recipient,
        location: Location::new(
            &streams.root,
            &tenant_scope(row),
            ObjectKind::Exports,
            Uuid::now_v7(),
        )?,
        chain: ScopeChain::new(export_scopes(row))?,
    };
    let key = match context.step(streams.keys.for_write(&attempt.chain)).await {
        Ok(key) => key,
        Err(StorageError::ScopeErased(_)) => return Ok(BuildEnd::Skipped),
        Err(error) => return Err(error.into()),
    };
    let progress = Progress {
        done: 0,
        total: source.total,
        updated: Instant::now(),
    };
    if !context
        .step(state.run_write(async |write| reserve_upload(write, &attempt, progress.total).await))
        .await?
    {
        return Ok(BuildEnd::Skipped);
    }
    if !clear_attempt(context, state, &attempt).await? {
        return Ok(BuildEnd::Skipped);
    }
    if let Some(size) =
        write_archive(context, (state, streams), &attempt, key, (source, progress)).await?
    {
        return context
            .step(state.run_write(async |write| finish_export(write, &attempt, size).await))
            .await;
    }
    Ok(BuildEnd::Skipped)
}

async fn clear_attempt(
    context: &JobContext,
    state: &LibraryState,
    attempt: &BuildAttempt<'_>,
) -> Result<bool> {
    loop {
        match context
            .step(state.run_write(async |write| index_step(write, attempt, IndexStep::Clear).await))
            .await
        {
            Ok(true) => (),
            Ok(false) => return Ok(true),
            Err(error) if error.is::<BuildAbandoned>() => return Ok(false),
            Err(error) => return Err(error),
        }
    }
}

struct BuildAttempt<'a> {
    row: &'a export::Model,
    location: Location,
    chain: ScopeChain,
    recipient: Option<Uuid>,
}

impl BuildAttempt<'_> {
    async fn lock(
        &self,
        tx: &DatabaseTransaction,
        key: Option<&str>,
    ) -> Result<Option<export::Model>> {
        let repo = ExportRepository::builder().connection(tx).build();
        let Some(row) = repo.lock_attempt(self.row.id, key).await? else {
            return Ok(None);
        };
        match lock_scope_for_publish(tx, &self.chain).await {
            Err(StorageError::ScopeErased(_)) => return Ok(None),
            result => result?,
        }
        // Retention takes the same row lock before deleting children.
        Ok((row.retain_until > live_database_now(tx).await?).then_some(row))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("The export is no longer building")]
struct BuildAbandoned;

async fn write_archive(
    context: &JobContext,
    (state, streams): (&LibraryState, &FileStreams),
    attempt: &BuildAttempt<'_>,
    key: ScopeKey,
    (source, progress): (Source, Progress),
) -> Result<Option<u64>> {
    let mut archive = Archive::start(
        context,
        streams,
        &attempt.location,
        key,
        zip_time(attempt.row.started_at.with_timezone(&Utc)),
    )
    .await?;
    let upload = archive.parts.upload.clone();
    let result = async {
        populate(&mut archive, state, attempt, source, progress).await?;
        let building = context
            .step(state.run_server_read(async |handle| {
                let repo = ExportRepository::builder()
                    .connection(handle.transaction())
                    .build();
                Ok::<_, anyhow::Error>(
                    repo.by_id(attempt.row.tenant_id, attempt.row.id)
                        .await?
                        .is_some_and(|row| {
                            row.running_scope.is_some()
                                && row.storage_key.as_deref() == Some(attempt.location.as_str())
                        }),
                )
            }))
            .await?;
        anyhow::ensure!(building, BuildAbandoned);
        archive.complete().await
    }
    .await;
    match result {
        Ok(size) => Ok(Some(size)),
        Err(error) => {
            if let Err(cause) = context.step(streams.blobs.abort(&upload)).await {
                tracing::warn!(%cause, "could not abort export upload");
            }
            if error.is::<BuildAbandoned>() {
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

async fn reserve_upload(
    write: &mut Write<'_>,
    attempt: &BuildAttempt<'_>,
    total: i64,
) -> Result<bool> {
    write.begin_server_operation()?;
    let limit = write.state().settings().core.files.export_time_limit;
    let tx = write.transaction();
    let Some(row) = attempt.lock(tx, attempt.row.storage_key.as_deref()).await? else {
        write.finish_without_record();
        return Ok(false);
    };
    let repo = ExportRepository::builder().connection(tx).build();
    let now = live_database_now(tx).await?;
    if !repo
        .reserve(row.id, attempt.location.as_str(), total)
        .await?
    {
        revoke_blocked(write, &row, now.fixed_offset()).await?;
        return Ok(false);
    }
    if let Some(previous) = row.storage_key.as_deref() {
        queue_erased_bytes(
            tx,
            &[location(previous)?],
            PurgeClass::Hour,
            now.fixed_offset(),
        )
        .await?;
    }
    record_bytes(
        tx,
        &attempt.location,
        PurgeClass::Hour,
        (now + limit).into(),
    )
    .await?;
    record(write, attempt.row);
    Ok(true)
}

enum IndexStep<'a> {
    Add(&'a [ExportContent]),
    Clear,
}

async fn index_step(
    write: &mut Write<'_>,
    attempt: &BuildAttempt<'_>,
    step: IndexStep<'_>,
) -> Result<bool> {
    write.begin_server_operation()?;
    let index_batch = write.state().settings().core.export_index_batch as u64;
    let tx = write.transaction();
    let row = attempt
        .lock(tx, Some(attempt.location.as_str()))
        .await?
        .ok_or(BuildAbandoned)?;
    let repo = ExportRepository::builder().connection(tx).build();
    let more = match step {
        IndexStep::Add(scopes) => {
            repo.insert_contents(row.tenant_id, row.id, scopes).await?;
            false
        }
        IndexStep::Clear => repo.delete_contents_batch(&row, index_batch).await?,
    };
    record(write, &row);
    Ok(more)
}

async fn export_source(handle: OperationHandle<'_>, row: &export::Model) -> Result<Option<Source>> {
    let tx = handle.transaction();
    let tenant_id = row.tenant_id.to_string();
    match require_live_tenant(tx, &tenant_id).await {
        Ok(()) => (),
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    if !covering_tombstones(tx, &export_scopes(row))
        .await?
        .is_empty()
    {
        return Ok(None);
    }
    let tenant = TenantRepository::builder()
        .connection(tx)
        .build()
        .by_id(&tenant_id)
        .await?
        .context("Export namespace disappeared")?;
    let mut query = current_identity_query()
        .columns([
            space::Column::State,
            space::Column::ArchivedAt,
            space::Column::ArchivedBy,
        ])
        .filter(space::Column::TenantId.eq(row.tenant_id))
        .filter(exportable(
            ScopeKind::Space,
            Expr::col((space::Entity, space::Column::Id)),
        ));
    if let Some(id) = row.space_id {
        query = query.filter(space::Column::Id.eq(id));
    }
    let spaces = load_export_spaces(tx, &tenant_id, &query, row.space_id.is_some()).await?;
    let Some(spaces) = spaces else {
        return Ok(None);
    };
    let ids = query.select_only().column(space::Column::Id).into_query();
    let mut total = if spaces.is_empty() {
        0
    } else {
        count_entries(tx, row.tenant_id, ids).await?
    };
    if row.space_id.is_none() {
        total += namespace_requests(row.tenant_id).count(tx).await?;
    }
    Ok(Some(Source {
        namespace: tenant.slug,
        spaces,
        total: total.try_into()?,
        recipient: ready_recipient(tx, row).await?,
    }))
}

type RawExportSpace = (
    Uuid,
    String,
    String,
    String,
    Option<DateTimeWithTimeZone>,
    Option<Uuid>,
);

async fn load_export_spaces(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    query: &Select<space::Entity>,
    single: bool,
) -> Result<Option<Vec<ExportSpace>>> {
    let raw_spaces: Vec<RawExportSpace> = query.clone().into_tuple().all(tx).await?;
    if raw_spaces.is_empty() && single {
        return Ok(None);
    }
    let archiver_ids: Vec<Uuid> = raw_spaces.iter().filter_map(|row| row.5).collect();
    let archivers = load_export_people(tx, tenant_id, archiver_ids).await?;
    Ok(Some(
        raw_spaces
            .into_iter()
            .map(|(id, title, slug, state, archived_at, archived_by)| {
                let archiver = archived_by.and_then(|id| archivers.get(&id.to_string()));
                let archived_by_name = archiver.map(|(name, _)| name.clone());
                let archived_by_former = archiver.is_some_and(|(_, former)| *former);
                ExportSpace {
                    id,
                    title,
                    slug,
                    state,
                    archived_at: archived_at.map(|at| at.with_timezone(&Utc)),
                    archived_by,
                    archived_by_name,
                    archived_by_former,
                }
            })
            .collect(),
    ))
}

async fn count_entries(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    spaces: SelectStatement,
) -> Result<u64> {
    let knowledge = grouped_space_counts(
        tx,
        knowledge_rows().filter(knowledge::Column::SpaceId.in_subquery(spaces.clone())),
        knowledge::Column::SpaceId,
        knowledge::Column::Id,
    )
    .await?;
    let goals = grouped_space_counts(
        tx,
        goal_rows(tenant).filter(space_goal::Column::SpaceId.in_subquery(spaces.clone())),
        space_goal::Column::SpaceId,
        space_goal::Column::Id,
    )
    .await?;
    let tasks = grouped_space_counts(
        tx,
        task::Entity::find().filter(task::Column::SpaceId.in_subquery(spaces.clone())),
        task::Column::SpaceId,
        task::Column::Id,
    )
    .await?;
    let requests = grouped_space_counts(
        tx,
        request::Entity::find().filter(request::Column::SpaceId.in_subquery(spaces.clone())),
        request::Column::SpaceId,
        request::Column::Id,
    )
    .await?;
    let files = grouped_space_counts(
        tx,
        export_file_versions(tenant).filter(version::Column::SpaceId.in_subquery(spaces)),
        version::Column::SpaceId,
        version::Column::Id,
    )
    .await?;
    Ok([knowledge, goals, tasks, requests, files]
        .into_iter()
        .flat_map(HashMap::into_values)
        .sum())
}

async fn finish_export(
    write: &mut Write<'_>,
    attempt: &BuildAttempt<'_>,
    size: u64,
) -> Result<BuildEnd> {
    write.begin_server_operation()?;
    let ready_for = write.state().settings().core.files.export_ready_for;
    let tx = write.transaction();
    match lock_tenant_for_write(tx, &attempt.row.tenant_id.to_string()).await {
        Ok(()) => (),
        Err(TenantError::NotFound) => {
            write.finish_without_record();
            return Ok(BuildEnd::Skipped);
        }
        Err(error) => return Err(error.into()),
    }
    let Some(row) = attempt.lock(tx, Some(attempt.location.as_str())).await? else {
        write.finish_without_record();
        return Ok(BuildEnd::Skipped);
    };
    let now = live_database_now(tx).await?;
    let repo = ExportRepository::builder().connection(tx).build();
    let ready = export::ActiveModel {
        size: Set(Some(size.try_into()?)),
        ready_at: Set(Some(now.fixed_offset())),
        expires_at: Set(Some((now + ready_for).fixed_offset())),
        retain_until: Set((now + ready_for + KEPT_PAST_EXPIRY).fixed_offset()),
        running_scope: Set(None),
        progress_done: Set(None),
        progress_total: Set(None),
        ..Default::default()
    };
    if repo
        .finish(row.id, attempt.location.as_str(), ready, now)
        .await?
    {
        anyhow::ensure!(
            take_bytes(tx, &attempt.location).await?,
            "Export upload is no longer reserved"
        );
        record_ready(write, &row, attempt.recipient, now + ready_for);
        Ok(BuildEnd::Built)
    } else {
        revoke_blocked(write, &row, now.fixed_offset()).await?;
        Ok(BuildEnd::Skipped)
    }
}

async fn revoke_blocked(
    write: &mut Write<'_>,
    row: &export::Model,
    now: DateTimeWithTimeZone,
) -> Result<()> {
    let tombstone = matching_tombstone_up_to(
        write.transaction(),
        row.tenant_id,
        row.revocation_since,
        None,
        |tombstone| {
            contents_match(
                Expr::val(row.id),
                Expr::val(row.record_erasure_since),
                &tombstone,
            )
        },
    )
    .await?;
    if let Some(tombstone) = tombstone {
        revoke(write, row.tenant_id, from_ref(row), &tombstone, now).await?;
    } else {
        write.finish_without_record();
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Progress {
    done: i64,
    total: i64,
    updated: Instant,
}

fn record(write: &mut Write<'_>, row: &export::Model) {
    write.record(
        WriteOperation::AddExportContents,
        &row.tenant_id.to_string(),
        vec![object_refs("export", row.id, row.space_id)],
    );
}

fn record_ready(
    write: &mut Write<'_>,
    row: &export::Model,
    recipient: Option<Uuid>,
    expires_at: DateTime<Utc>,
) {
    write.record_kind_metadata(
        WriteOperation::AddExportContents,
        EXPORT_READY,
        &row.tenant_id.to_string(),
        (
            vec![object_refs("export", row.id, row.space_id)],
            BTreeMap::from([
                ("expires_at".into(), json!(expires_at)),
                ("recipients".into(), json!(recipient.as_slice())),
            ]),
        ),
    );
}

/// The starter, unless the CLI started the export: only its `export.created` event says.
async fn ready_recipient(tx: &DatabaseTransaction, row: &export::Model) -> Result<Option<Uuid>> {
    let events = event::Entity::find()
        .filter(event::Column::OccurredAt.eq(row.started_at))
        .filter(event::Column::TenantId.eq(row.tenant_id))
        .filter(event::Column::Kind.eq(EXPORT_CREATED.name))
        .all(tx)
        .await?;
    for event in events {
        let refs: Refs = serde_json::from_value(event.refs)?;
        if refs.record.is_some_and(|record| record.id == row.id) {
            let actor: Option<Actor> = event.actor.map(serde_json::from_value).transpose()?;
            let from_cli = actor.is_some_and(|actor| actor.channel == ActorChannel::Cli);
            return Ok((!from_cli).then_some(row.started_by));
        }
    }
    tracing::warn!(export_id = %row.id, "no export.created event, so no email is sent");
    Ok(None)
}

#[derive(Default, Clone)]
struct PartSink(Arc<Mutex<Vec<u8>>>);

impl IoWrite for PartSink {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("Export buffer lock failed"))?
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl PartSink {
    fn take(&self, last: bool) -> Result<Option<Vec<u8>>> {
        let mut bytes = self
            .0
            .lock()
            .map_err(|_| io::Error::other("Export buffer lock failed"))?;
        if last {
            return Ok(Some(take(&mut *bytes)));
        }
        if bytes.len() <= PART_LEN {
            return Ok(None);
        }
        let tail = bytes.split_off(PART_LEN);
        Ok(Some(replace(&mut *bytes, tail)))
    }

    fn full(&self) -> Result<bool> {
        Ok(self
            .0
            .lock()
            .map_err(|_| io::Error::other("Export buffer lock failed"))?
            .len()
            > PART_LEN)
    }
}

struct Archive<'a> {
    context: &'a JobContext,
    streams: &'a FileStreams,
    zip: ZipWriter<StreamWriter<PartSink>>,
    sink: PartSink,
    parts: PartUpload<'a>,
    modified: ZipDateTime,
}

fn zip_time(at: DateTime<Utc>) -> ZipDateTime {
    ZipDateTime::from_date_and_time(
        at.year().clamp(1980, 2107) as u16,
        at.month() as u8,
        at.day() as u8,
        at.hour() as u8,
        at.minute() as u8,
        at.second() as u8,
    )
    .unwrap_or_default()
}

impl<'a> Archive<'a> {
    async fn start(
        context: &'a JobContext,
        streams: &'a FileStreams,
        location: &'a Location,
        key: ScopeKey,
        modified: ZipDateTime,
    ) -> Result<Self> {
        let header = ObjectHeader::new()?;
        let upload = context
            .step(streams.blobs.create_multipart(location.as_str()))
            .await?;
        let sink = PartSink::default();
        Ok(Self {
            context,
            streams,
            zip: ZipWriter::new_stream(sink.clone()),
            sink,
            parts: PartUpload {
                location,
                key,
                header,
                upload,
                receipts: Vec::new(),
                offset: 0,
            },
            modified,
        })
    }

    async fn text(&mut self, path: &str, data: &[u8]) -> Result<()> {
        self.zip.start_file(
            path,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(data.len() as u64 >= u64::from(u32::MAX))
                .last_modified_time(self.modified),
        )?;
        for chunk in data.chunks(64 * 1024) {
            self.zip.write_all(chunk)?;
            self.parts
                .flush(self.context, self.streams, &self.sink)
                .await?;
        }
        Ok(())
    }

    async fn file(&mut self, path: &str, size: u64, mut bytes: ByteStream<'_>) -> Result<()> {
        self.zip.start_file(
            path,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(size >= u64::from(u32::MAX))
                .last_modified_time(self.modified),
        )?;
        let mut remaining = size;
        while !self
            .context
            .step(fill_file_part(
                &mut self.zip,
                &self.sink,
                &mut bytes,
                &mut remaining,
            ))
            .await?
        {
            self.parts
                .flush(self.context, self.streams, &self.sink)
                .await?;
        }
        Ok(())
    }

    async fn complete(mut self) -> Result<u64> {
        self.zip.finish()?;
        self.parts
            .flush(self.context, self.streams, &self.sink)
            .await?;
        let bytes = self.sink.take(true)?.context("Export has no final part")?;
        self.parts
            .push(self.context, self.streams, bytes, true)
            .await?;
        self.context
            .step(
                self.streams
                    .blobs
                    .complete(&self.parts.upload, self.parts.receipts),
            )
            .await?;
        Ok(self.parts.offset)
    }
}

async fn fill_file_part(
    zip: &mut ZipWriter<StreamWriter<PartSink>>,
    sink: &PartSink,
    bytes: &mut ByteStream<'_>,
    remaining: &mut u64,
) -> Result<bool> {
    while !sink.full()? {
        let Some(chunk) = bytes.try_next().await? else {
            anyhow::ensure!(
                *remaining == 0,
                "Export file ended before its declared size"
            );
            return Ok(true);
        };
        *remaining = remaining
            .checked_sub(chunk.len() as u64)
            .context("Export file exceeds its declared size")?;
        zip.write_all(&chunk)?;
    }
    Ok(false)
}

struct PartUpload<'a> {
    location: &'a Location,
    key: ScopeKey,
    header: ObjectHeader,
    upload: Upload,
    receipts: Vec<Part>,
    offset: u64,
}

impl PartUpload<'_> {
    async fn flush(
        &mut self,
        context: &JobContext,
        streams: &FileStreams,
        sink: &PartSink,
    ) -> Result<()> {
        while let Some(bytes) = sink.take(false)? {
            anyhow::ensure!(!context.is_stopping(), BuildAbandoned);
            self.push(context, streams, bytes, false).await?;
        }
        Ok(())
    }

    async fn push(
        &mut self,
        context: &JobContext,
        streams: &FileStreams,
        bytes: Vec<u8>,
        last: bool,
    ) -> Result<()> {
        let end = self.offset + bytes.len() as u64;
        // A nonfinal part is taken only when at least one more plaintext byte is buffered.
        let bounds = PartBounds {
            offset: self.offset,
            object_len: end + u64::from(!last),
        };
        let number = u32::try_from(self.receipts.len() + 1)?;
        let part = context
            .step(async {
                let plain = stream::once(async { Ok(Bytes::from(bytes)) }).boxed();
                let sealed =
                    seal_part(&self.key, self.location, &self.header, bounds, plain).await?;
                streams
                    .blobs
                    .put_part(&self.upload, number, sealed.bytes)
                    .await
            })
            .await?;
        self.offset = end;
        self.receipts.push(part);
        Ok(())
    }
}

#[derive(Serialize)]
struct ManifestSpace {
    id: Uuid,
    slug: String,
    title: String,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    archived_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archived_by: Option<Uuid>,
    markdown_path: String,
    entries: Vec<ManifestItem>,
    goals: Vec<ManifestItem>,
    tasks: Vec<ManifestItem>,
    requests: Vec<ManifestItem>,
    files: Vec<ManifestItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    comments: Vec<ManifestCommentFile>,
}

#[derive(Serialize)]
struct ManifestKnowledgeAuthor {
    id: Uuid,
    name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    former: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
}

#[derive(Serialize)]
struct ManifestCommentFile {
    id: Uuid,
    kind: CommentRecordKind,
    key: String,
    path: String,
    count: usize,
}

#[derive(Serialize)]
struct ManifestItem {
    id: Uuid,
    key: String,
    token: Option<String>,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    markdown_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<ManifestKnowledgeAuthor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approver: Option<ExportPerson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_at: Option<ApiTime>,
}

#[derive(Clone, Copy)]
enum Contents {
    Files,
    Goals,
    Knowledge,
    NamespaceRequests,
    Requests,
    Tasks,
}

struct TextEntry {
    scopes: Vec<ExportContent>,
    parts: Vec<String>,
    item: ManifestItem,
    data: Vec<u8>,
    markdown: Option<String>,
    comment_target: Option<ExportCommentTarget>,
    people: Vec<ExportPerson>,
}

struct ExportFile {
    parent: file::Model,
    version: version::Model,
}

enum Entry {
    File {
        file: Box<ExportFile>,
        task_token: String,
    },
    Text(Box<TextEntry>),
}

async fn populate(
    archive: &mut Archive<'_>,
    state: &LibraryState,
    attempt: &BuildAttempt<'_>,
    source: Source,
    progress: Progress,
) -> Result<()> {
    let row = attempt.row;
    let mut writer = ExportWriter {
        state,
        attempt,
        progress,
        paths: Paths::default(),
        space_files: SpaceFiles::default(),
        people: BTreeMap::new(),
    };
    writer.paths.used.insert("manifest.json".to_owned());
    let requests = if row.space_id.is_none() {
        Some(
            writer
                .group(
                    archive,
                    (row.tenant_id, ""),
                    Contents::NamespaceRequests,
                    &mut BTreeMap::new(),
                )
                .await?,
        )
    } else {
        None
    };
    let mut spaces = Vec::new();
    for space in source.spaces {
        spaces.push(writer.space(archive, space).await?);
    }
    let mut manifest = json!({
        "format": 1,
        "scope": if row.space_id.is_some() { "space" } else { "namespace" },
        "namespace": source.namespace,
        "started_at": ApiTime(row.started_at.with_timezone(&Utc)),
        "spaces": spaces,
        "people": writer.people.into_values().collect::<Vec<_>>(),
    });
    if let Some(requests) = requests {
        manifest["requests"] = json!(requests);
    }
    archive
        .text("manifest.json", &serde_json::to_vec_pretty(&manifest)?)
        .await
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceFiles {
    #[builder(default = HashMap::new())]
    paths: HashMap<(Uuid, u64), String>,
    #[builder(default = HashMap::new())]
    by_task: HashMap<Uuid, Vec<(String, String)>>,
}

impl SpaceFiles {
    fn clear(&mut self) {
        self.paths.clear();
        self.by_task.clear();
    }

    fn record(&mut self, task_id: Option<Uuid>, (id, number): (Uuid, u64), entry: (&str, &str)) {
        self.paths.insert((id, number), entry.1.to_owned());
        if let Some(task_id) = task_id {
            self.by_task
                .entry(task_id)
                .or_default()
                .push((format!("{} (v{number})", entry.0), entry.1.to_owned()));
        }
    }
}

struct ExportWriter<'a> {
    state: &'a LibraryState,
    attempt: &'a BuildAttempt<'a>,
    progress: Progress,
    paths: Paths,
    space_files: SpaceFiles,
    people: BTreeMap<Uuid, ExportPerson>,
}

impl ExportWriter<'_> {
    async fn space(
        &mut self,
        archive: &mut Archive<'_>,
        space: ExportSpace,
    ) -> Result<ManifestSpace> {
        self.space_files.clear();
        self.index(archive.context, &[(ScopeKind::Space, space.id).into()])
            .await?;
        let root = if self.attempt.row.space_id.is_none() {
            self.paths.unique("", &safe_segment(&space.slug))
        } else {
            String::new()
        };
        let markdown_path = self.write_space_meta(archive, &root, &space).await?;
        let ExportSpace {
            id,
            title,
            slug,
            state,
            archived_at,
            archived_by,
            ..
        } = space;
        let scope = (id, root.as_str());
        let mut targets = BTreeMap::new();
        let entries = self
            .group(archive, scope, Contents::Knowledge, &mut targets)
            .await?;
        self.record_entry_people(&entries);
        let files = self
            .group(archive, scope, Contents::Files, &mut targets)
            .await?;
        let goals = self
            .group(archive, scope, Contents::Goals, &mut targets)
            .await?;
        let tasks = self
            .group(archive, scope, Contents::Tasks, &mut targets)
            .await?;
        let requests = self
            .group(archive, scope, Contents::Requests, &mut targets)
            .await?;
        let comments = if self.state.settings().released.contains(COMMENTS_SURFACE) {
            self.write_space_comments(archive, scope, targets).await?
        } else {
            Vec::new()
        };
        Ok(ManifestSpace {
            id,
            title,
            slug,
            state,
            archived_at: archived_at.map(ApiTime),
            archived_by,
            markdown_path,
            entries,
            goals,
            tasks,
            requests,
            files,
            comments,
        })
    }

    async fn write_space_meta(
        &mut self,
        archive: &mut Archive<'_>,
        root: &str,
        space: &ExportSpace,
    ) -> Result<String> {
        let markdown_path = self.paths.unique(root, "space.md");
        let archived_by_md = space
            .archived_by_name
            .as_deref()
            .map(|name| former_person_name(name, space.archived_by_former));
        let space_md = space_markdown(
            &space.title,
            &space.state,
            space.archived_at,
            archived_by_md.as_deref(),
        )?;
        archive.text(&markdown_path, space_md.as_bytes()).await?;
        if let (Some(person_id), Some(name)) = (space.archived_by, &space.archived_by_name) {
            self.people.entry(person_id).or_insert_with(|| {
                ExportPerson::builder()
                    .id(person_id)
                    .name(name.clone())
                    .former(space.archived_by_former)
                    .build()
            });
        }
        Ok(markdown_path)
    }

    fn record_entry_people(&mut self, entries: &[ManifestItem]) {
        for entry in entries {
            if let Some(author) = &entry.author {
                self.people.entry(author.id).or_insert_with(|| {
                    ExportPerson::builder()
                        .id(author.id)
                        .name(author.name.clone())
                        .former(author.former)
                        .build()
                });
            }
            if let Some(approver) = &entry.approver {
                self.people
                    .entry(approver.id)
                    .or_insert_with(|| approver.clone());
            }
        }
    }

    async fn write_space_comments(
        &mut self,
        archive: &mut Archive<'_>,
        (space, root): (Uuid, &str),
        targets: BTreeMap<Uuid, ExportCommentTarget>,
    ) -> Result<Vec<ManifestCommentFile>> {
        let targets: Vec<_> = targets.into_values().collect();
        let mut files = Vec::new();
        for batch in targets.chunks(self.state.settings().core.export_batch as usize) {
            let comments = archive
                .context
                .step(self.state.run_server_read(async |handle| {
                    read_record_comments(
                        handle.transaction(),
                        self.attempt.row.tenant_id,
                        space,
                        batch,
                    )
                    .await
                }))
                .await?;
            let contents = comments
                .iter()
                .flat_map(|record| &record.comments)
                .flat_map(|comment| comment.contents())
                .collect::<Vec<_>>();
            for person in comments.iter().flat_map(|record| &record.people) {
                self.people
                    .entry(person.id)
                    .or_insert_with(|| person.clone());
            }
            self.index(archive.context, &contents).await?;
            for record in comments {
                let folder = self.paths.folders(root, ["comments"]);
                let path = self
                    .paths
                    .unique(&folder, &format!("{}.json", record.record.key));
                archive
                    .text(&path, &serde_json::to_vec_pretty(&record)?)
                    .await?;
                files.push(ManifestCommentFile {
                    id: record.id,
                    kind: record.record.kind,
                    key: record.record.key,
                    path,
                    count: record.comments.len(),
                });
            }
        }
        Ok(files)
    }

    async fn group(
        &mut self,
        archive: &mut Archive<'_>,
        (id, root): (Uuid, &str),
        contents: Contents,
        targets: &mut BTreeMap<Uuid, ExportCommentTarget>,
    ) -> Result<Vec<ManifestItem>> {
        let mut entries = Vec::new();
        let mut after = None;
        loop {
            let (batch, next) = archive
                .context
                .step(self.state.run_server_read(async |handle| {
                    read_batch(
                        handle,
                        self.state,
                        (self.attempt.row.tenant_id, id, self.attempt.row.started_by),
                        (contents, after),
                        &self.space_files,
                    )
                    .await
                }))
                .await?;
            let scopes = batch
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Text(entry) => Some(entry.scopes.iter().copied()),
                    Entry::File { .. } => None,
                })
                .flatten()
                .collect::<Vec<_>>();
            if !scopes.is_empty() {
                self.index(archive.context, &scopes).await?;
            }
            for entry in batch {
                // The next holder builds it again; these bytes are already set for deletion.
                anyhow::ensure!(!archive.context.is_stopping(), BuildAbandoned);
                let item = self.write_entry(archive, root, entry, targets).await?;
                if let Some(item) = item {
                    entries.push(item);
                    self.progress.done += 1;
                }
                self.save_progress(archive.context).await?;
            }
            if next.is_none() {
                return Ok(entries);
            }
            after = next;
        }
    }

    async fn write_entry(
        &mut self,
        archive: &mut Archive<'_>,
        root: &str,
        entry: Entry,
        targets: &mut BTreeMap<Uuid, ExportCommentTarget>,
    ) -> Result<Option<ManifestItem>> {
        match entry {
            Entry::Text(mut entry) => {
                for person in &entry.people {
                    self.people
                        .entry(person.id)
                        .or_insert_with(|| person.clone());
                }
                let target = entry.comment_target.take();
                let item = write_text(archive, &mut self.paths, root, *entry).await?;
                if let Some(target) = target {
                    targets.insert(target.db_id, target);
                }
                Ok(Some(item))
            }
            Entry::File { file, task_token } => {
                let item = self.write_file(archive, root, &file, task_token).await?;
                if let Some(item) = &item {
                    targets
                        .entry(item.id)
                        .or_insert_with(|| ExportCommentTarget {
                            kind: CommentRecordKind::File,
                            db_id: item.id,
                            id: item.id,
                            key: item.key.clone(),
                            version_ids: Vec::new(),
                        })
                        .version_ids
                        .push(file.version.id);
                }
                Ok(item)
            }
        }
    }

    async fn index(&self, context: &JobContext, scopes: &[ExportContent]) -> Result<()> {
        for chunk in scopes.chunks(self.state.settings().core.export_index_batch) {
            context
                .step(self.state.run_write(async |write| {
                    index_step(write, self.attempt, IndexStep::Add(chunk)).await
                }))
                .await?;
        }
        Ok(())
    }

    async fn write_file(
        &mut self,
        archive: &mut Archive<'_>,
        root: &str,
        file: &ExportFile,
        task_token: String,
    ) -> Result<Option<ManifestItem>> {
        let Some(name) = file.parent.file_name.as_deref().map(safe_segment) else {
            return Ok(None);
        };
        let Some((size, bytes)) = archive
            .context
            .step(open_file(self.state, archive.streams, &file.version))
            .await?
        else {
            return Ok(None);
        };
        let record_id = file
            .version
            .task_id
            .or(file.version.goal_id)
            .context("Missing export file parent record")?;
        self.index(
            archive.context,
            &[
                (ScopeKind::Record, record_id).into(),
                (ScopeKind::File, file.parent.id).into(),
                (ScopeKind::Version, file.version.id).into(),
            ],
        )
        .await?;
        let number = file
            .version
            .version_number
            .context("Missing export file version number")?;
        let version = format!("v{number}");
        let folder = self
            .paths
            .folders(root, ["files", task_token.as_str(), &version]);
        let path = self.paths.unique(&folder, &name);
        archive.file(&path, size, bytes).await?;
        let mut item = manifest_item(
            file.parent.id,
            format_key(KeyKind::File, file.parent.number),
            file.parent
                .file_name
                .as_deref()
                .map(|raw| shown_characters(raw.chars()))
                .filter(|clean| !matches!(clean.trim(), "" | "." | ".."))
                .unwrap_or_else(|| name.clone()),
        );
        self.space_files.record(
            file.version.task_id,
            (item.id, u64::try_from(number)?),
            (&item.title, &path),
        );
        item.path = path;
        Ok(Some(item))
    }

    async fn save_progress(&mut self, context: &JobContext) -> Result<()> {
        if self.progress.updated.elapsed() >= Duration::from_secs(1) {
            context
                .step(self.state.run_write(async |write| {
                    write.begin_server_operation()?;
                    let repo = ExportRepository::builder()
                        .connection(write.transaction())
                        .build();
                    if !repo
                        .progress(
                            self.attempt.row.id,
                            self.attempt.location.as_str(),
                            self.progress.done,
                            self.progress.total.max(self.progress.done),
                        )
                        .await?
                    {
                        return Err(anyhow::Error::from(BuildAbandoned));
                    }
                    record(write, self.attempt.row);
                    Ok(())
                }))
                .await?;
            self.progress.updated = Instant::now();
        }
        Ok(())
    }
}

async fn read_batch(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    (tenant, scope, starter): (Uuid, Uuid, Uuid),
    (contents, after): (Contents, Option<Uuid>),
    space_files: &SpaceFiles,
) -> Result<(Vec<Entry>, Option<Uuid>)> {
    let tx = handle.transaction();
    let limit = state.settings().core.export_batch;
    match contents {
        Contents::Goals => {
            let catalogs = handle.catalogs();
            read_goals(
                tx,
                (tenant, scope),
                (after, limit),
                (&space_files.paths, catalogs),
            )
            .await
        }
        Contents::Knowledge => read_knowledge(tx, scope, after, limit).await,
        Contents::Tasks => {
            let (rows, next) = read_tasks(handle, state, scope, after, limit).await?;
            let entries = rows
                .into_iter()
                .map(|task| task_entry(task, space_files))
                .collect::<Result<_>>()?;
            Ok((entries, next))
        }
        Contents::Requests => {
            let query = request::Entity::find().filter(request::Column::SpaceId.eq(scope));
            read_requests((handle, state), starter, query, after, limit).await
        }
        Contents::NamespaceRequests => {
            read_requests(
                (handle, state),
                starter,
                namespace_requests(scope),
                after,
                limit,
            )
            .await
        }
        Contents::Files => read_files(tx, (tenant, scope), after, limit).await,
    }
}

fn namespace_requests(tenant: Uuid) -> Select<request::Entity> {
    request::Entity::find()
        .filter(request::Column::TenantId.eq(tenant))
        .filter(request::Column::SpaceId.is_null())
}

async fn read_requests(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    starter: Uuid,
    query: Select<request::Entity>,
    after: Option<Uuid>,
    limit: u64,
) -> Result<(Vec<Entry>, Option<Uuid>)> {
    let tx = handle.transaction();
    let rows = page(
        query.filter(exportable(
            ScopeKind::Record,
            Expr::col((request::Entity, request::Column::Id)),
        )),
        request::Column::Id,
        after,
        limit,
    )
    .all(tx)
    .await?;
    let Some(last) = rows.last() else {
        return Ok((Vec::new(), None));
    };
    let next = Some(last.id);
    let tenant_id = last.tenant_id;
    let history = ExportRequestHistory::load(state, tx, &rows).await?;
    let rows = computed_requests(tx, &rows, &history.holds, &history.picks).await?;
    let task_keys = live_tasks(tx, rows.iter().filter_map(|row| row.from_task_id))
        .await?
        .into_iter()
        .map(|(id, task)| (id, format_key(KeyKind::Task, task.number)))
        .collect();
    let goals = goal_names(tx, &rows).await?;
    let mut proposals = knowledge_request_proposals(state, tx, &rows, &history).await?;
    let names = RequestNames::load(handle, tenant_id, &rows, &proposals, &history).await?;
    let catalogs = handle.catalogs();
    for row in &rows {
        for proposal in proposals.get_mut(&row.id).into_iter().flatten() {
            proposal.taken_back_decisions =
                history.taken_back(row, Some(proposal.id), &names, catalogs);
        }
    }
    let entries = rows
        .into_iter()
        .map(|mut row| {
            // Only its starter can download an export.
            let party = person_is_party(starter, &row);
            withhold_change_words(&mut row, party);
            let proposals = proposals
                .get(&row.id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            request_entry(
                row,
                (&task_keys, &goals),
                catalogs,
                (proposals, &names, &history),
            )
        })
        .collect::<Result<_>>()?;
    Ok((entries, next))
}

async fn read_goals(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    (after, limit): (Option<Uuid>, u64),
    (file_paths, catalogs): (&HashMap<(Uuid, u64), String>, &lorebay_messages::Catalogs),
) -> Result<(Vec<Entry>, Option<Uuid>)> {
    let query = goal_rows(tenant).filter(space_goal::Column::SpaceId.eq(space));
    let rows = page(query, space_goal::Column::Id, after, limit)
        .all(tx)
        .await?;
    let Some(last) = rows.last() else {
        return Ok((Vec::new(), None));
    };
    let next = Some(last.id);
    let mut batch = GoalExportBatch::load(tx, (tenant, space), &rows, file_paths).await?;
    let mut entries = Vec::with_capacity(rows.len());
    for goal in rows {
        let key = format_key(KeyKind::Goal, goal.number);
        let rendered = batch.render(&goal, &key, catalogs)?;
        let parts = vec!["goals".to_owned(), key.clone()];
        let mut item = manifest_item(goal.id, key, goal.title);
        item.token = Some(goal.link_token);
        entries.push(Entry::Text(Box::new(TextEntry {
            scopes: once(goal.id)
                .chain(rendered.tasks)
                .chain(rendered.requests)
                .map(|id| (ScopeKind::Record, id).into())
                .collect(),
            parts,
            item,
            data: rendered.data,
            markdown: Some(rendered.markdown),
            comment_target: None,
            people: rendered.people,
        })));
    }
    Ok((entries, next))
}

async fn read_knowledge(
    tx: &DatabaseTransaction,
    space: Uuid,
    after: Option<Uuid>,
    limit: u64,
) -> Result<(Vec<Entry>, Option<Uuid>)> {
    let query = knowledge_rows()
        .filter(knowledge::Column::SpaceId.eq(space))
        .filter(exportable(
            ScopeKind::Record,
            Expr::col((knowledge::Entity, knowledge::Column::Id)),
        ));
    let rows = page(query, knowledge::Column::Id, after, limit)
        .all(tx)
        .await?;
    let Some(last) = rows.last() else {
        return Ok((Vec::new(), None));
    };
    let next = Some(last.id);
    let tenant_id = last.tenant_id;
    let pairs = rows
        .iter()
        .filter_map(|row| row.latest_version.map(|version| (row.id, version)))
        .collect::<Vec<_>>();
    let by_pair: HashMap<(Uuid, i64), knowledge_version::Model> =
        KnowledgeVersionRepository::builder()
            .connection(tx)
            .build()
            .by_pairs(&pairs)
            .await?
            .into_iter()
            .map(|row| ((row.knowledge_id, row.version), row))
            .collect();
    let erased =
        erased_export_ids(tx, ScopeKind::Version, by_pair.values().map(|row| row.id)).await?;
    let selected: Vec<(knowledge::Model, knowledge_version::Model)> = rows
        .into_iter()
        .filter_map(|row| {
            let number = row.latest_version?;
            let version = by_pair.get(&(row.id, number))?;
            if version.content.is_none() || erased.contains(&version.id) {
                return None;
            }
            Some((row, version.clone()))
        })
        .collect();
    let sources: Vec<ProvenanceSource> = selected
        .iter()
        .map(|(_, version)| ProvenanceSource::from(version))
        .collect();
    let provenances = read_export_provenance(tx, tenant_id, space, &sources).await?;
    let entries = selected
        .into_iter()
        .zip(provenances)
        .map(|((row, version), provenance)| knowledge_entry(&row, &version, &provenance))
        .collect();
    Ok((entries, next))
}

fn knowledge_export_person(person: &PersonRequestPerson) -> Option<ExportPerson> {
    Some(
        ExportPerson::builder()
            .id(Uuid::parse_str(&person.id).ok()?)
            .name(person.name.clone())
            .former(person.former)
            .build(),
    )
}

fn knowledge_entry(
    row: &knowledge::Model,
    version: &knowledge_version::Model,
    provenance: &KnowledgeProvenance,
) -> Entry {
    let mut item = manifest_item(
        row.id,
        format_key(KeyKind::Knowledge, row.number),
        display_name_or_derived(
            &row.path,
            row.display_name.as_deref(),
            row.derived_display_name.as_deref(),
        ),
    );
    item.summary = version.summary.clone();
    item.version = Some(version.version);
    item.author = provenance.written_by.as_ref().and_then(|writer| {
        Some(ManifestKnowledgeAuthor {
            id: Uuid::parse_str(&writer.person.id).ok()?,
            name: writer.person.name.clone(),
            former: writer.person.former,
            agent: writer.agent.as_ref().map(|agent| agent.name.clone()),
        })
    });
    item.approver = provenance
        .approved_by
        .as_ref()
        .and_then(knowledge_export_person);
    let version_at = ApiTime::from_millis(provenance.at)
        .unwrap_or_else(|| ApiTime(version.created_at.with_timezone(&Utc)));
    item.version_at = Some(version_at);
    let content = version.content.as_deref().unwrap_or_default();
    let header = knowledge_markdown_header(version.version, provenance, version_at);
    let data = format!("{header}\n---\n\n{content}");
    let parts = once("knowledge")
        .chain(row.path.split('/'))
        .map(str::to_owned)
        .collect();
    let comment_target = Some(ExportCommentTarget {
        kind: CommentRecordKind::Entry,
        db_id: item.id,
        id: item.id,
        key: item.key.clone(),
        version_ids: Vec::new(),
    });
    let people = provenance
        .put_back
        .as_ref()
        .and_then(|put_back| knowledge_export_person(&put_back.by))
        .into_iter()
        .collect();
    Entry::Text(Box::new(TextEntry {
        scopes: vec![
            (ScopeKind::Record, row.id).into(),
            (ScopeKind::Version, version.id).into(),
        ],
        parts,
        item,
        data: data.into_bytes(),
        markdown: None,
        comment_target,
        people,
    }))
}

async fn read_files(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    after: Option<Uuid>,
    limit: u64,
) -> Result<(Vec<Entry>, Option<Uuid>)> {
    let query = export_file_versions(tenant).filter(version::Column::SpaceId.eq(space));
    let rows = page(query, version::Column::Id, after, limit)
        .all(tx)
        .await?;
    let next = rows.last().map(|row| row.id);
    let tasks = live_tasks(tx, rows.iter().filter_map(|row| row.task_id)).await?;
    let goals = live_goals(tx, rows.iter().filter_map(|row| row.goal_id)).await?;
    let mut ids: Vec<_> = rows.iter().map(|row| row.file_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let parents: HashMap<_, _> = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(tenant, &ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let entries = rows
        .into_iter()
        .filter_map(|version| {
            let task_token = match (version.task_id, version.goal_id) {
                (Some(task_id), None) => tasks.get(&task_id)?.link_token.clone(),
                (None, Some(goal_id)) => goals.get(&goal_id)?.link_token.clone(),
                _ => return None,
            };
            let parent = parents.get(&version.file_id)?.clone();
            Some(Entry::File {
                file: Box::new(ExportFile { parent, version }),
                task_token,
            })
        })
        .collect();
    Ok((entries, next))
}

fn export_file_versions(tenant: Uuid) -> Select<version::Entity> {
    live_versions()
        .filter(version::Column::TenantId.eq(tenant))
        .filter(non_capture_file_condition())
        .filter(
            Condition::any()
                .add(version::Column::TaskId.is_not_null())
                .add(version::Column::GoalId.is_not_null()),
        )
}

/// Each confirmed or waiting goal's key and title, which head its request's title.
async fn goal_names(
    tx: &DatabaseTransaction,
    rows: &[request::Model],
) -> Result<HashMap<Uuid, String>> {
    Ok(live_goals(tx, rows.iter().filter_map(|row| row.goal_id))
        .await?
        .into_iter()
        .map(|(id, goal)| {
            let key = format_key(KeyKind::Goal, goal.number);
            (id, format!("{key} {}", goal.title))
        })
        .collect())
}

async fn live_goals(
    tx: &DatabaseTransaction,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, space_goal::Model>> {
    let mut ids = ids.collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let erased = erased_export_ids(tx, ScopeKind::Record, ids.iter().copied()).await?;
    Ok(GoalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|goal| !erased.contains(&goal.id))
        .map(|goal| (goal.id, goal))
        .collect())
}

pub(super) async fn live_tasks(
    tx: &DatabaseTransaction,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, task::Model>> {
    let mut ids = ids.collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let erased = erased_export_ids(tx, ScopeKind::Record, ids.iter().copied()).await?;
    Ok(TaskRepository::builder()
        .connection(tx)
        .snapshot(None)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|task| !erased.contains(&task.id))
        .map(|task| (task.id, task))
        .collect())
}

async fn erased_export_ids(
    tx: &DatabaseTransaction,
    kind: ScopeKind,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashSet<Uuid>> {
    let scopes: Vec<_> = ids.map(|id| lorebay_storage::Scope { kind, id }).collect();
    Ok(covering_tombstones(tx, &scopes)
        .await?
        .into_iter()
        .filter(|tombstone| tombstone.cause != lorebay_storage::ErasureCause::Removal)
        .map(|tombstone| tombstone.scope.id)
        .collect())
}

pub(super) fn exportable(kind: ScopeKind, id: Expr) -> Expr {
    Expr::not_exists(non_removal_tombstones(kind, id))
}

fn knowledge_rows() -> Select<knowledge::Entity> {
    knowledge::Entity::find()
        .filter(knowledge::Column::DeletedAt.is_null())
        .filter(knowledge::Column::LatestVersion.is_not_null())
}

fn goal_rows(tenant: Uuid) -> Select<space_goal::Entity> {
    space_goal::Entity::find()
        .filter(space_goal::Column::TenantId.eq(tenant))
        .filter(exportable(
            ScopeKind::Record,
            Expr::col((space_goal::Entity, space_goal::Column::Id)),
        ))
}

fn page<E: EntityTrait>(
    query: Select<E>,
    id: E::Column,
    after: Option<Uuid>,
    limit: u64,
) -> Select<E> {
    let query = query.order_by_asc(id).limit(limit);
    match after {
        Some(after) => query.filter(id.gt(after)),
        None => query,
    }
}

fn strip_short_links(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.remove("short_link");
            for (key, child) in map {
                if key != "review_request" {
                    strip_short_links(child);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                strip_short_links(item);
            }
        }
        _ => {}
    }
}

fn strip_task_reason_codes(task: &mut serde_json::Value) {
    if let Some(task) = task.as_object_mut() {
        task.remove("state_reason_code");
        task.remove("state_reason_values");
        if let Some(failure) = task
            .get_mut("failure")
            .and_then(serde_json::Value::as_object_mut)
        {
            failure.remove("reason_code");
            failure.remove("reason_values");
        }
    }
}

fn attach_task_person_refs(
    task: &mut Value,
    planner_person: Option<&ExportPerson>,
    state_changed_person: Option<&ExportPerson>,
) {
    let Some(obj) = task.as_object_mut() else {
        return;
    };
    if let Some(person) = planner_person {
        obj.insert("planner_id".into(), json!(person.id));
        if person.former {
            obj.insert("planner_former".into(), json!(true));
        }
    }
    if let Some(person) = state_changed_person {
        obj.insert("state_changed_by_id".into(), json!(person.id));
        if person.former {
            obj.insert("state_changed_by_former".into(), json!(true));
        }
    }
}

fn task_entry(entry: ExportTask, space_files: &SpaceFiles) -> Result<Entry> {
    let markdown = task_markdown(&entry, space_files)?;
    let goal_scope = entry
        .task
        .goal
        .as_ref()
        .map(|goal| (ScopeKind::Record, goal.id));
    let scopes = build_task_scopes(
        entry.db_id,
        goal_scope,
        entry.open_question_ids,
        &entry.result_ids,
        entry.deliverable_scopes,
    );
    let mut exported = json!({
        "task": entry.task,
        "checkpoints": entry.checkpoints,
        "results": entry.results,
        "people": entry.people,
    });
    strip_short_links(&mut exported);
    strip_task_reason_codes(&mut exported["task"]);
    attach_task_person_refs(
        &mut exported["task"],
        entry.planner_person.as_ref(),
        entry.state_changed_person.as_ref(),
    );
    let data = serde_json::to_vec_pretty(&exported)?;
    let parts = vec!["tasks".to_owned(), entry.task.key.clone()];
    let mut item = manifest_item(entry.id, entry.task.key, entry.task.title);
    item.token = Some(entry.link_token);
    let comment_target = (!entry.result_ids.is_empty()).then(|| ExportCommentTarget {
        kind: CommentRecordKind::Result,
        db_id: entry.db_id,
        id: entry.id,
        key: item.key.clone(),
        version_ids: entry.result_ids,
    });
    Ok(Entry::Text(Box::new(TextEntry {
        scopes,
        parts,
        item,
        data,
        markdown: Some(markdown),
        comment_target,
        people: entry.people,
    })))
}

fn build_task_scopes(
    db_id: Uuid,
    goal_scope: Option<(ScopeKind, Uuid)>,
    open_question_ids: Vec<Uuid>,
    result_ids: &[Uuid],
    deliverable_scopes: Vec<(ScopeKind, Uuid)>,
) -> Vec<ExportContent> {
    once((ScopeKind::Record, db_id))
        .chain(goal_scope)
        .chain(
            open_question_ids
                .into_iter()
                .map(|id| (ScopeKind::Record, id)),
        )
        .chain(
            result_ids
                .iter()
                .copied()
                .map(|id| (ScopeKind::Version, id)),
        )
        .chain(deliverable_scopes)
        .map(ExportContent::from)
        .collect()
}

fn format_ms(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|at| at.to_rfc3339())
        .unwrap_or_else(|| ms.to_string())
}

macro_rules! msg {
    ($id:literal $(, $k:ident = $v:expr)* $(,)?) => {
        message!(messages, $id $(, $k = MsgValue::Text(($v).into()))*).english()
    };
}

fn task_state_label(task: &Task) -> String {
    match (task.state, task.review) {
        (TaskState::Done, Some(TaskReviewState::Declined)) => msg!("export-task-state-declined"),
        (TaskState::Done, Some(TaskReviewState::ChangesRequested)) => {
            msg!("export-task-state-returned")
        }
        (TaskState::Done, Some(TaskReviewState::Unreviewed)) if task.review_request.is_some() => {
            msg!("export-task-state-waiting-for-review")
        }
        _ => task.state.as_str().to_owned(),
    }
}

pub(super) fn md_code(text: &str) -> String {
    let (mut ticks, mut run) = (1, 0);
    for ch in text.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        ticks = ticks.max(run + 1);
    }
    let fence = "`".repeat(ticks);
    if text.starts_with('`') || text.ends_with('`') {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

fn task_markdown(entry: &ExportTask, space_files: &SpaceFiles) -> Result<String> {
    let ExportTask {
        db_id,
        task,
        checkpoints,
        results,
        open_questions,
        links,
        ..
    } = entry;
    let task_files = space_files
        .by_task
        .get(db_id)
        .map_or(&[][..], Vec::as_slice);
    let state = msg!("export-task-state", state = task_state_label(task));
    let mut md = format!("# {} · {}\n\n{state}\n", task.key, task.title);
    write_task_header(&mut md, entry)?;
    if !open_questions.is_empty() {
        writeln!(md, "{}\n", msg!("export-task-open-questions"))?;
        open_questions
            .iter()
            .try_for_each(|q| writeln!(md, "- {q}"))?;
        writeln!(md)?;
    }
    let open_or_empty =
        results.is_empty() || matches!(task.state, TaskState::Working | TaskState::Waiting);
    if open_or_empty && (!task_files.is_empty() || !links.is_empty()) {
        writeln!(md, "{}\n", msg!("export-task-files"))?;
        task_files
            .iter()
            .try_for_each(|(label, path)| writeln!(md, "- {label} ({})", md_code(path)))?;
        links.iter().try_for_each(|(label, url)| {
            writeln!(md, "{}", msg!("export-task-link", label = label, url = url))
        })?;
        writeln!(md)?;
    }
    for checkpoint in checkpoints {
        writeln!(
            md,
            "## {}\n\n{}\n",
            checkpoint.headline,
            checkpoint.body.as_deref().unwrap_or_default()
        )?;
    }
    for result in results {
        write_task_result(&mut md, result, &space_files.paths)?;
    }
    if let Some(stepped_in) = &task.stepped_in {
        write_stepped_in(&mut md, stepped_in)?;
    }
    Ok(md)
}

fn write_stepped_in(md: &mut String, stepped_in: &crate::SteppedIn) -> Result<()> {
    if stepped_in.suggestions.is_empty() && stepped_in.answers.is_empty() {
        return Ok(());
    }
    writeln!(md, "{}\n", msg!("export-task-stepped-in"))?;
    for item in &stepped_in.suggestions {
        let crate::RequestRead::Full(item) = item else {
            continue;
        };
        write_stepped_in_suggestion(md, item)?;
    }
    for item in &stepped_in.answers {
        let crate::RequestRead::Full(item) = item else {
            continue;
        };
        write_stepped_in_answer(md, item)?;
    }
    writeln!(md)?;
    Ok(())
}

fn write_stepped_in_suggestion(md: &mut String, item: &crate::Suggestion) -> Result<()> {
    let by = item
        .receipts
        .iter()
        .find(|r| r.kind == "addressed")
        .and_then(|r| r.by.as_ref())
        .map(|by| by.label.as_str())
        .unwrap_or_default();
    writeln!(
        md,
        "{}",
        msg!(
            "export-task-stepped-in-suggestion",
            key = item.key.clone(),
            author = former_person_name(&item.author.name, item.author.former),
            words = item.words.clone(),
            by = by
        )
    )?;
    if let Some(agent) = &item.relayed_by {
        writeln!(
            md,
            "{}",
            msg!("export-task-stepped-in-relay", name = agent.name.clone())
        )?;
    }
    Ok(())
}

fn write_stepped_in_answer(md: &mut String, item: &crate::SteppedInAnswer) -> Result<()> {
    let by = item
        .resolution
        .as_ref()
        .and_then(|r| r.by.as_ref())
        .map_or_else(
            || item.decided_by.clone().unwrap_or_default(),
            |by| former_person_name(&by.name, by.former),
        );
    let key = item.key.clone().unwrap_or_else(|| item.id.clone());
    let status = item.status.as_str();
    let outcome = item
        .resolution
        .as_ref()
        .map(|r| r.outcome.as_str())
        .unwrap_or_default();
    let line = if outcome.is_empty() {
        msg!(
            "export-task-stepped-in-answer-bare",
            key = key,
            status = status,
            by = by
        )
    } else {
        msg!(
            "export-task-stepped-in-answer",
            key = key,
            status = status,
            by = by,
            outcome = outcome
        )
    };
    writeln!(md, "{line}")?;
    Ok(())
}

fn shown_export_person(person: &ExportPerson) -> String {
    former_person_name(&person.name, person.former)
}

fn write_task_actors(md: &mut String, entry: &ExportTask) -> Result<()> {
    let task = &entry.task;
    let owner = former_person_name(&task.person, task.person_former);
    let planner_name = entry
        .planner_person
        .as_ref()
        .map(shown_export_person)
        .or_else(|| task.planner.clone())
        .unwrap_or_else(|| owner.clone());
    if task.state == TaskState::Planned {
        let line = match &task.planner_agent_name {
            Some(agent) => msg!(
                "export-task-agent",
                agent = agent,
                person = entry
                    .planner_agent_sponsor
                    .as_ref()
                    .map(shown_export_person)
                    .unwrap_or(planner_name)
            ),
            None => msg!("export-task-person", person = planner_name),
        };
        writeln!(md, "{line}")?;
        if task.holder.is_none()
            && let Some(agent) = &task.agent_name
        {
            let prev = match &entry.agent_sponsor {
                Some(person) => msg!(
                    "export-task-previous-agent-for",
                    agent = agent,
                    person = shown_export_person(person)
                ),
                None => msg!("export-task-previous-agent", agent = agent),
            };
            writeln!(md, "{prev}")?;
        }
        return Ok(());
    }
    let line = match &task.agent_name {
        Some(agent) => msg!(
            "export-task-agent",
            agent = agent,
            person = entry
                .agent_sponsor
                .as_ref()
                .map(shown_export_person)
                .unwrap_or(owner)
        ),
        None => msg!("export-task-person", person = owner),
    };
    writeln!(md, "{line}")?;
    Ok(())
}

fn write_task_header(md: &mut String, entry: &ExportTask) -> Result<()> {
    let task = &entry.task;
    write_task_actors(md, entry)?;
    writeln!(
        md,
        "{}",
        msg!("export-task-created", at = format_ms(task.created_at))
    )?;
    if let Some(started) = task.started_at {
        writeln!(
            md,
            "{}",
            msg!("export-task-started", at = format_ms(started))
        )?;
    }
    if let Some(ended) = task.ended_at {
        let by = task.state_changed_agent_name.clone().or_else(|| {
            entry
                .state_changed_person
                .as_ref()
                .map(shown_export_person)
                .or_else(|| task.state_changed_by.clone())
        });
        let line = match by {
            Some(by) => msg!("export-task-ended-by", at = format_ms(ended), by = by),
            None => msg!("export-task-ended", at = format_ms(ended)),
        };
        writeln!(md, "{line}")?;
    }
    let cancel = task
        .cancel_reason
        .as_ref()
        .map(|c| c.words.as_str())
        .or_else(|| {
            (task.state == TaskState::Canceled)
                .then_some(task.state_reason.as_deref())
                .flatten()
        });
    if let Some(words) = cancel {
        writeln!(md, "{}", msg!("export-task-canceled", reason = words))?;
    }
    if let Some(reason) = &task.return_reason {
        writeln!(
            md,
            "{}",
            msg!("export-task-returned-reason", reason = reason)
        )?;
    }
    writeln!(md)?;
    write_task_failure(md, task.failure.as_ref())
}

fn write_task_failure(md: &mut String, failure: Option<&TaskFailure>) -> Result<()> {
    let Some(failure) = failure else {
        return Ok(());
    };
    writeln!(
        md,
        "{}",
        msg!("export-task-failure", reason = &failure.reason)
    )?;
    for line in [
        failure
            .tried
            .as_deref()
            .map(|text| msg!("export-task-failure-tried", text = text)),
        failure
            .needs
            .as_deref()
            .map(|text| msg!("export-task-failure-needed", text = text)),
        failure
            .next
            .as_deref()
            .map(|text| msg!("export-task-failure-next", text = text)),
    ]
    .into_iter()
    .flatten()
    {
        writeln!(md, "{line}")?;
    }
    writeln!(md)?;
    Ok(())
}

fn write_deliverables(
    md: &mut String,
    deliverables: &[ResultDeliverable],
    file_paths: &HashMap<(Uuid, u64), String>,
) -> Result<()> {
    for deliverable in deliverables {
        let line = match deliverable {
            ResultDeliverable::File(f) => match (&f.file.link, f.file.version) {
                (Some(link), _) => msg!(
                    "export-task-deliverable-link",
                    name = &f.name,
                    url = &link.address
                ),
                (None, Some(v)) => match Uuid::parse_str(&f.file.id)
                    .ok()
                    .and_then(|id| file_paths.get(&(id, v)))
                {
                    Some(p) => msg!("export-task-deliverable", name = &f.name, path = md_code(p)),
                    None => msg!("export-task-deliverable-missing", name = &f.name),
                },
                (None, None) => msg!("export-task-deliverable-missing", name = &f.name),
            },
            ResultDeliverable::Tombstone(f) => msg!(
                "export-task-deliverable",
                name = &f.name,
                path = &f.tombstone
            ),
        };
        writeln!(md, "{line}")?;
    }
    Ok(())
}

fn write_task_result(
    md: &mut String,
    result: &TaskResultVersion,
    file_paths: &HashMap<(Uuid, u64), String>,
) -> Result<()> {
    let heading = msg!(
        "export-task-result-heading",
        version = result.version.to_string(),
        agent = &result.agent_name,
        person = former_person_name(&result.person, result.person_former),
        at = format_ms(result.created_at)
    );
    writeln!(
        md,
        "{heading}\n\n{}\n",
        result.result.headline.as_deref().unwrap_or_default()
    )?;
    write_deliverables(md, &result.result.deliverables, file_paths)?;
    write_task_decisions(md, &result.result.decisions)?;
    for item in &result.result.verified {
        let label = match item.state {
            VerifiedItemState::Checked => msg!("export-task-verified-checked"),
            VerifiedItemState::ClaimedPass => msg!("export-task-verified-not-checked"),
            VerifiedItemState::Failed => msg!("export-task-verified-failed"),
            VerifiedItemState::NotRun => msg!("export-task-verified-not-run"),
        };
        writeln!(md, "- {label}: {} ({})", item.what, item.state_line)?;
    }
    for note in &result.result.open {
        writeln!(md, "- Open: {}", note.text)?;
    }
    if let Some(next) = &result.result.next {
        writeln!(md, "- Next: {next}")?;
    }
    for verdict in &result.verdicts {
        let by = former_person_name(&verdict.by.name, verdict.by.former);
        writeln!(md, "- {by}: {}", verdict.words)?;
        writeln!(
            md,
            "  {}",
            msg!("export-task-result-decided-at", at = format_ms(verdict.at))
        )?;
        if let Some(reason) = &verdict.reason {
            writeln!(
                md,
                "  {}",
                msg!("export-task-result-reason", reason = reason)
            )?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ExportRequestHistory {
    holds: Vec<request_hold::Model>,
    picks: HashMap<Uuid, EffectivePick>,
    relays: HashMap<Uuid, request_relay::Model>,
    verdict_reasons: HashMap<Uuid, String>,
}

impl ExportRequestHistory {
    async fn load(
        state: &LibraryState,
        tx: &DatabaseTransaction,
        rows: &[request::Model],
    ) -> Result<Self> {
        let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
        let (holds, picks) = project_picks(tx, &ids, live_database_now(tx).await?).await?;
        let repository = RequestRelayRepository::builder().connection(tx).build();
        let held_ids: Vec<_> = holds
            .iter()
            .filter(|hold| hold.kind == "not_me")
            .filter_map(|hold| hold.decision_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut relays = repository
            .voided_for_requests(rows[0].tenant_id, &ids)
            .await?;
        relays.extend(repository.by_ids(rows[0].tenant_id, &held_ids).await?);
        let relays = relays.into_iter().map(|relay| (relay.id, relay)).collect();
        let verdict_reasons = request_verdict_reasons(state, tx, rows, &relays).await?;
        Ok(Self {
            holds,
            picks,
            relays,
            verdict_reasons,
        })
    }

    fn taken_back(
        &self,
        row: &request::Model,
        proposal: Option<Uuid>,
        names: &RequestNames,
        catalogs: &lorebay_messages::Catalogs,
    ) -> Vec<ExportTakenBackDecision> {
        taken_back_decisions(
            row,
            &self.relays,
            (&self.holds, &self.picks),
            proposal,
            (catalogs, |id| {
                let (name, former) = names
                    .people
                    .get(&id.to_string())
                    .cloned()
                    .unwrap_or_default();
                Some(PersonRequestPerson {
                    id: id.to_string(),
                    name,
                    former,
                })
            }),
        )
        .into_iter()
        .map(|decision| ExportTakenBackDecision {
            reason: self.verdict_reasons.get(&decision.id).cloned(),
            decision,
        })
        .collect()
    }

    fn voiders(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.relays
            .values()
            .filter_map(|relay| relay_voider(relay, &self.holds, &self.picks))
    }
}

async fn request_verdict_reasons(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    rows: &[request::Model],
    relays: &HashMap<Uuid, request_relay::Model>,
) -> Result<HashMap<Uuid, String>> {
    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "result" && row.status == "resolved")
        .filter_map(|row| row.decision_id)
        .chain(
            relays
                .values()
                .filter(|relay| {
                    matches!(
                        relay.operation.as_str(),
                        "accept_task" | "return_task" | "decline_task"
                    )
                })
                .map(|relay| relay.id),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let verdicts = TaskVerdictRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?;
    let duplicates = live_tasks(
        tx,
        verdicts
            .iter()
            .filter_map(|verdict| verdict.decline_of_task_id),
    )
    .await?;
    Ok(verdicts
        .into_iter()
        .filter_map(|verdict| {
            let reason = if verdict.verdict == "declined" {
                let target = verdict
                    .decline_of_task_id
                    .and_then(|id| duplicates.get(&id))
                    .map(|task| ParentTask::from_model(task, state.settings()));
                decline_category(
                    verdict
                        .decline_reason
                        .as_deref()
                        .and_then(|reason| TaskDeclineReason::try_from(reason).ok()),
                    target.as_ref(),
                )
            } else {
                verdict.reason
            }?;
            Some((verdict.id, reason))
        })
        .collect())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ExportTakenBackDecision {
    #[serde(flatten)]
    decision: TakenBackRequestDecision,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl ExportTakenBackDecision {
    fn write_markdown(&self, markdown: &mut String, names: &RequestNames) -> Result<()> {
        let answer = self.decision.outcome.as_str();
        let name = names
            .people
            .get(&self.decision.voided_by.id)
            .map(|(name, former)| former_person_name(name, *former));
        let line = match name {
            Some(name) => msg!("request-feed-taken-back", answer = answer, name = name),
            None => msg!("request-feed-taken-back-unnamed", answer = answer),
        };
        write!(markdown, "{line}")?;
        if let Some(reason) = &self.reason {
            write!(markdown, " — {reason}")?;
        }
        writeln!(markdown, "\n")?;
        Ok(())
    }
}

struct RequestNames {
    people: HashMap<String, (String, bool)>,
    agents: RequestAgentNames,
}

impl RequestNames {
    async fn load(
        handle: OperationHandle<'_>,
        tenant: Uuid,
        rows: &[request::Model],
        proposals: &HashMap<Uuid, Vec<KnowledgeRequestProposal>>,
        history: &ExportRequestHistory,
    ) -> Result<Self> {
        let tenant = tenant.to_string();
        let ids: Vec<Uuid> = rows
            .iter()
            .flat_map(|row| once(row.requested_by).chain(row.decided_by))
            .chain(proposals.values().flatten().filter_map(|p| p.decided_by))
            .chain(history.voiders())
            .chain(expired_voids(&history.holds, &history.picks).map(|(_, by)| by))
            .collect();
        let people = load_export_people(handle.transaction(), &tenant, ids).await?;
        let agents = request_agents(handle, &tenant, None, (rows, &HashMap::new())).await?;
        Ok(Self { people, agents })
    }

    fn person(&self, id: Uuid) -> Option<String> {
        self.people
            .get(&id.to_string())
            .map(|(name, former)| former_person_name(name, *former))
    }

    fn requester(&self, row: &request::Model) -> Option<String> {
        match row.requester_agent_id {
            Some(id) => self.agents.get(row.space_id, id).map(String::from),
            None => self.person(row.requested_by),
        }
    }

    fn former_sponsor(&self, id: Uuid) -> Option<String> {
        self.people
            .get(&id.to_string())
            .filter(|(_, former)| *former)
            .map(|(name, _)| former_person_name(name, true))
    }
}

/// An Achievement request's title starts with its goal, which its words don't name.
fn request_title(
    row: &request::Model,
    goals: &HashMap<Uuid, String>,
    catalogs: &lorebay_messages::Catalogs,
) -> String {
    if row.kind == "ownership" {
        return row
            .goal_id
            .and_then(|id| goals.get(&id))
            .cloned()
            .unwrap_or_else(|| row.kind.clone());
    }
    if erase_target(row).is_some() {
        return erase_entry_prompt();
    }
    let prompt = decode_request_prompt(row, catalogs)
        .map_or_else(|| row.kind.clone(), |decoded| decoded.text);
    match row.goal_id.and_then(|id| goals.get(&id)) {
        Some(goal) => format!("{goal}: {prompt}"),
        None => prompt,
    }
}

fn decoded_export_values(
    row: &request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<Vec<ApprovalValue>> {
    let Some(items) = row.values.as_ref().and_then(|value| {
        value
            .as_array()
            .or_else(|| value.get("values").and_then(Value::as_array))
    }) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if let Some((name, value)) = decode_approval_value_item(item, catalogs) {
            out.push(ApprovalValue {
                name: name.text,
                value: value.text,
            });
        }
    }
    Ok(out)
}

fn decoded_export_options(
    row: &request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<Value> {
    let items = row.options.as_ref()?.as_array()?;
    let decoded: Vec<Value> = items
        .iter()
        .filter_map(|item| {
            let (id, label, recommended) = decode_option_item(item, catalogs)?;
            Some(json!({
                "id": id,
                "label": label.text,
                "recommended": recommended,
            }))
        })
        .collect();
    Some(Value::Array(decoded))
}

fn request_entry_title(
    row: &request::Model,
    proposals: &[KnowledgeRequestProposal],
    goals: &HashMap<Uuid, String>,
    catalogs: &lorebay_messages::Catalogs,
) -> String {
    match (row.kind.as_str(), proposals) {
        ("knowledge", [proposal]) => format!("{} {}", proposal.entry_key, proposal.title),
        ("knowledge", _) => "Knowledge proposals".into(),
        _ => request_title(row, goals, catalogs),
    }
}

fn request_entry_people(
    row: &request::Model,
    proposals: &[KnowledgeRequestProposal],
    taken_back: &[ExportTakenBackDecision],
    names: &RequestNames,
) -> Vec<ExportPerson> {
    let decisions = taken_back
        .iter()
        .chain(proposals.iter().flat_map(|p| &p.taken_back_decisions));
    let person_ids = once(row.requested_by)
        .chain(row.decided_by)
        .chain(proposals.iter().filter_map(|p| p.decided_by))
        .chain(decisions.filter_map(|item| Uuid::parse_str(&item.decision.voided_by.id).ok()));
    build_export_people(person_ids, &names.people)
}

fn request_entry_reason(
    row: &request::Model,
    names: &RequestNames,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<Option<String>> {
    Ok(request_reason(row, |id| {
        names
            .person(id)
            .context("Not me withdrawal is missing its decider name")
    })?
    .map(|reason| reason.message(catalogs).english()))
}

fn request_entry(
    row: request::Model,
    (task_keys, goals): (&HashMap<Uuid, String>, &HashMap<Uuid, String>),
    catalogs: &lorebay_messages::Catalogs,
    (proposals, names, history): (
        &[KnowledgeRequestProposal],
        &RequestNames,
        &ExportRequestHistory,
    ),
) -> Result<Entry> {
    let values = (row.kind == "approval")
        .then(|| decoded_export_values(&row, catalogs))
        .transpose()?;
    let title = request_entry_title(&row, proposals, goals, catalogs);
    let key = row
        .number
        .map_or_else(|| row.id.to_string(), |n| format_key(KeyKind::Request, n));
    let task_key = row
        .from_task_id
        .and_then(|task| task_keys.get(&task))
        .map(String::as_str);
    let values = values.as_deref();
    let reason = request_entry_reason(&row, names, catalogs)?;
    let taken_back = if row.kind == "knowledge" {
        Vec::new()
    } else {
        history.taken_back(&row, None, names, catalogs)
    };
    let verdict_reason = row
        .decision_id
        .and_then(|id| history.verdict_reasons.get(&id))
        .filter(|_| row.kind == "result" && row.status == "resolved")
        .map(String::as_str);
    let markdown = request_markdown(
        &row,
        (&title, task_key),
        values,
        (proposals, names, &taken_back),
        (reason.as_deref(), verdict_reason, catalogs),
    )?;
    let people = request_entry_people(&row, proposals, &taken_back, names);
    let mut data = request_data(
        &row,
        (&key, &title),
        values,
        (task_key, reason.as_deref()),
        catalogs,
    );
    data["people"] = json!(people);
    request_decisions_data(&mut data, &row, proposals, &taken_back, verdict_reason);
    let parts = vec!["requests".to_owned(), row.id.to_string()];
    Ok(Entry::Text(Box::new(TextEntry {
        scopes: request_scopes(&row, task_keys, goals, proposals),
        parts,
        item: manifest_item(row.id, key, title),
        data: serde_json::to_vec_pretty(&data)?,
        markdown: Some(markdown),
        comment_target: None,
        people,
    })))
}

fn request_decisions_data(
    data: &mut Value,
    row: &request::Model,
    proposals: &[KnowledgeRequestProposal],
    taken_back: &[ExportTakenBackDecision],
    verdict_reason: Option<&str>,
) {
    data["taken_back_decisions"] = json!(taken_back);
    if !proposals.is_empty() {
        data["proposals"] = json!(proposals);
    }
    if let Some(reason) = verdict_reason {
        data["reason"] = json!(reason);
    }
    if row.status == "resolved"
        && let Some(closing) = proposals.iter().find(|proposal| {
            proposal.decision_id.is_some() && proposal.decision_id == row.decision_id
        })
    {
        data["decision"] = json!(closing.decision);
        data["reason"] = json!(closing.reason);
        data["resolution_text"] = json!(closing.text);
    }
}

fn request_scopes(
    row: &request::Model,
    task_keys: &HashMap<Uuid, String>,
    goals: &HashMap<Uuid, String>,
    proposals: &[KnowledgeRequestProposal],
) -> Vec<ExportContent> {
    once((ScopeKind::Record, row.id))
        .chain(
            row.from_task_id
                .filter(|id| task_keys.contains_key(id))
                .map(|id| (ScopeKind::Record, id)),
        )
        .chain(
            row.goal_id
                .filter(|id| goals.contains_key(id))
                .map(|id| (ScopeKind::Record, id)),
        )
        .chain(
            proposals
                .iter()
                .flat_map(KnowledgeRequestProposal::sources)
                .map(|id| (ScopeKind::Record, id)),
        )
        .map(ExportContent::from)
        .collect()
}

fn request_markdown(
    row: &request::Model,
    (title, task_key): (&str, Option<&str>),
    values: Option<&[ApprovalValue]>,
    (proposals, names, taken_back): (
        &[KnowledgeRequestProposal],
        &RequestNames,
        &[ExportTakenBackDecision],
    ),
    (reason, verdict_reason, catalogs): (Option<&str>, Option<&str>, &lorebay_messages::Catalogs),
) -> Result<String> {
    let mut markdown = format!("# {title}\n\nStatus: {}\n\n", row.status);
    if let Some(name) = names.requester(row) {
        if row.requester_agent_id.is_some()
            && let Some(sponsor) = names.former_sponsor(row.requested_by)
        {
            writeln!(
                markdown,
                "Requested by {name} (for {sponsor}) at {}.\n",
                row.created_at
            )?;
        } else {
            writeln!(markdown, "Requested by {name} at {}.\n", row.created_at)?;
        }
    }
    if let Some(task_key) = task_key {
        if row.kind == "result" {
            writeln!(
                markdown,
                "Reviews: {task_key}, result version {}\n",
                row.target_version
            )?;
        } else {
            writeln!(markdown, "From task: {task_key}\n")?;
        }
    }
    if let Some(values) = values.filter(|values| !values.is_empty()) {
        for value in values {
            writeln!(markdown, "- {}: {}", value.name, value.value)?;
        }
        writeln!(markdown)?;
    }
    if let Some(options) = decoded_export_options(row, catalogs)
        && let Some(items) = options.as_array()
        && !items.is_empty()
    {
        writeln!(markdown, "Options:\n")?;
        for label in items.iter().filter_map(|option| option["label"].as_str()) {
            writeln!(markdown, "- {label}")?;
        }
        writeln!(markdown)?;
    }
    write_request_resolution(&mut markdown, row, (verdict_reason, taken_back), catalogs)?;
    for decision in taken_back {
        decision.write_markdown(&mut markdown, names)?;
    }
    for proposal in proposals {
        proposal.write_markdown(&mut markdown, names, row)?;
    }
    write_request_end(&mut markdown, row, names, reason)?;
    Ok(markdown)
}

fn write_request_end(
    markdown: &mut String,
    row: &request::Model,
    names: &RequestNames,
    reason: Option<&str>,
) -> Result<()> {
    let Some(at) = row.decided_at else {
        return Ok(());
    };
    if matches!(row.status.as_str(), "withdrawn" | "stale") {
        let actor = row.decided_by.and_then(|id| {
            if row.cause.is_none() && row.requester_agent_id.is_some() {
                names.requester(row).or_else(|| names.person(id))
            } else {
                names.person(id)
            }
        });
        return write_closed_request(markdown, (&row.status, at), actor.as_deref(), reason);
    }
    let decider = row
        .decided_by
        .map_or_else(|| Some("the server".to_owned()), |id| names.person(id));
    match decider {
        Some(name) => writeln!(markdown, "Decided by {name} at {at}.")?,
        None => writeln!(markdown, "Decided at {at}.")?,
    }
    Ok(())
}

fn write_closed_request(
    markdown: &mut String,
    (status, at): (&str, DateTimeWithTimeZone),
    actor: Option<&str>,
    reason: Option<&str>,
) -> Result<()> {
    let at = at.to_string();
    let line = match (status, actor) {
        ("withdrawn", Some(name)) => msg!("export-request-withdrawn-by", name = name, at = at),
        ("withdrawn", None) => msg!("export-request-withdrawn-at", at = at),
        _ => msg!("export-request-closed-at", at = at),
    };
    writeln!(markdown, "{line}")?;
    if let Some(reason) = reason.filter(|reason| !reason.trim().is_empty()) {
        writeln!(
            markdown,
            "{}",
            msg!("export-request-reason", reason = reason)
        )?;
    }
    Ok(())
}

fn write_request_resolution(
    markdown: &mut String,
    row: &request::Model,
    (verdict_reason, taken_back): (Option<&str>, &[ExportTakenBackDecision]),
    catalogs: &lorebay_messages::Catalogs,
) -> Result<()> {
    if taken_back
        .iter()
        .any(|decision| Some(decision.decision.id) == row.decision_id)
    {
        return Ok(());
    }
    let decision = row
        .resolution_decision
        .as_deref()
        .filter(|_| row.status == "resolved" && row.kind != "knowledge");
    match decision {
        Some("answer_request") => {
            writeln!(markdown, "Answer: {}\n", decision_outcome(row, catalogs))?
        }
        Some(_) => {
            write!(markdown, "Decision: {}", decision_label(row))?;
            if let Some(text) = verdict_reason.or(row.resolution_text.as_deref()) {
                write!(markdown, " — {text}")?;
            }
            writeln!(markdown, "\n")?;
        }
        None => {
            if let Some(text) = &row.resolution_text {
                writeln!(markdown, "{text}\n")?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct KnowledgeRequestProposal {
    id: Uuid,
    entry_id: Uuid,
    entry_key: String,
    decision: Option<&'static str>,
    reason: Option<String>,
    decided_by: Option<Uuid>,
    decided_at: Option<DateTimeWithTimeZone>,
    #[serde(skip)]
    decision_id: Option<Uuid>,
    #[serde(skip)]
    label: Option<String>,
    #[serde(skip)]
    text: Option<String>,
    #[serde(skip)]
    title: String,
    rationale: Option<String>,
    action: String,
    new_path: Option<String>,
    new_name: Option<String>,
    new_summary: Option<String>,
    new_content: Option<String>,
    new_rule: Option<bool>,
    taken_back_decisions: Vec<ExportTakenBackDecision>,
    #[serde(skip)]
    duplicate_id: Option<Uuid>,
    status: String,
    #[serde(skip)]
    requester_agent_id: Option<Uuid>,
}

impl KnowledgeRequestProposal {
    fn from_proposal(
        proposal: proposal::Model,
        entry: Option<&knowledge::Model>,
        duplicate: Option<&knowledge::Model>,
    ) -> Option<Self> {
        let entry = entry?;
        let decision_id = proposal.decision_id.filter(|_| {
            matches!(
                proposal.status.as_str(),
                "approved" | "rejected" | "dismissed"
            ) && proposal.decided_by.is_some()
                && proposal.decided_at.is_some()
        });
        let (decision, label) = decision_id
            .map(|_| knowledge_decision_outcome(&proposal.status, None))
            .unzip();
        let reason = proposal
            .decline_reason
            .as_deref()
            .and_then(|code| DeclineReason::try_from(code).ok());
        let reason = format_decline_reason(
            reason,
            duplicate.map(|entry| entry.path.as_str()),
            proposal.reject_reason.as_deref(),
        );
        Some(
            Self::builder()
                .id(proposal.id)
                .entry_id(entry.id)
                .entry_key(format_key(KeyKind::Knowledge, entry.number))
                .decision(decision)
                .reason(reason)
                .decided_by(proposal.decided_by)
                .decided_at(proposal.decided_at)
                .decision_id(decision_id)
                .label(label)
                .title(resolved_proposal_title(&proposal, entry, None))
                .status(proposal.status)
                .requester_agent_id(proposal.requester_agent_id)
                .rationale(proposal.rationale)
                .action(proposal.action)
                .new_path(proposal.new_path)
                .new_name(proposal.new_display_name)
                .new_summary(proposal.new_summary)
                .new_content(proposal.new_content)
                .new_rule(proposal.new_rule)
                .taken_back_decisions(Vec::new())
                .text(proposal.reject_reason)
                .duplicate_id(duplicate.map(|entry| entry.id))
                .build(),
        )
    }

    fn sources(&self) -> impl Iterator<Item = Uuid> {
        [self.id, self.entry_id]
            .into_iter()
            .chain(self.duplicate_id)
    }

    fn write_markdown(
        &self,
        markdown: &mut String,
        names: &RequestNames,
        row: &request::Model,
    ) -> Result<()> {
        writeln!(markdown, "## {} {}\n", self.entry_key, self.title)?;
        if let Some(rationale) = &self.rationale {
            writeln!(markdown, "Rationale: {rationale}\n")?;
        }
        self.write_proposed_text(markdown)?;
        for decision in &self.taken_back_decisions {
            decision.write_markdown(markdown, names)?;
        }
        let standing = !self
            .taken_back_decisions
            .iter()
            .any(|decision| Some(decision.decision.id) == self.decision_id);
        if let Some((label, at)) = self
            .label
            .as_deref()
            .zip(self.decided_at)
            .filter(|_| standing)
        {
            write!(markdown, "Decision: {label}")?;
            if let Some(name) = self.decided_by.and_then(|id| names.person(id)) {
                write!(markdown, " by {name}")?;
            }
            write!(markdown, " at {at}")?;
            if let Some(reason) = &self.reason {
                write!(markdown, " — {reason}")?;
            }
            writeln!(markdown, "\n")?;
        } else if let Some(at) = self.decided_at
            && matches!(self.status.as_str(), "withdrawn" | "stale")
        {
            let actor = self.withdrawer(names, row);
            write_closed_request(
                markdown,
                (&self.status, at),
                actor.as_deref(),
                self.reason.as_deref(),
            )?;
            writeln!(markdown)?;
        }
        Ok(())
    }

    fn write_proposed_text(&self, markdown: &mut String) -> Result<()> {
        for (label, text) in [
            ("Path", &self.new_path),
            ("Name", &self.new_name),
            ("Summary", &self.new_summary),
        ] {
            if let Some(text) = text {
                writeln!(markdown, "{label}: {text}\n")?;
            }
        }
        if let Some(rule) = self.new_rule {
            writeln!(markdown, "Rule: {}\n", if rule { "yes" } else { "no" })?;
        }
        if let Some(content) = &self.new_content {
            let ticks = content
                .split(|ch| ch != '`')
                .map(str::len)
                .max()
                .unwrap_or_default();
            let fence = "`".repeat((ticks + 1).max(3));
            writeln!(markdown, "Proposed text:\n\n{fence}\n{content}\n{fence}\n")?;
        }
        Ok(())
    }

    fn withdrawer(&self, names: &RequestNames, row: &request::Model) -> Option<String> {
        let person = self.decided_by?;
        let by_agent = row.cause.is_none() || self.decided_at != row.decided_at;
        self.requester_agent_id
            .filter(|_| by_agent)
            .and_then(|id| names.agents.get(row.space_id, id).map(String::from))
            .or_else(|| names.person(person))
    }
}

async fn knowledge_request_proposals(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    rows: &[request::Model],
    history: &ExportRequestHistory,
) -> Result<HashMap<Uuid, Vec<KnowledgeRequestProposal>>> {
    let requests: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "knowledge")
        .map(|row| row.id)
        .collect();
    if requests.is_empty() {
        return Ok(HashMap::new());
    }
    let mut proposals = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .children(&requests)
        .await?;
    reopen_voided_proposals(&mut proposals, &history.holds, &history.picks)?;
    let erased = erased_export_ids(
        tx,
        ScopeKind::Record,
        proposals
            .iter()
            .flat_map(|(proposal, _)| [proposal.id, proposal.knowledge_id]),
    )
    .await?;
    let duplicates: BTreeSet<_> = proposals
        .iter()
        .filter_map(|(proposal, _)| proposal.decline_duplicate_of)
        .collect();
    let duplicates =
        duplicate_entries(state, tx, None, &duplicates.into_iter().collect::<Vec<_>>())
            .await?
            .into_iter()
            .map(|entry| (entry.id, entry))
            .collect::<HashMap<_, _>>();
    let mut decisions = HashMap::<_, Vec<_>>::new();
    for (proposal, entry) in proposals {
        let entry = entry
            .as_ref()
            .filter(|entry| !erased.contains(&proposal.id) && !erased.contains(&entry.id));
        let request = proposal.request_id;
        let duplicate = proposal
            .decline_duplicate_of
            .and_then(|id| duplicates.get(&id));
        if let Some(summary) = KnowledgeRequestProposal::from_proposal(proposal, entry, duplicate) {
            decisions.entry(request).or_default().push(summary);
        }
    }
    Ok(decisions)
}

fn request_data(
    row: &request::Model,
    (key, title): (&str, &str),
    values: Option<&[ApprovalValue]>,
    (task_key, reason): (Option<&str>, Option<&str>),
    catalogs: &lorebay_messages::Catalogs,
) -> serde_json::Value {
    let host_words = HostWordsColumn::from_row(row);
    let why = DecodedText::from_pair(row.why.as_deref(), host_words.why.as_ref(), catalogs)
        .map(|decoded| decoded.text);
    let meanwhile = DecodedText::from_pair(
        row.meanwhile.as_deref(),
        host_words.meanwhile.as_ref(),
        catalogs,
    )
    .map(|decoded| decoded.text);
    let options = decoded_export_options(row, catalogs);
    let mut data = json!({
        "id": row.id,
        "key": key,
        "kind": row.kind,
        "title": title,
        "status": row.status,
        "requested_by": row.requested_by,
        "requester_agent_id": row.requester_agent_id,
        "created_at": row.created_at,
        "reason": reason,
        "options": options,
        "why": why,
        "meanwhile": meanwhile,
        "decided_by": row.decided_by,
        "decided_at": row.decided_at,
        "decided_channel": row.decided_channel,
        "decision": row.resolution_decision,
        "resolution_option_id": row.resolution_option_id,
        "resolution_text": row.resolution_text,
    });
    if let Some(values) = values {
        data["values"] = json!(values);
    }
    if let Some(task_key) = task_key {
        data["from_task_key"] = json!(task_key);
    }
    if matches!(
        row.kind.as_str(),
        "achievement" | "blocked_goal" | "ownership" | "goal_proposal" | "goal_change" | "result"
    ) {
        data["target_version"] = json!(row.target_version);
    }
    data
}

fn space_markdown(
    title: &str,
    state: &str,
    archived_at: Option<DateTime<Utc>>,
    archived_by: Option<&str>,
) -> Result<String> {
    let mut md = format!(
        "# {title}\n\n{}\n",
        msg!("export-space-state", state = state)
    );
    if state == "archived"
        && let Some(at) = archived_at
    {
        let at = at.to_rfc3339();
        let line = match archived_by {
            Some(by) => msg!("export-space-archived-by", at = at, by = by),
            None => msg!("export-space-archived", at = at),
        };
        writeln!(md, "{line}")?;
    }
    Ok(md)
}

fn knowledge_markdown_header(
    version: i64,
    provenance: &KnowledgeProvenance,
    at: ApiTime,
) -> String {
    let mut header = String::new();
    let _ = writeln!(
        header,
        "{}",
        msg!("export-knowledge-version", version = version.to_string())
    );
    if let Some(writer) = &provenance.written_by {
        let person = former_person_name(&writer.person.name, writer.person.former);
        let line = match &writer.agent {
            Some(agent) => msg!(
                "export-knowledge-author-agent",
                agent = &agent.name,
                person = person
            ),
            None => msg!("export-knowledge-author-person", person = person),
        };
        let _ = writeln!(header, "{line}");
    }
    if let Some(approver) = &provenance.approved_by {
        let _ = writeln!(
            header,
            "{}",
            msg!(
                "export-knowledge-approver",
                person = former_person_name(&approver.name, approver.former)
            )
        );
    }
    let _ = writeln!(
        header,
        "{}",
        msg!("export-knowledge-date", at = at.0.to_rfc3339())
    );
    if let Some(put_back) = &provenance.put_back {
        let _ = writeln!(
            header,
            "{}",
            msg!("export-knowledge-put-back", line = &put_back.line)
        );
    }
    header
}

fn write_task_decisions(md: &mut String, decisions: &[DecisionItem]) -> Result<()> {
    for decision in decisions {
        writeln!(
            md,
            "{}",
            msg!("export-task-decision", choice = &decision.choice)
        )?;
        for (kind, value) in [
            ("reason", &decision.reason),
            ("alternatives", &decision.alternatives_ruled_out),
            ("dead_ends", &decision.dead_ends),
        ] {
            if let Some(text) = value.as_deref().filter(|text| !text.is_empty()) {
                let text = text.replace('\n', "\n    ");
                let line = match kind {
                    "reason" => msg!("export-task-decision-reason", text = text),
                    "alternatives" => msg!("export-task-decision-alternatives", text = text),
                    _ => msg!("export-task-decision-dead-ends", text = text),
                };
                writeln!(md, "  - {line}")?;
            }
        }
    }
    Ok(())
}

fn manifest_item(id: Uuid, key: String, title: String) -> ManifestItem {
    ManifestItem {
        id,
        key,
        token: None,
        title,
        summary: None,
        path: String::new(),
        markdown_path: None,
        version: None,
        author: None,
        approver: None,
        version_at: None,
    }
}

async fn write_text(
    archive: &mut Archive<'_>,
    paths: &mut Paths,
    root: &str,
    TextEntry {
        mut parts,
        mut item,
        data,
        markdown,
        ..
    }: TextEntry,
) -> Result<ManifestItem> {
    let name = safe_segment(&parts.pop().context("Export entry has no path")?);
    let folder = paths.folders(root, parts.iter().map(String::as_str));
    if let Some(markdown) = markdown {
        item.path = paths.unique(&folder, &format!("{name}.json"));
        let path = paths.unique(&folder, &format!("{name}.md"));
        archive.text(&path, markdown.as_bytes()).await?;
        item.markdown_path = Some(path);
    } else {
        let name = if name.ends_with(".md") {
            name
        } else {
            format!("{name}.md")
        };
        item.path = paths.unique(&folder, &name);
    }
    archive.text(&item.path, &data).await?;
    Ok(item)
}

async fn open_file(
    state: &LibraryState,
    streams: &FileStreams,
    file: &version::Model,
) -> Result<Option<(u64, ByteStream<'static>)>> {
    let scopes = version_scopes(file);
    // Earlier files can take several uploads, so check the live version just before opening it.
    let live = state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let same_version = AgentFileVersionRepository::builder()
                .connection(tx)
                .build()
                .by_id(file.id, false)
                .await?
                .is_some_and(|row| {
                    row.storage_key == file.storage_key
                        && row.erased_at.is_none()
                        && row.completed_at.is_some()
                });
            Ok::<_, anyhow::Error>(
                same_version && covering_tombstones(tx, &scopes).await?.is_empty(),
            )
        })
        .await?;
    if !live {
        return Ok(None);
    }
    let key = match streams.keys.for_read(&ScopeChain::new(scopes)?).await {
        Ok(key) => key,
        Err(StorageError::ScopeErased(_) | StorageError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let size = u64::try_from(file.size.context("Missing export file size")?)?;
    let location = version_location(
        file.storage_key
            .as_deref()
            .context("Missing export file location")?,
    )?
    .context("Invalid export file location")?;
    match content_bytes(streams, &key, &location, sealed_len(size), None).await {
        Ok(bytes) => Ok(Some((size, bytes))),
        Err(
            AgentFileError::NotFound
            | AgentFileError::VersionDeleted { .. }
            | AgentFileError::Storage(StorageError::ScopeErased(_) | StorageError::NotFound),
        ) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[derive(Default)]
struct Paths {
    used: HashSet<String>,
    folders: HashMap<(String, String), String>,
}

impl Paths {
    fn folders<'a>(&mut self, root: &str, parts: impl IntoIterator<Item = &'a str>) -> String {
        let mut folder = root.to_owned();
        for part in parts {
            folder = self.folder(&folder, part);
        }
        folder
    }

    fn folder(&mut self, parent: &str, name: &str) -> String {
        let key = (parent.to_owned(), name.to_owned());
        if let Some(path) = self.folders.get(&key) {
            return path.clone();
        }
        let path = self.unique(parent, &safe_segment(name));
        self.folders.insert(key, path.clone());
        path
    }

    fn unique(&mut self, parent: &str, name: &str) -> String {
        let prefix = if parent.is_empty() {
            String::new()
        } else {
            format!("{parent}/")
        };
        let (stem, extension) = name.rfind('.').map_or((name, ""), |dot| name.split_at(dot));
        let extension = truncate_segment(extension, 195);
        let mut number = 1_u64;
        loop {
            let suffix = if number == 1 {
                String::new()
            } else {
                format!(" ({number})")
            };
            let extension =
                shown_characters(truncate_segment(extension, 199 - suffix.len()).chars());
            let stem = shown_characters(
                truncate_segment(stem, 200 - suffix.len() - extension.len()).chars(),
            );
            let path = format!("{prefix}{stem}{suffix}{extension}");
            if self.used.insert(path.to_lowercase()) {
                return path;
            }
            number += 1;
        }
    }
}

fn safe_segment(segment: &str) -> String {
    let segment = shown_characters(segment.chars().map(|ch| {
        if matches!(ch, '/' | '\\' | ':') || ch.is_control() {
            '-'
        } else {
            ch
        }
    }));
    let segment = truncate_segment(
        segment.trim_start_matches(['.', '\u{FE0E}', '\u{FE0F}']),
        200,
    );
    let segment = shown_characters(segment.chars());
    if segment.is_empty() {
        return "_".to_owned();
    }
    segment
}

fn truncate_segment(segment: &str, bytes: usize) -> &str {
    &segment[..segment.floor_char_boundary(bytes)]
}

#[cfg(test)]
mod tests {
    use super::safe_segment;

    #[test]
    fn safe_segment_removes_hidden_characters_before_trimming_dots() {
        assert_eq!(safe_segment("a\u{202e}\u{200b}fdp.txt"), "afdp.txt");
        assert_eq!(safe_segment("\u{202e}..foo"), "foo");
        assert_eq!(safe_segment(".\u{fe0f}.bashrc"), "bashrc");
        for raw in ["\u{202e}..", ".\u{fe0f}.."] {
            assert_eq!(safe_segment(raw), "_", "{raw:?}");
        }
    }
}
