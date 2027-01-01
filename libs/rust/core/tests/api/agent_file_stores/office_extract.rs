use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AgentFile, AgentFileCompleted, AgentFileError, AgentFileName, AgentFileStore,
    AllowAll, Allowance, AttachFindingInput, AttachedFindingFile, Caller, CallerError,
    CallerResolver, CreatedTask, Entitlements, EntitlementsCapabilities, FILE_UPLOADED, FileAt,
    FileDetailBody, FileVersionState, FindingFileCheck, FreedBytes, GoalDrop, GoalVerdict,
    LibraryState, Limit, LimitSubject, NewFinding, OrgRole, PersonDetails, PersonSignInLookup,
    Preview, PursuitTarget, Refusal, RefusalKind, RemovalConfirmation, SpaceRole, StartedAgentFile,
    StorageOrigin, StoreAsk, StoreReport, TenantKind, WriteAsk, add_person, add_space_member,
    prepare_agent_file_report, read_agent_file, read_started_agent_file, read_store_render_source,
    read_task, reopen_goal, report_agent_file, set_goal, start_finding_file,
};
use lorebay_messages::Message;
use lorebay_renderer::{
    Extract, ExtractedRun, Facts, HiddenKind, PreviewKind, PreviewRenderer,
    PreviewRendererCapabilities, RenderError, RenderRequest, RenderStream, RenditionKind,
};
use lorebay_types::{Secret, Sha256};
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use super::finish_with_deliverables;
use super::previews::{dispatch_with, lapse_claim};
use super::support::{
    StoreFixture, erase_scope, make_render_jobs_for, put_as, report_as, start_named_as,
};
use super::{indexed_search_state, search};
use super::{signed_in_person, uploaded_named, version_scope};
use crate::events::eventually;
use crate::goals;
use crate::helpers;
use crate::helpers::{
    Fixture, Gates, Pause, SPACE, TIMEOUT, change_space_member_role, new_task, wait_for_events,
    with_blob_stores,
};

type Step = (
    RenderRequest,
    oneshot::Sender<Result<RenderStream, RenderError>>,
);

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
    extract_stream_with_runs(text, Vec::new())
}

fn extract_stream_with_runs(
    text: &str,
    hidden_runs: Vec<ExtractedRun>,
) -> Result<RenderStream, RenderError> {
    let mut hash = Sha256::new();
    hash.update(text.as_bytes());
    let payload = serde_json::to_vec(&Extract {
        text: text.to_owned(),
        text_sha256: hash.finish_hex(),
        hidden_runs,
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

fn signed_in_agent(fixture: &Fixture) -> Caller {
    let mut agent = fixture.agent.clone();
    agent.agent_sign_in_id = Some(Uuid::now_v7().to_string());
    agent.agent_session_key = Some("sess-1".to_owned());
    agent.channel = Some(ActorChannel::WebApi);
    agent
}

fn signed_in_person_caller(fixture: &Fixture, channel: ActorChannel) -> Caller {
    let mut person = signed_in_person(fixture);
    person.account_id = Some(Uuid::now_v7().to_string());
    person.channel = Some(channel);
    person
}

struct TestCallerResolver {
    agent: Option<Caller>,
    agent_live: AtomicBool,
    person: Mutex<Option<Caller>>,
    authority_role: Mutex<Option<OrgRole>>,
    authority_stopped: AtomicBool,
    sign_in_live: AtomicBool,
    log: Mutex<Vec<String>>,
}

impl TestCallerResolver {
    fn for_agent(agent: Caller) -> Self {
        Self {
            agent: Some(agent),
            agent_live: AtomicBool::new(true),
            person: Mutex::new(None),
            authority_role: Mutex::new(None),
            authority_stopped: AtomicBool::new(false),
            sign_in_live: AtomicBool::new(true),
            log: Mutex::new(Vec::new()),
        }
    }

    fn for_person(person: Caller, authority_role: Option<OrgRole>, sign_in_live: bool) -> Self {
        Self {
            agent: None,
            agent_live: AtomicBool::new(false),
            person: Mutex::new(Some(person)),
            authority_role: Mutex::new(authority_role),
            authority_stopped: AtomicBool::new(false),
            sign_in_live: AtomicBool::new(sign_in_live),
            log: Mutex::new(Vec::new()),
        }
    }
}

impl CallerResolver for TestCallerResolver {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn signed_in_agent_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        _: Uuid,
        _: Uuid,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        let caller = self
            .agent_live
            .load(Ordering::SeqCst)
            .then(|| self.agent.clone())
            .flatten();
        Box::pin(async move { Ok(caller) })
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
        if self.authority_stopped.load(Ordering::SeqCst) {
            return Box::pin(async { Err(CallerError::AccountStopped.into()) });
        }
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

struct RoleGatedEntitlements {
    allowed_role: OrgRole,
    calls: Arc<Mutex<Vec<Option<OrgRole>>>>,
}

impl Entitlements for RoleGatedEntitlements {
    #[expect(
        clippy::disallowed_methods,
        reason = "test policy refuses stale role before live role refresh"
    )]
    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let role = ask.caller.as_ref().and_then(|c| c.org_role);
        self.calls.lock().unwrap().push(role);
        let allowance = if role == Some(self.allowed_role) {
            Allowance::Allowed
        } else {
            Allowance::Refused(Refusal {
                kind: RefusalKind::Rule,
                code: "test.stale_role_refused",
                sentence: Message::verbatim("Stale org role refused."),
                members: Default::default(),
            })
        };
        Box::pin(async move { Ok(allowance) })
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
        EntitlementsCapabilities {
            operations: &[lorebay_core::WriteOperation::CompleteAgentFile],
            ..AllowAll.capabilities()
        }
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

fn office_state(
    fixture: &Fixture,
    previews: bool,
    report_wait: Option<Duration>,
    caller: Option<Arc<dyn CallerResolver>>,
) -> LibraryState {
    fixture.state_on(
        &fixture.database,
        Gates {
            previews,
            renderer_kinds: vec![PreviewKind::Archive, PreviewKind::Office],
            report_wait,
            caller,
            ..Gates::default()
        },
    )
}

async fn start_office(
    store: &StoreFixture,
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    name: &str,
) -> AgentFileStore {
    let file = start_named_as(store, (state, caller), task, name, 2)
        .await
        .unwrap();
    put_as(store, (caller, SPACE), &file, 0, b"PK".to_vec())
        .await
        .unwrap();
    file
}

async fn wait_grant_revoked(
    store: &StoreFixture,
    state: &LibraryState,
    store_id: &str,
    grant: &Secret<String>,
) {
    let id = Uuid::parse_str(store_id).unwrap();
    assert!(
        eventually(TIMEOUT, async || {
            read_store_render_source(state, &store.streams, id, grant)
                .await
                .unwrap()
                .is_none()
        })
        .await,
        "expected extract grant to be revoked"
    );
}

fn spawn_report(
    state: &LibraryState,
    store: &StoreFixture,
    caller: &Caller,
    file_id: &str,
) -> JoinHandle<Result<AgentFileCompleted, AgentFileError>> {
    let (state, streams, caller, id) = (
        state.clone(),
        store.streams.clone(),
        caller.clone(),
        file_id.to_owned(),
    );
    tokio::spawn(async move {
        let target = StoreReport {
            at: None,
            store: &id,
            sent: 2,
        };
        report_agent_file(&state, &streams, &caller, target).await
    })
}

async fn task_files(state: &LibraryState, caller: &Caller, task: &CreatedTask) -> Vec<AgentFile> {
    read_task(state, caller, SPACE, &task.key, None)
        .await
        .unwrap()
        .files
}

#[tokio::test]
async fn report_answers_in_progress_when_wait_is_over() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let agent = signed_in_agent(fixture);
        let resolver = Arc::new(TestCallerResolver::for_agent(agent.clone()));
        let zero_state = office_state(fixture, false, Some(Duration::ZERO), Some(resolver.clone()));
        let task = new_task(&zero_state, &agent, "Zero wait extract").await;
        let file = start_office(store, &zero_state, &agent, &task, "notes.docx").await;
        for _ in 0..2 {
            let err = report_as(store, &zero_state, (&agent, SPACE), &file, 2)
                .await
                .unwrap_err();
            assert_eq!(err.code(), "idempotency.in_progress");
        }
        let wait_state = office_state(fixture, true, None, Some(resolver));
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &wait_state, renderer).await;
        let reporting = spawn_report(&wait_state, store, &agent, &file.id);
        let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        reply
            .send(extract_stream_with_runs(
                "CleanHidden",
                vec![ExtractedRun {
                    start: 5,
                    end: 11,
                    kind: HiddenKind::HiddenStyle,
                }],
            ))
            .unwrap();
        let done = reporting.await.unwrap().unwrap();
        assert_eq!(done.agent_file.scanned, Some(true));
        let events = wait_for_events(&fixture.database, 1, |e| e.kind == FILE_UPLOADED.name)
            .await
            .unwrap();
        let actor = events.last().unwrap().actor.as_ref().unwrap();
        assert_eq!(
            actor.sign_in_id.map(|id| id.to_string()),
            agent.agent_sign_in_id
        );
        assert_eq!(actor.channel, ActorChannel::WebApi);
        make_render_jobs_for(store, &file, &[PreviewKind::Office]).await;
        let mut held = Vec::new();
        loop {
            let (request, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
            held.push(reply);
            if request.rendition_kind == RenditionKind::Text {
                assert_eq!(request.hidden_runs.len(), 1);
                assert_eq!(
                    (request.hidden_runs[0].start, request.hidden_runs[0].end),
                    (5, 11)
                );
                assert!(request.text_sha256.is_some());
                break;
            }
        }
        runner.stop().await;
    })
    .await;
}

async fn run_stale_fence_case(attempt2_secret: bool) {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let agent = signed_in_agent(fixture);
        let resolver = Arc::new(TestCallerResolver::for_agent(agent.clone()));
        let state = office_state(fixture, false, Some(Duration::ZERO), Some(resolver));
        let task = new_task(&state, &agent, "Fence extract").await;
        let file = start_office(store, &state, &agent, &task, "notes.docx").await;
        let err = report_as(store, &state, (&agent, SPACE), &file, 2)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let (req1, reply1) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        lapse_claim(fixture, &file, "extract", 1).await;
        wait_grant_revoked(store, &state, &file.id, &req1.grant).await;
        let (_req2, reply2) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        let (r1_text, r2_text) = if attempt2_secret {
            ("Clean stale attempt", "password=secret12")
        } else {
            ("password=secret12", "Clean winner")
        };
        reply1.send(extract_stream(r1_text)).unwrap();
        reply2.send(extract_stream(r2_text)).unwrap();
        if attempt2_secret {
            assert_eventually_secret(store, &state, (&agent, &task), &file).await;
        } else {
            assert_eventually_scanned(store, &state, &agent, &file).await;
        }
        runner.stop().await;
    })
    .await;
}

async fn assert_eventually_secret(
    store: &StoreFixture,
    state: &LibraryState,
    (agent, task): (&Caller, &CreatedTask),
    file: &AgentFileStore,
) {
    assert!(
        eventually(TIMEOUT, async || {
            matches!(
                report_as(store, state, (agent, SPACE), file, 2).await,
                Err(e) if e.code() == "file.secret_found"
            )
        })
        .await
    );
    assert!(task_files(state, agent, task).await.is_empty());
}

async fn assert_eventually_scanned(
    store: &StoreFixture,
    state: &LibraryState,
    agent: &Caller,
    file: &AgentFileStore,
) {
    assert!(
        eventually(TIMEOUT, async || {
            matches!(
                report_as(store, state, (agent, SPACE), file, 2).await,
                Ok(done) if done.agent_file.scanned == Some(true)
            )
        })
        .await
    );
}

#[tokio::test]
async fn extract_keeps_current_attempts_outcome_when_stale_attempt_answers() {
    run_stale_fence_case(false).await;
    run_stale_fence_case(true).await;
}

#[tokio::test]
async fn extract_ends_store_after_failed_or_lapsed_attempts() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let agent = signed_in_agent(fixture);
        let resolver = Arc::new(TestCallerResolver::for_agent(agent.clone()));
        let state = office_state(fixture, false, Some(Duration::ZERO), Some(resolver));
        let task = new_task(&state, &agent, "Lapsed extract").await;
        let file = start_office(store, &state, &agent, &task, "notes.docx").await;
        let err = report_as(store, &state, (&agent, SPACE), &file, 2)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        lapse_claim(fixture, &file, "extract", 3).await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        assert!(
            eventually(TIMEOUT, async || {
                matches!(
                    report_as(store, &state, (&agent, SPACE), &file, 2).await,
                    Err(e) if e.code() == "file.scan_unfinished"
                )
            })
            .await
        );
        assert!(rx.try_recv().is_err());
        let file = start_office(store, &state, &agent, &task, "locked.docx").await;
        assert_eq!(
            report_as(store, &state, (&agent, SPACE), &file, 2)
                .await
                .unwrap_err()
                .code(),
            "idempotency.in_progress"
        );
        for _ in 0..4 {
            let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
            reply.send(Err(RenderError::Busy)).unwrap();
        }
        for _ in 0..3 {
            let (req, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
            reply
                .send(Err(RenderError::Unrenderable {
                    reason: "password_protected".into(),
                }))
                .unwrap();
            wait_grant_revoked(store, &state, &file.id, &req.grant).await;
        }
        let error = report_as(store, &state, (&agent, SPACE), &file, 2)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "file.scan_unfinished");
        assert!(error.to_string().contains("encrypted"));
        assert!(task_files(&state, &agent, &task).await.is_empty());
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn report_answers_in_progress_when_sign_in_ends_mid_wait() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let agent = signed_in_agent(fixture);
        let resolver = Arc::new(TestCallerResolver::for_agent(agent.clone()));
        let state = office_state(fixture, false, None, Some(resolver.clone()));
        let task = new_task(&state, &agent, "Sign-in ends mid wait").await;
        let file = start_office(store, &state, &agent, &task, "notes.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let reporting = spawn_report(&state, store, &agent, &file.id);
        let (req, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        resolver.agent_live.store(false, Ordering::SeqCst);
        reply.send(extract_stream("Clean after sign-out")).unwrap();
        let err = timeout(TIMEOUT, reporting)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        wait_grant_revoked(store, &state, &file.id, &req.grant).await;
        assert!(matches!(
            read_started_agent_file(&state, &agent, &file.id).await,
            Ok(StartedAgentFile::Open(started)) if started.state == "open"
        ));
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn office_extract_deletes_job_when_version_is_erased_mid_render() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let agent = signed_in_agent(fixture);
        let resolver = Arc::new(TestCallerResolver::for_agent(agent.clone()));
        let state = office_state(fixture, false, None, Some(resolver));
        let task = new_task(&state, &agent, "Erased mid extract").await;
        let file = start_office(store, &state, &agent, &task, "notes.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let reporting = spawn_report(&state, store, &agent, &file.id);
        let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        erase_scope(store, version_scope(&file)).await;
        reply.send(extract_stream("Late text")).unwrap();
        let err = reporting.await.unwrap().unwrap_err();
        assert_eq!(err.code(), "file.version_deleted");
        assert!(task_files(&state, &agent, &task).await.is_empty());
        runner.stop().await;
    })
    .await;
}

type RoleCalls = Arc<Mutex<Vec<Option<OrgRole>>>>;

fn role_gated_dispatch(
    fixture: &Fixture,
    web: &Caller,
) -> (Arc<TestCallerResolver>, RoleCalls, LibraryState) {
    let resolver = Arc::new(TestCallerResolver::for_person(
        web.clone(),
        Some(OrgRole::Admin),
        true,
    ));
    let ent_calls = Arc::new(Mutex::new(Vec::new()));
    let ent = Arc::new(RoleGatedEntitlements {
        allowed_role: OrgRole::Admin,
        calls: ent_calls.clone(),
    });
    let dispatch_state = fixture.state_on(
        &fixture.database,
        Gates {
            previews: false,
            renderer_kinds: vec![PreviewKind::Office],
            caller: Some(resolver.clone()),
            entitlements: Some(ent),
            ..Gates::default()
        },
    );
    (resolver, ent_calls, dispatch_state)
}

#[tokio::test]
async fn person_extract_commits_draft_and_final_and_refuses_secret() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let web = signed_in_person_caller(fixture, ActorChannel::Web);
        let (resolver, ent_calls, dispatch_state) = role_gated_dispatch(fixture, &web);
        let report_state = office_state(fixture, false, None, None);
        let task = new_task(&report_state, &fixture.agent, "Person lifecycle").await;
        let file = start_office(store, &report_state, &web, &task, "web.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &dispatch_state, renderer).await;
        let reporting = spawn_report(&report_state, store, &web, &file.id);
        let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        let runs = vec![ExtractedRun {
            start: 5,
            end: 11,
            kind: HiddenKind::BackgroundColor,
        }];
        reply
            .send(extract_stream_with_runs("DraftHidden", runs))
            .unwrap();
        let done = reporting.await.unwrap().unwrap();
        assert_eq!(
            (
                done.agent_file.scanned,
                done.agent_file.state,
                done.agent_file.agent_id
            ),
            (Some(true), Some(FileVersionState::Draft), None)
        );
        assert_person_draft_settlement(
            store,
            &report_state,
            (&resolver, &ent_calls),
            (&web, &file),
        )
        .await;
        assert_person_final_and_secret(
            store,
            (&report_state, &dispatch_state),
            &resolver,
            (&task, &mut rx),
        )
        .await;
        runner.stop().await;
    })
    .await;
}

async fn assert_person_draft_settlement(
    store: &StoreFixture,
    report_state: &LibraryState,
    (resolver, ent_calls): (&Arc<TestCallerResolver>, &RoleCalls),
    (web, file): (&Caller, &AgentFileStore),
) {
    let fixture = &store.fixture;
    assert_eq!(
        *resolver.log.lock().unwrap(),
        vec![
            "signed_in",
            "lock_authority",
            "lock_authority",
            "lock_sign_in"
        ]
    );
    assert_eq!(*ent_calls.lock().unwrap(), vec![Some(OrgRole::Admin)]);
    let read = read_agent_file(
        report_state,
        &store.streams,
        &fixture.agent,
        &file.file_id,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        &read.detail,
        FileDetailBody::Live(detail) if detail.file.file.text.as_deref() == Some("Draft")
    ));
    assert_eq!(read.hidden_runs, Some(1));
    let events = wait_for_events(&fixture.database, 1, |e| e.kind == FILE_UPLOADED.name)
        .await
        .unwrap();
    let actor = events.last().unwrap().actor.as_ref().unwrap();
    assert_eq!(
        (actor.person_id.to_string(), actor.agent_id, actor.channel),
        (web.person_id.clone(), None, ActorChannel::Web)
    );
    let search_state = indexed_search_state(store, 1).await;
    let visible = search(&search_state, web, "Draft").await;
    assert_eq!(visible.items.len(), 1);
    assert_eq!(visible.items[0].files[0].file.file.id, file.file_id);
    assert!(search(&search_state, web, "Hidden").await.items.is_empty());
}

async fn assert_person_final_and_secret(
    store: &StoreFixture,
    (report_state, _dispatch_state): (&LibraryState, &LibraryState),
    resolver: &Arc<TestCallerResolver>,
    (task, rx): (&CreatedTask, &mut mpsc::UnboundedReceiver<Step>),
) {
    let fixture = &store.fixture;
    finish_with_deliverables(fixture, task).await;
    let cli = signed_in_person_caller(fixture, ActorChannel::Cli);
    *resolver.person.lock().unwrap() = Some(cli.clone());
    let final_file = start_office(store, report_state, &cli, task, "cli.docx").await;
    let reporting = spawn_report(report_state, store, &cli, &final_file.id);
    let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
    reply.send(extract_stream("Final CLI text")).unwrap();
    let done = reporting.await.unwrap().unwrap();
    assert_eq!(
        (done.agent_file.scanned, done.agent_file.state),
        (Some(true), Some(FileVersionState::Final))
    );
    let bad = start_office(store, report_state, &cli, task, "bad.docx").await;
    let bad_rep = spawn_report(report_state, store, &cli, &bad.id);
    let (_, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
    reply
        .send(extract_stream_with_runs(
            "password=secret12",
            vec![ExtractedRun {
                start: 0,
                end: 17,
                kind: HiddenKind::HiddenStyle,
            }],
        ))
        .unwrap();
    let error = bad_rep.await.unwrap().unwrap_err();
    assert_eq!(error.code(), "file.secret_found");
    assert!(error.to_string().contains("page 1"));
    assert!(!error.to_string().contains("secret12"));
    let repeat = report_as(store, report_state, (&cli, SPACE), &bad, 2)
        .await
        .unwrap_err();
    assert_eq!(repeat.code(), "file.secret_found");
}

#[tokio::test]
async fn person_extract_stops_when_sign_in_ends_or_member_demoted_mid_scan() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let web = signed_in_person_caller(fixture, ActorChannel::Web);
        let resolver = Arc::new(TestCallerResolver::for_person(
            web.clone(),
            Some(OrgRole::Member),
            false,
        ));
        let state = office_state(fixture, false, None, Some(resolver.clone()));
        let task = new_task(&state, &fixture.agent, "Locked sign-in check").await;
        let file = start_office(store, &state, &web, &task, "out.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let reporting = spawn_report(&state, store, &web, &file.id);
        let (req, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        reply.send(extract_stream("Should not publish")).unwrap();
        let err = timeout(TIMEOUT, reporting)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        wait_grant_revoked(store, &state, &file.id, &req.grant).await;
        assert!(matches!(
            read_started_agent_file(&state, &web, &file.id).await,
            Ok(StartedAgentFile::Open(started)) if started.state == "open"
        ));
        assert!(task_files(&state, &fixture.agent, &task).await.is_empty());
        runner.stop().await;
    })
    .await;
    person_demoted_mid_scan_case().await;
}

async fn join_contributor(fixture: &Fixture, username: &str) -> Caller {
    let id = Uuid::now_v7().to_string();
    let details = PersonDetails::new(username.to_owned(), username.to_owned()).unwrap();
    fixture
        .state
        .run_write(async |w| {
            add_person(w, &fixture.person.tenant_id, TenantKind::Org, &id, details).await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        username,
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let mut caller = signed_in_person_caller(fixture, ActorChannel::Web);
    caller.person_id = id;
    caller
}

async fn person_demoted_mid_scan_case() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let bob = join_contributor(fixture, "bob").await;
        let resolver = Arc::new(TestCallerResolver::for_person(
            bob.clone(),
            Some(OrgRole::Member),
            true,
        ));
        let state = office_state(fixture, false, Some(Duration::ZERO), Some(resolver));
        let task = new_task(&state, &fixture.agent, "Demoted mid scan").await;
        let file = start_office(store, &state, &bob, &task, "demoted.docx").await;
        assert_eq!(
            report_as(store, &state, (&bob, SPACE), &file, 2)
                .await
                .unwrap_err()
                .code(),
            "idempotency.in_progress"
        );
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let (req, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        change_space_member_role(&state, &fixture.person, SPACE, "bob", SpaceRole::Viewer)
            .await
            .unwrap();
        reply.send(extract_stream("Clean after demotion")).unwrap();
        wait_grant_revoked(store, &state, &file.id, &req.grant).await;
        assert!(task_files(&state, &fixture.agent, &task).await.is_empty());
        assert_eq!(
            report_as(store, &state, (&bob, SPACE), &file, 2)
                .await
                .unwrap_err()
                .code(),
            "access.role_not_allowed"
        );
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn person_extract_refuses_name_taken_before_and_during_scan() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let person = signed_in_person_caller(fixture, ActorChannel::Web);
        let pause = Pause::default();
        let paused_state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: false,
                renderer_kinds: vec![PreviewKind::Office],
                report_wait: Some(Duration::ZERO),
                before_begin: Some(pause.gate()),
                ..Gates::default()
            },
        );
        let plain_state = fixture.state_on(&fixture.database, Gates::default());
        let task = new_task(&plain_state, &fixture.agent, "Name race before").await;
        let file = start_office(store, &plain_state, &person, &task, "notes.docx").await;
        let reporting = spawn_report(&paused_state, store, &person, &file.id);
        pause.reached().await;
        uploaded_named(store, &task, "notes.docx", b"PK").await;
        pause.release();
        assert_eq!(
            reporting.await.unwrap().unwrap_err().code(),
            "file.store_name_taken"
        );
        assert!(matches!(
            read_started_agent_file(&plain_state, &person, &file.id).await,
            Ok(StartedAgentFile::Open(started)) if started.state == "open"
        ));
    })
    .await;
    person_name_taken_mid_scan_case().await;
}

async fn person_name_taken_mid_scan_case() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let person = signed_in_person_caller(fixture, ActorChannel::Web);
        let resolver = Arc::new(TestCallerResolver::for_person(
            person.clone(),
            Some(OrgRole::Member),
            true,
        ));
        let state = office_state(fixture, false, None, Some(resolver));
        let task = new_task(&state, &fixture.agent, "Name race mid scan").await;
        let p_file = start_office(store, &state, &person, &task, "deck.pptx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let p_rep = spawn_report(&state, store, &person, &p_file.id);
        let (p_req, p_reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        uploaded_named(store, &task, "deck.pptx", b"PK").await;
        p_reply.send(extract_stream("Clean person deck")).unwrap();
        assert_eq!(
            p_rep.await.unwrap().unwrap_err().code(),
            "file.store_name_taken"
        );
        wait_grant_revoked(store, &state, &p_file.id, &p_req.grant).await;
        let files = task_files(&state, &fixture.agent, &task).await;
        assert_eq!(files.len(), 1);
        assert!(files[0].agent_id.is_some());
        assert_eq!(
            report_as(store, &state, (&person, SPACE), &p_file, 2)
                .await
                .unwrap_err()
                .code(),
            "file.store_name_taken"
        );
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn fenced_person_settlement_maps_stopped_account_and_stops_extract_job() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let person = signed_in_person_caller(fixture, ActorChannel::Web);
        let resolver = Arc::new(TestCallerResolver::for_person(
            person.clone(),
            Some(OrgRole::Member),
            true,
        ));
        resolver.authority_stopped.store(true, Ordering::SeqCst);
        let state = office_state(fixture, false, None, Some(resolver));
        let task = new_task(&state, &fixture.agent, "Stopped account").await;
        let file = start_office(store, &state, &person, &task, "stop.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &state, renderer).await;
        let reporting = spawn_report(&state, store, &person, &file.id);
        let (req, reply) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        reply.send(extract_stream("Clean while stopped")).unwrap();
        let err = timeout(TIMEOUT, reporting)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(err.code(), "idempotency.in_progress");
        wait_grant_revoked(store, &state, &file.id, &req.grant).await;
        assert!(rx.try_recv().is_err());
        runner.stop().await;
    })
    .await;
}

async fn start_goal_office_store(
    store: &StoreFixture,
    state: &LibraryState,
    person: &Caller,
    name: &str,
) -> AgentFileStore {
    let attach = AttachFindingInput {
        finding: NewFinding {
            verdict: Some(GoalVerdict::Pass),
            wording_version: Some(1),
            ..NewFinding::default()
        },
        file: AttachedFindingFile {
            name: AgentFileName::try_from(name.to_owned()).unwrap(),
            size: 2,
        },
    };
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    let file = state
        .run_write(async |w| {
            start_finding_file(
                w,
                &store.streams,
                person,
                FindingFileCheck {
                    target,
                    check: "C-1",
                },
                attach.clone(),
            )
            .await
        })
        .await
        .unwrap();
    put_as(store, (person, SPACE), &file, 0, b"PK".to_vec())
        .await
        .unwrap();
    let rep = StoreReport {
        at: Some(FileAt {
            space: SPACE,
            file: &file.file_id,
        }),
        store: &file.id,
        sent: 2,
    };
    assert_eq!(
        prepare_agent_file_report(state, &store.streams, person, rep)
            .await
            .unwrap_err()
            .code(),
        "idempotency.in_progress"
    );
    file
}

async fn drop_and_reopen_goal(
    plain: &LibraryState,
    person: &Caller,
    resolver: &TestCallerResolver,
    reply1: oneshot::Sender<Result<RenderStream, RenderError>>,
) {
    let drop = GoalDrop {
        reason: "Stopped".into(),
        confirm: RemovalConfirmation::Preview,
        revision: None,
    };
    plain
        .run_write(async |w| {
            helpers::confirm_drop_goal(w, person, SPACE, "G-1", drop.clone()).await
        })
        .await
        .unwrap();
    reply1.send(extract_stream("Stale clean")).unwrap();
    assert!(
        eventually(TIMEOUT, async || {
            resolver
                .log
                .lock()
                .unwrap()
                .iter()
                .any(|s| s == "lock_sign_in")
        })
        .await
    );
    plain
        .run_write(async |w| reopen_goal(w, person, SPACE, "G-1").await)
        .await
        .unwrap();
}

#[tokio::test]
async fn goal_check_stale_attempt_does_not_end_store_on_goal_refusal() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let person = signed_in_person_caller(fixture, ActorChannel::Web);
        let resolver = Arc::new(TestCallerResolver::for_person(
            person.clone(),
            Some(OrgRole::Member),
            true,
        ));
        let zero_state = office_state(fixture, false, Some(Duration::ZERO), Some(resolver.clone()));
        let plain = fixture.state_on(&fixture.database, Gates::default());
        plain
            .run_write(async |w| set_goal(w, &fixture.person, SPACE, goals::input()).await)
            .await
            .unwrap();
        let file = start_goal_office_store(store, &zero_state, &person, "proof.docx").await;
        let (renderer, mut rx) = ScriptedRenderer::channel(vec![PreviewKind::Office]);
        let runner = dispatch_with(store, &zero_state, renderer).await;
        let (req1, reply1) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        lapse_claim(fixture, &file, "extract", 1).await;
        wait_grant_revoked(store, &zero_state, &file.id, &req1.grant).await;
        let (req2, reply2) = timeout(TIMEOUT, rx.recv()).await.unwrap().unwrap();
        drop_and_reopen_goal(&plain, &fixture.person, &resolver, reply1).await;
        let id = Uuid::parse_str(&file.id).unwrap();
        assert!(
            read_store_render_source(&zero_state, &store.streams, id, &req2.grant)
                .await
                .unwrap()
                .is_some()
        );
        assert!(matches!(
            read_started_agent_file(&zero_state, &person, &file.id).await,
            Ok(StartedAgentFile::Open(started)) if started.state == "scanning"
        ));
        reply2.send(extract_stream("Current clean")).unwrap();
        assert!(
            eventually(TIMEOUT, async || {
                matches!(
                    read_started_agent_file(&zero_state, &person, &file.id).await,
                    Ok(StartedAgentFile::Finding(_))
                )
            })
            .await
        );
        runner.stop().await;
    })
    .await;
}
