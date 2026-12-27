use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    AgentFileCompleted, AgentFileError, AgentFileStore, AllowAll, Allowance, Caller,
    CallerResolver, CreatedTask, EndAbandonedStoresJob, Entitlements, EntitlementsCapabilities,
    FileVersionState, FreedBytes, LibraryState, Limit, LimitSubject, OrgRole, PageOptions,
    PersonSignInLookup, Preview, StartedAgentFile, StorageOrigin, StoreAsk, StoreReport, WriteAsk,
    list_task_files, read_started_agent_file, report_agent_file,
};
use lorebay_renderer::{
    Extract, Facts, PreviewKind, PreviewRenderer, PreviewRendererCapabilities,
    RENDER_UNAVAILABLE_CODE, RenderError, RenderRequest, RenderStream, RendererClient,
    RenditionKind,
};
use lorebay_types::Sha256;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use super::previews::{dispatch_with, lapse_claim, make_due};
use super::support::{
    FixedClock, StoreFixture, erase_scope, make_render_jobs_for, put, put_as, report,
    start_named, start_named_as,
};
use super::{run_jobs, signed_in_person, uploaded_named, version_scope};
use crate::events::eventually;
use crate::helpers::{
    Fixture, Gates, SPACE, TIMEOUT, new_task, with_blob_stores, with_local_blob_stores,
};

type Step = (RenderRequest, oneshot::Sender<Result<RenderStream, RenderError>>);

struct ScriptedRenderer {
    kinds: Vec<PreviewKind>,
    calls: mpsc::UnboundedSender<Step>,
}

impl ScriptedRenderer {
    fn channel(kinds: Vec<PreviewKind>) -> (Self, mpsc::UnboundedReceiver<Step>) {
        let (calls, rx) = mpsc::unbounded_channel();
        (Self { kinds, calls }, rx)
    }
}

impl PreviewRenderer for ScriptedRenderer {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities {
            kinds: self.kinds.clone(),
        }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        self.kinds.clone()
    }

    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.calls.send((request.clone(), tx));
        Box::pin(async move {
            rx.await.map_err(|_| RenderError::Refused {
                code: "render.stopped".to_owned(),
            })?
        })
    }
}

fn extract_stream(text: &str) -> Result<RenderStream, RenderError> {
    let mut hash = Sha256::new();
    hash.update(text.as_bytes());
    let payload = serde_json::to_vec(&Extract {
        text: text.to_owned(),
        text_sha256: hash.finish_hex(),
        hidden_runs: Vec::new(),
        places: Some(vec![0]),
    })
    .unwrap();
    let (sender, facts) = oneshot::channel();
    let _ = sender.send(Facts::default());
    Ok(RenderStream {
        bytes: Box::pin(stream::iter([Ok(payload.into())])),
        facts,
    })
}

fn archive_stream() -> Result<RenderStream, RenderError> {
    let mut pack = lorebay_renderer::Pack::default();
    pack.part("listing", "application/json", b"{}".to_vec());
    let bytes = lorebay_renderer::write_pack(pack).unwrap();
    let (sender, facts) = oneshot::channel();
    let _ = sender.send(Facts::default());
    Ok(RenderStream {
        bytes: Box::pin(stream::iter([Ok(bytes.into())])),
        facts,
    })
}

fn office_state(fixture: &Fixture, previews: bool, report_wait: Option<Duration>) -> LibraryState {
    fixture.state_on(
        &fixture.database,
        Gates {
            previews,
            renderer_kinds: vec![PreviewKind::Archive, PreviewKind::Office],
            report_wait,
            ..Gates::default()
        },
    )
}

async fn start_office(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    name: &str,
) -> AgentFileStore {
    let file = start_named(store, state, task, name, 2).await.unwrap();
    put(store, task, &file, 0, b"PK".to_vec()).await.unwrap();
    file
}

async fn wait_scanning(store: &StoreFixture, state: &LibraryState, file: &AgentFileStore) {
    assert!(
        eventually(TIMEOUT, async || {
            matches!(
                read_started_agent_file(state, &store.fixture.agent, &file.id).await,
                Ok(StartedAgentFile::Open(started)) if started.state == "scanning"
            )
        })
        .await,
        "expected extract job to start scanning"
    );
}

#[tokio::test]
async fn office_extract_claims_before_plain_and_takes_its_own_turn() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = office_state(fixture, true, None);
        let task = new_task(&state, &fixture.agent, "Priority extract").await;
        let archive = uploaded_named(store, &task, "a.zip", b"PK").await;
        make_render_jobs_for(store, &archive, &[PreviewKind::Archive]).await;
        let file = start_office(store, &state, &task, "notes.docx").await;
        let reporting = tokio::spawn({
            let (state, streams, agent, id) = (
                state.clone(),
                store.streams.clone(),
                fixture.agent.clone(),
                file.id.clone(),
            );
            async move {
                let target = StoreReport { at: None, store: &id, sent: 2 };
                report_agent_file(&state, &streams, &agent, target).await
            }
        });
        wait_scanning(store, &state, &file).await;
        let (renderer, mut rx) =
            ScriptedRenderer::channel(vec![PreviewKind::Archive, PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let (first, reply1) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        assert_eq!(first.rendition_kind, RenditionKind::Extract);
        assert!(rx.try_recv().is_err());
        reply1.send(extract_stream("Clean notes")).unwrap();
        reporting.await.unwrap().unwrap();
        let (second, reply2) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        assert_eq!(second.rendition_kind, RenditionKind::Listing);
        reply2.send(archive_stream()).unwrap();
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn office_extract_stops_at_three_lapsed_attempts() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = office_state(fixture, false, Some(Duration::from_millis(50)));
        let task = new_task(&state, &fixture.agent, "Lapsed extract").await;
        let file = start_office(store, &state, &task, "notes.docx").await;
        let err = report(store, &state, &task, &file, 2).await.unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        lapse_claim(fixture, &file, "extract", 3).await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        assert!(
            eventually(TIMEOUT, async || {
                matches!(
                    report(store, &state, &task, &file, 2).await,
                    Err(e) if e.code() == "file.scan_unfinished"
                )
            })
            .await
        );
        assert!(rx.try_recv().is_err());
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn office_extract_deletes_job_when_version_is_erased_mid_render() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = office_state(fixture, false, None);
        let task = new_task(&state, &fixture.agent, "Erased mid extract").await;
        let file = start_office(store, &state, &task, "notes.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let reporting = tokio::spawn({
            let (state, streams, agent, id) = (
                state.clone(),
                store.streams.clone(),
                fixture.agent.clone(),
                file.id.clone(),
            );
            async move {
                let target = StoreReport { at: None, store: &id, sent: 2 };
                report_agent_file(&state, &streams, &agent, target).await
            }
        });
        let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        erase_scope(store, version_scope(&file)).await;
        reply.send(extract_stream("Late text")).unwrap();
        let err = reporting.await.unwrap().unwrap_err();
        assert_eq!(err.code(), "not_found.generic");
        let page = PageOptions::new(None, None, lorebay_http::PageSizes::default()).unwrap();
        let files = list_task_files(&state, &fixture.agent, SPACE, &task.key, page)
            .await
            .unwrap();
        assert!(files.items.is_empty());
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn office_extract_runs_when_plain_previews_fail_outage() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = office_state(fixture, true, None);
        let task = new_task(&state, &fixture.agent, "Outage extract").await;
        let archive = uploaded_named(store, &task, "a.zip", b"PK").await;
        make_render_jobs_for(store, &archive, &[PreviewKind::Archive]).await;
        let (renderer, mut rx) =
            ScriptedRenderer::channel(vec![PreviewKind::Archive, PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let (call1, r1) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        assert_eq!(call1.rendition_kind, RenditionKind::Listing);
        let unavailable = RenderError::Refused {
            code: RENDER_UNAVAILABLE_CODE.to_owned(),
        };
        r1.send(Err(unavailable)).unwrap();
        let file = start_office(store, &state, &task, "notes.docx").await;
        let reporting = tokio::spawn({
            let (state, streams, agent, id) = (
                state.clone(),
                store.streams.clone(),
                fixture.agent.clone(),
                file.id.clone(),
            );
            async move {
                let target = StoreReport { at: None, store: &id, sent: 2 };
                report_agent_file(&state, &streams, &agent, target).await
            }
        });
        let (call2, r2) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        assert_eq!(call2.rendition_kind, RenditionKind::Extract);
        r2.send(extract_stream("Clean during outage")).unwrap();
        let done = reporting.await.unwrap().unwrap();
        assert_eq!(done.agent_file.scanned, Some(true));
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn office_extract_spaces_unreached_attempts_before_ending() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = office_state(fixture, false, Some(Duration::from_millis(50)));
        let task = new_task(&state, &fixture.agent, "Unreached spacing").await;
        let file = start_office(store, &state, &task, "notes.docx").await;
        let err = report(store, &state, &task, &file, 2).await.unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let client = RendererClient::new(url.parse().unwrap(), vec![PreviewKind::Office]).unwrap();
        let runner = dispatch_with(store, &state, client).await;
        wait_extract_attempts(fixture, &file.id, 1).await;
        let (updated, due) = read_extract_due(fixture, &file.id).await;
        assert_eq!(due - updated, TimeDelta::seconds(30));
        for next in [2, 3] {
            make_due(fixture, &file).await;
            if next == 2 {
                wait_extract_attempts(fixture, &file.id, 2).await;
            }
        }
        assert!(
            eventually(TIMEOUT, async || {
                matches!(
                    report(store, &state, &task, &file, 2).await,
                    Err(e) if e.code() == "file.scan_unfinished"
                )
            })
            .await
        );
        runner.stop().await;
    })
    .await;
}

async fn wait_extract_attempts(fixture: &Fixture, version_id: &str, expected: i16) {
    let id = Uuid::parse_str(version_id).unwrap();
    assert!(
        eventually(TIMEOUT, async || {
            let row = fixture
                .database
                .query_one(
                    &Query::select()
                        .column(Alias::new("attempts"))
                        .from(Alias::new("render_job"))
                        .and_where(Expr::col(Alias::new("version_id")).eq(id))
                        .and_where(Expr::col(Alias::new("rendition_kind")).eq("extract"))
                        .to_owned(),
                )
                .await
                .unwrap();
            row.and_then(|r| r.try_get_by_index::<i16>(0).ok()) == Some(expected)
        })
        .await
    );
}

async fn read_extract_due(
    fixture: &Fixture,
    version_id: &str,
) -> (DateTime<FixedOffset>, DateTime<FixedOffset>) {
    let id = Uuid::parse_str(version_id).unwrap();
    let row = fixture
        .database
        .query_one(
            &Query::select()
                .columns([Alias::new("updated_at"), Alias::new("claimed_until")])
                .from(Alias::new("render_job"))
                .and_where(Expr::col(Alias::new("version_id")).eq(id))
                .and_where(Expr::col(Alias::new("rendition_kind")).eq("extract"))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    (row.try_get_by_index(0).unwrap(), row.try_get_by_index(1).unwrap())
}

struct FencedResolver {
    person: Mutex<Option<Caller>>,
    authority_role: Mutex<Option<OrgRole>>,
    sign_in_live: AtomicBool,
    log: Mutex<Vec<String>>,
}

impl FencedResolver {
    fn for_person(person: Caller, authority_role: Option<OrgRole>, sign_in_live: bool) -> Self {
        Self {
            person: Mutex::new(Some(person)),
            authority_role: Mutex::new(authority_role),
            sign_in_live: AtomicBool::new(sign_in_live),
            log: Mutex::new(Vec::new()),
        }
    }
}

impl CallerResolver for FencedResolver {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
    fn signed_in_person_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        self.log.lock().unwrap().push("signed_in".into());
        let person = self.person.lock().unwrap().clone();
        Box::pin(async move { Ok(person) })
    }
    fn lock_person_authority_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        self.log.lock().unwrap().push("lock_authority".into());
        let role = *self.authority_role.lock().unwrap();
        let person = self.person.lock().unwrap().as_ref().map(|p| {
            let mut updated = p.clone();
            updated.org_role = role;
            updated
        });
        Box::pin(async move { Ok(person) })
    }
    fn lock_person_sign_in_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        _: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Option<String>>>> {
        self.log.lock().unwrap().push("lock_sign_in".into());
        let live = self.sign_in_live.load(Ordering::SeqCst);
        Box::pin(async move { Ok(live.then_some(None)) })
    }
}

struct RecordingEntitlements(Arc<Mutex<Vec<String>>>);

impl Entitlements for RecordingEntitlements {
    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let role = ask.caller.as_ref().and_then(|c| c.org_role);
        self.0.lock().unwrap().push(format!("allow:{role:?}"));
        Box::pin(async { Ok(Allowance::Allowed) })
    }
    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(db, tenant, at)
    }
    fn capabilities(&self) -> EntitlementsCapabilities {
        AllowAll.capabilities()
    }
    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(db, subject)
    }
    fn preview<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        AllowAll.preview(db, ask)
    }
    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(tx, store)
    }
    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(tx, store_id, size, origin)
    }
    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        bytes: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(tx, bytes, origin)
    }
}

struct FencedRun {
    state: LibraryState,
    task: CreatedTask,
    file: AgentFileStore,
    runner: lorebay_jobs::RunningJobs,
    reply: oneshot::Sender<Result<RenderStream, RenderError>>,
    reporting: JoinHandle<Result<AgentFileCompleted, AgentFileError>>,
}

async fn begin_fenced_extract(
    store: &StoreFixture,
    resolver: Arc<FencedResolver>,
    entitlements: Option<Arc<dyn Entitlements>>,
    title: &str,
) -> FencedRun {
    let fixture = &store.fixture;
    fixture.space().await;
    let person = signed_in_person(fixture);
    let state = fixture.state_on(
        &fixture.database,
        Gates {
            previews: true,
            renderer_kinds: vec![PreviewKind::Office],
            caller: Some(resolver),
            entitlements,
            ..Gates::default()
        },
    );
    let task = new_task(&state, &fixture.agent, title).await;
    let file = start_named_as(store, (&state, &person), &task, "notes.docx", 2)
        .await
        .unwrap();
    put_as(store, (&person, SPACE), &file, 0, b"PK".to_vec())
        .await
        .unwrap();
    let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
    let runner = dispatch_with(store, &state, renderer).await;
    let reporting = tokio::spawn({
        let (state, streams, id) = (state.clone(), store.streams.clone(), file.id.clone());
        async move {
            let target = StoreReport { at: None, store: &id, sent: 2 };
            report_agent_file(&state, &streams, &person, target).await
        }
    });
    let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
    FencedRun { state, task, file, runner, reply, reporting }
}

#[tokio::test]
async fn fenced_person_extract_rechecks_authority_in_lock_order_before_host_and_retries_stale_role()
{
    with_blob_stores(async |store| {
        let person = signed_in_person(&store.fixture);
        let resolver = Arc::new(FencedResolver::for_person(person, Some(OrgRole::Admin), true));
        let ent = Arc::new(RecordingEntitlements(Arc::new(Mutex::new(Vec::new()))));
        let run = begin_fenced_extract(store, resolver.clone(), Some(ent.clone()), "Fenced").await;
        run.reply.send(extract_stream("Clean person notes")).unwrap();
        let done = run.reporting.await.unwrap().unwrap();
        assert_eq!(done.agent_file.state, Some(FileVersionState::Draft));
        let log = resolver.log.lock().unwrap().clone();
        assert_eq!(
            log,
            vec!["signed_in", "lock_authority", "lock_authority", "lock_sign_in"]
        );
        assert_eq!(ent.0.lock().unwrap().clone(), vec!["allow:Some(Admin)"]);
        run.runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn fenced_person_extract_aborts_if_sign_in_ends_before_publish() {
    with_blob_stores(async |store| {
        let person = signed_in_person(&store.fixture);
        let resolver = Arc::new(FencedResolver::for_person(person, None, false));
        let run = begin_fenced_extract(store, resolver, None, "Ended sign-in").await;
        run.reply.send(extract_stream("Should not publish")).unwrap();
        let err = run.reporting.await.unwrap().unwrap_err();
        assert_eq!(err.code(), lorebay_core::CallerError::SessionEnded.code());
        let page = PageOptions::new(None, None, lorebay_http::PageSizes::default()).unwrap();
        let files = list_task_files(&run.state, &store.fixture.agent, SPACE, &run.task.key, page)
            .await
            .unwrap();
        assert!(files.items.is_empty());
        run.runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn fenced_person_extract_rejects_expired_store_refusal_on_publish_and_cleans_up() {
    with_blob_stores(async |store| {
        let person = signed_in_person(&store.fixture);
        let resolver = Arc::new(FencedResolver::for_person(person, None, true));
        let run = begin_fenced_extract(store, resolver, None, "Expired on publish").await;
        let clock = Arc::new(FixedClock(
            SystemTime::UNIX_EPOCH + Duration::from_millis(run.file.expires_at as u64 + 1),
        ));
        let reaper = run_jobs(store, &run.state, vec![Arc::new(EndAbandonedStoresJob::new(clock))]).await;
        assert!(
            eventually(TIMEOUT, async || {
                matches!(
                    report(store, &run.state, &run.task, &run.file, 2).await,
                    Err(e) if e.code() == "file.store_ended"
                )
            })
            .await
        );
        run.reply.send(extract_stream("password=secret12")).unwrap();
        let err = run.reporting.await.unwrap().unwrap_err();
        assert_eq!(err.code(), "file.store_ended");
        let page = PageOptions::new(None, None, lorebay_http::PageSizes::default()).unwrap();
        let files = list_task_files(&run.state, &store.fixture.agent, SPACE, &run.task.key, page)
            .await
            .unwrap();
        assert!(files.items.is_empty());
        reaper.stop().await;
        run.runner.stop().await;
    })
    .await;
}
