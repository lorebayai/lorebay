use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{TimeDelta, Utc};
use futures_util::future::BoxFuture;
use futures_util::{StreamExt, stream};
use lorebay_core::{
    ActorChannel, AgentFileError, AgentFileStore, Caller, Event, FILE_VERSION_PREVIEW_CHANGED,
    FileAt, FilePreview, FileRendition, LibraryState, Position, PreviewDispatchJob, PreviewError,
    PreviewText, delete_agent_file, get_file_preview, get_file_preview_text, migrations,
    read_agent_file, read_events, read_render_source,
};
use lorebay_jobs::RunningJobs;
use lorebay_renderer::{
    ExtractedRun, Facts, HiddenKind, PAGE_TEXT_PART, Pack, PageText, PreviewKind, PreviewRenderer,
    PreviewRendererCapabilities, RenderError, RenderRequest, RenderStream, RendererClient,
    RenditionKind, write_pack,
};
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use sea_orm_migration::SchemaManager;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};
use uuid::Uuid;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::support::{
    StoreFixture, StoresRecorded, erase_scope, listing, live, make_render_jobs,
    make_render_jobs_for, names_file, put, report, start_named,
};
use super::{
    indexed_search_state, job_parts, run_jobs, run_jobs_with, run_purges, search, uploaded_named,
    version_scope, wait_for_listing,
};
use crate::events::eventually;
use crate::helpers::{
    Fixture, Gates, SPACE, TENANT_ID, TIMEOUT, new_task, now_millis, target, wait_for_events,
    wait_until_after, with_blob_stores,
};
use crate::task_claims::StepClock;

/// Makes `file`'s render jobs and runs dispatch until its text rendition is recorded.
pub(super) async fn record_text(store: &StoreFixture, file: &AgentFileStore) -> LibraryState {
    let state = released(&store.fixture);
    make_render_jobs(store, file).await;
    let runner = dispatch(store, &state).await;
    let recorded = |event: &Event| {
        is_change(event) && names_file(event, file) && event.metadata["rendition"] == "text"
    };
    wait_for_events(&store.fixture.database, 1, recorded)
        .await
        .unwrap();
    runner.stop().await;
    state
}

pub(super) async fn read_text(
    store: &StoreFixture,
    state: &LibraryState,
    file: &AgentFileStore,
) -> Result<PreviewText, PreviewError> {
    let at = FileAt {
        space: SPACE,
        file: &file.file_id,
    };
    let browser = browser(&store.fixture);
    get_file_preview_text((state, &store.streams), &browser, "team", at, "1").await
}

#[tokio::test]
async fn get_file_preview_refuses_an_erased_version() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: true,
                ..Gates::default()
            },
        );
        let task = new_task(&state, &fixture.agent, "Preview versions").await;
        let mut versions = Vec::new();
        for _ in 0..2 {
            let version = start_named(store, &state, &task, "notes.txt", 2)
                .await
                .unwrap();
            put(store, &task, &version, 0, b"ok".to_vec())
                .await
                .unwrap();
            report(store, &state, &task, &version, 2).await.unwrap();
            versions.push(version);
        }
        let browser = Caller {
            channel: Some(ActorChannel::Web),
            ..fixture.person.clone()
        };
        let at = FileAt {
            space: SPACE,
            file: &versions[0].file_id,
        };
        let first = get_file_preview(&state, &browser, "team", at.clone(), "1")
            .await
            .unwrap();
        assert_eq!(first.state, "preparing");
        erase_scope(
            store,
            Scope {
                kind: ScopeKind::Version,
                id: first.version_id,
            },
        )
        .await;
        for selected in ["1".to_owned(), first.version_id.to_string()] {
            assert!(matches!(
                get_file_preview(&state, &browser, "team", at.clone(), &selected).await,
                Err(PreviewError::File(AgentFileError::NotFound))
            ));
        }
        assert_eq!(
            get_file_preview(&state, &browser, "team", at, "2")
                .await
                .unwrap()
                .state,
            "preparing"
        );
    })
    .await;
}

#[tokio::test]
async fn dispatch_records_text_with_its_event() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = released(fixture);
        let task = new_task(&state, &fixture.agent, "Preview text").await;
        let runner = dispatch(store, &state).await;
        let file = uploaded_named(store, &task, "data.csv", b"ok").await;
        make_render_jobs(store, &file).await;
        let changes = wait_for_changes(fixture, 1).await;
        runner.stop().await;
        assert_eq!(changes.len(), 1);
        let refs = &changes[0].refs;
        let record = refs.record.as_ref().unwrap();
        assert_eq!(
            (record.id.to_string(), refs.version),
            (file.file_id.clone(), Some(1))
        );
        assert_eq!(
            Value::Object(changes[0].metadata.clone()),
            json!({"rendition": "text", "state": "ready"})
        );
        let preview = preview(&state, fixture, &file).await;
        let text = text_rendition(&preview);
        assert_eq!((text.state, text.parts), ("ready", 1));
    })
    .await;
}

#[tokio::test]
async fn dispatch_waits_while_previews_is_unreleased() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = new_task(&fixture.state, &fixture.agent, "Unreleased previews").await;
        let runner = dispatch(store, &fixture.state).await;
        let file = uploaded_named(store, &task, "notes.txt", b"ok").await;
        make_render_jobs(store, &file).await;
        // Two ticks.
        sleep(Duration::from_secs(2)).await;
        runner.stop().await;
        let preview = preview(&released(fixture), fixture, &file).await;
        assert_eq!(text_rendition(&preview).state, "preparing");
        assert!(changes(fixture).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn dispatch_records_nothing_when_version_is_erased_mid_render() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let kinds = vec![PreviewKind::Archive];
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: true,
                renderer_kinds: kinds.clone(),
                ..Gates::default()
            },
        );
        let task = new_task(&state, &fixture.agent, "Erased mid-render").await;
        let file = uploaded_named(store, &task, "archive.zip", b"PK").await;
        make_render_jobs_for(store, &file, &kinds).await;
        let (sender, mut calls) = mpsc::unbounded_channel();
        let mut parts = job_parts(store, &state);
        parts.insert::<Arc<dyn PreviewRenderer>>(Arc::new(HeldRenderer(sender)));
        let runner = run_jobs_with(store, parts, vec![Arc::new(PreviewDispatchJob)]).await;
        let (request, answer) = calls.recv().await.unwrap();
        let source = async || {
            read_render_source(&state, &store.streams, request.attempt_id, &request.grant)
                .await
                .unwrap()
        };
        assert!(source().await.is_some());
        erase_scope(store, version_scope(&file)).await;
        answer.send(()).unwrap();
        // Two ticks.
        sleep(Duration::from_secs(2)).await;
        runner.stop().await;
        assert!(changes(fixture).await.is_empty());
        assert!(source().await.is_none());
    })
    .await;
}

#[tokio::test]
async fn dispatch_keeps_job_pending_while_renderer_is_down() {
    let gateway = ResponseTemplate::new(502).set_body_raw("<html>Bad Gateway</html>", "text/html");
    let gateway = answering(gateway).await;
    let unavailable = json!({"code": "render.unavailable"});
    let sidecar = answering(ResponseTemplate::new(503).set_body_json(unavailable)).await;
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = renders_archives(fixture);
        let task = new_task(&state, &fixture.agent, "Renderer down").await;
        for (name, url) in [
            ("gateway.zip", gateway.uri()),
            ("sidecar.zip", sidecar.uri()),
            ("refused.zip", "http://127.0.0.1:1".to_owned()),
        ] {
            let file = uploaded_named(store, &task, name, b"PK").await;
            make_render_jobs_for(store, &file, &[PreviewKind::Archive]).await;
            // One more than a job's attempts.
            for _ in 0..4 {
                run_one_try(store, &state, &url).await;
                let pending = preview(&state, fixture, &file).await;
                assert_eq!(pending.state, "preparing", "{name}");
                make_due(fixture, &file).await;
            }
            let (sender, mut calls) = mpsc::unbounded_channel();
            let runner = dispatch_with(store, &state, HeldRenderer(sender)).await;
            let (_, answer) = calls.recv().await.unwrap();
            answer.send(()).unwrap();
            let recorded = |event: &Event| is_change(event) && names_file(event, &file);
            wait_for_events(&fixture.database, 1, recorded)
                .await
                .unwrap();
            runner.stop().await;
            let back = preview(&state, fixture, &file).await;
            assert_eq!(back.state, "ready", "{name}");
        }
    })
    .await;
}

#[tokio::test]
async fn dispatch_takes_plain_job_first_when_files_wait_for_renderer() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = renders_archives(fixture);
        let task = new_task(&state, &fixture.agent, "Renderer backlog").await;
        for number in 0..5 {
            let name = format!("{number}.zip");
            let archive = uploaded_named(store, &task, &name, b"PK").await;
            make_render_jobs_for(store, &archive, &[PreviewKind::Archive]).await;
        }
        let (sender, mut calls) = mpsc::unbounded_channel();
        let runner = dispatch_with(store, &state, HeldRenderer(sender)).await;
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(calls.recv().await.unwrap());
        }
        let table = uploaded_named(store, &task, "data.csv", b"ok").await;
        make_render_jobs(store, &table).await;
        let (_, answer) = held.remove(0);
        answer.send(()).unwrap();
        let recorded = |event: &Event| is_change(event) && names_file(event, &table);
        wait_for_events(&fixture.database, 1, recorded)
            .await
            .unwrap();
        let preview = preview(&state, fixture, &table).await;
        assert_eq!(text_rendition(&preview).state, "ready");
        runner.stop().await;
    })
    .await;
}

#[tokio::test]
async fn dispatch_retries_a_lapsed_attempt_and_fails_the_third() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = released(fixture);
        let task = new_task(&state, &fixture.agent, "Retry previews").await;
        let mut files = Vec::new();
        for (name, attempts) in [("lapsed.csv", 1), ("spent.csv", 3)] {
            let file = uploaded_named(store, &task, name, b"ok").await;
            make_render_jobs(store, &file).await;
            lapse_text_claim(fixture, &file, attempts).await;
            files.push(file);
        }
        let runner = dispatch(store, &state).await;
        let changes = wait_for_changes(fixture, 2).await;
        runner.stop().await;
        let recorded = preview(&state, fixture, &files[0]).await;
        assert_eq!(text_rendition(&recorded).state, "ready");
        let failed = preview(&state, fixture, &files[1]).await;
        assert_eq!(text_rendition(&failed).state, "failed");
        assert_eq!(
            (
                failed.state,
                failed.reason.as_deref(),
                failed.detail.as_deref()
            ),
            ("failed", Some("failed"), Some("preview failed"))
        );
        assert!(matches!(
            read_text(store, &state, &files[1]).await,
            Err(PreviewError::NotReady { state: "failed", reason })
                if reason.as_deref() == Some("failed")
        ));
        let mut states: Vec<_> = changes
            .iter()
            .map(|event| event.metadata["state"].as_str().unwrap())
            .collect();
        states.sort_unstable();
        assert_eq!(states, ["failed", "ready"]);
    })
    .await;
}

#[tokio::test]
async fn dispatch_records_attempts_up_to_configured_preview_tries() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let mut core = lorebay_core::Settings::default();
        core.preview_tries = 10;
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: true,
                core: Some(core),
                ..Gates::default()
            },
        );
        let task = new_task(&state, &fixture.agent, "Configured preview tries").await;
        let fourth = uploaded_named(store, &task, "fourth.csv", b"ok").await;
        make_render_jobs(store, &fourth).await;
        lapse_text_claim(fixture, &fourth, 3).await;
        let runner = dispatch(store, &state).await;
        wait_for_changes(fixture, 1).await;
        runner.stop().await;
        assert_eq!(
            text_rendition(&preview(&state, fixture, &fourth).await).state,
            "ready"
        );

        let tenth = uploaded_named(store, &task, "tenth.csv", b"ok").await;
        make_render_jobs(store, &tenth).await;
        lapse_text_claim(fixture, &tenth, 9).await;
        let runner = dispatch(store, &state).await;
        wait_for_changes(fixture, 2).await;
        runner.stop().await;
        assert_eq!(
            text_rendition(&preview(&state, fixture, &tenth).await).state,
            "ready"
        );
    })
    .await;
}

#[tokio::test]
async fn backfill_goes_on_after_a_restart() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: true,
                renderer_kinds: vec![PreviewKind::Archive],
                ..Gates::default()
            },
        );
        let task = new_task(&state, &fixture.agent, "Earlier previews").await;
        uploaded_named(store, &task, "p1.zip", b"1").await;
        // Equal completion times fall back to random ID order, which could put p1 ahead of p2.
        wait_until_after(now_millis()).await;
        for size in 2..=4 {
            uploaded_named(store, &task, &format!("p{size}.zip"), &vec![b'p'; size]).await;
        }
        let (sender, mut calls) = mpsc::unbounded_channel();
        let mut parts = job_parts(store, &state);
        parts.insert::<Arc<dyn PreviewRenderer>>(Arc::new(HeldRenderer(sender)));
        let dispatch = run_jobs_with(store, parts, vec![Arc::new(PreviewDispatchJob)]).await;
        let first_pass = backfill(store, &state).await;
        let held = [
            next_call(&mut calls).await,
            next_call(&mut calls).await,
            next_call(&mut calls).await,
        ];
        let mut sizes = held.each_ref().map(|(request, _)| request.size);
        sizes.sort_unstable();
        assert_eq!(sizes, [2, 3, 4]);
        first_pass.stop().await;
        for (_, answer) in held {
            answer.send(()).unwrap();
        }
        wait_for_changes(fixture, 3).await;
        assert!(calls.try_recv().is_err());
        let second_pass = backfill(store, &state).await;
        let (request, answer) = next_call(&mut calls).await;
        assert_eq!(request.size, 1);
        answer.send(()).unwrap();
        wait_for_changes(fixture, 4).await;
        second_pass.stop().await;
        dispatch.stop().await;
        assert!(calls.try_recv().is_err());
    })
    .await;
}

#[tokio::test]
async fn removing_a_file_purges_its_rendition_bytes() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = new_task(&fixture.state, &fixture.agent, "Purged previews").await;
        let prefix = format!("lorebay/tenants/{TENANT_ID}/renditions/");
        let deleted = uploaded_named(store, &task, "deleted.txt", b"ok").await;
        let state = record_text(store, &deleted).await;
        assert_eq!(listing(store, &prefix).await.len(), 1);
        fixture
            .state
            .run_write(async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &deleted.key).await
            })
            .await
            .unwrap();
        let runner = purge(store).await;
        wait_for_listing(store, &prefix, &[]).await;
        assert!(matches!(
            read_text(store, &state, &deleted).await,
            Err(PreviewError::File(AgentFileError::NotFound))
        ));
        runner.stop().await;

        let erased = uploaded_named(store, &task, "erased.txt", b"ok").await;
        record_text(store, &erased).await;
        assert_eq!(listing(store, &prefix).await.len(), 1);
        erase_scope(store, version_scope(&erased)).await;
        let runner = purge(store).await;
        wait_for_listing(store, &prefix, &[]).await;
        runner.stop().await;
    })
    .await;
}

fn released(fixture: &Fixture) -> LibraryState {
    fixture.state_on(
        &fixture.database,
        Gates {
            previews: true,
            ..Gates::default()
        },
    )
}

fn renders_archives(fixture: &Fixture) -> LibraryState {
    fixture.state_on(
        &fixture.database,
        Gates {
            previews: true,
            renderer_kinds: vec![PreviewKind::Archive],
            ..Gates::default()
        },
    )
}

fn browser(fixture: &Fixture) -> Caller {
    Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    }
}

async fn preview(state: &LibraryState, fixture: &Fixture, file: &AgentFileStore) -> FilePreview {
    let at = FileAt {
        space: SPACE,
        file: &file.file_id,
    };
    get_file_preview(state, &browser(fixture), "team", at, "1")
        .await
        .unwrap()
}

fn text_rendition(preview: &FilePreview) -> &FileRendition {
    preview
        .renditions
        .iter()
        .find(|rendition| rendition.kind == "text")
        .unwrap()
}

async fn dispatch(store: &StoreFixture, state: &LibraryState) -> RunningJobs {
    run_jobs(store, state, vec![Arc::new(PreviewDispatchJob)]).await
}

async fn backfill(store: &StoreFixture, state: &LibraryState) -> RunningJobs {
    let jobs = lorebay_core::jobs()
        .into_iter()
        .filter(|job| job.key() == "core.preview_backfill")
        .collect();
    run_jobs(store, state, jobs).await
}

async fn next_call(
    calls: &mut mpsc::UnboundedReceiver<(RenderRequest, oneshot::Sender<()>)>,
) -> (RenderRequest, oneshot::Sender<()>) {
    timeout(TIMEOUT, calls.recv()).await.unwrap().unwrap()
}

async fn dispatch_with(
    store: &StoreFixture,
    state: &LibraryState,
    renderer: impl PreviewRenderer + 'static,
) -> RunningJobs {
    let mut parts = job_parts(store, state);
    parts.insert::<Arc<dyn PreviewRenderer>>(Arc::new(renderer));
    run_jobs_with(store, parts, vec![Arc::new(PreviewDispatchJob)]).await
}

/// Starts dispatch afresh, as a restart clears its pause, and waits until its try at `url` has ended.
async fn run_one_try(store: &StoreFixture, state: &LibraryState, url: &str) {
    let (sender, mut calls) = mpsc::unbounded_channel();
    let client = RendererClient::new(url.parse().unwrap(), vec![PreviewKind::Archive]).unwrap();
    let runner = dispatch_with(store, state, Relay(client, sender)).await;
    let request = calls.recv().await.unwrap();
    let ended = async || {
        read_render_source(state, &store.streams, request.attempt_id, &request.grant)
            .await
            .unwrap()
            .is_none()
    };
    assert!(eventually(TIMEOUT, ended).await, "the try at {url} ends");
    runner.stop().await;
}

async fn answering(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(response)
        .mount(&server)
        .await;
    server
}

async fn purge(store: &StoreFixture) -> RunningJobs {
    // Past the delay before an erasure's purge starts.
    let clock = StepClock::at(SystemTime::now() + Duration::from_secs(10));
    let log = store.fixture.state.events().clone();
    let port = Arc::new(StoresRecorded::default());
    run_purges(store, port, log, Arc::new(clock)).await
}

async fn changes(fixture: &Fixture) -> Vec<Event> {
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    events.into_iter().filter(is_change).collect()
}

async fn wait_for_changes(fixture: &Fixture, count: usize) -> Vec<Event> {
    wait_for_events(&fixture.database, count, is_change)
        .await
        .unwrap();
    changes(fixture).await
}

fn is_change(event: &Event) -> bool {
    event.kind == FILE_VERSION_PREVIEW_CHANGED.name
}

/// Leaves the file's text job as a crashed attempt would, which no API can.
async fn lapse_text_claim(fixture: &Fixture, file: &AgentFileStore, attempts: i16) {
    let lapsed = Utc::now().fixed_offset() - TimeDelta::hours(1);
    let location = format!("lorebay/tenants/{TENANT_ID}/renditions/{}", Uuid::now_v7());
    let written = fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("render_job"))
                .value(Alias::new("attempts"), attempts)
                .value(Alias::new("attempt_id"), Uuid::now_v7())
                .value(Alias::new("location"), location)
                .value(Alias::new("grant_hash"), "0".repeat(64))
                .value(Alias::new("claimed_until"), lapsed)
                .and_where(
                    Expr::col(Alias::new("version_id")).eq(Uuid::parse_str(&file.id).unwrap()),
                )
                .and_where(Expr::col(Alias::new("rendition_kind")).eq("text"))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(written.rows_affected(), 1);
}

/// Ends the wait of the file's handed-back job, which no API can.
async fn make_due(fixture: &Fixture, file: &AgentFileStore) {
    let lapsed = Utc::now().fixed_offset() - TimeDelta::hours(1);
    let written = fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("render_job"))
                .value(Alias::new("claimed_until"), lapsed)
                .and_where(
                    Expr::col(Alias::new("version_id")).eq(Uuid::parse_str(&file.id).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(written.rows_affected(), 1);
}

/// Passes each call to a real client, and its request to the test, which a renderer that is down can't.
struct Relay(RendererClient, mpsc::UnboundedSender<RenderRequest>);

impl PreviewRenderer for Relay {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        self.0.capabilities()
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        self.0.kinds()
    }

    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        self.1.send(request.clone()).unwrap();
        self.0.render(request)
    }
}

/// An Archive renderer that answers each call once the test lets it.
struct HeldRenderer(mpsc::UnboundedSender<(RenderRequest, oneshot::Sender<()>)>);

impl PreviewRenderer for HeldRenderer {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities {
            kinds: self.kinds(),
        }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        vec![PreviewKind::Archive]
    }

    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        let (answer, answered) = oneshot::channel();
        self.0.send((request.clone(), answer)).unwrap();
        Box::pin(async move {
            answered.await.unwrap();
            let mut pack = Pack::default();
            pack.part("240", "image/webp", vec![1]);
            let (sender, facts) = oneshot::channel();
            sender.send(Facts::default()).unwrap();
            Ok(RenderStream {
                bytes: stream::iter([Ok(write_pack(pack).unwrap().into())]).boxed(),
                facts,
            })
        })
    }
}

struct FakePdfRenderer(Vec<PageText>);

impl PreviewRenderer for FakePdfRenderer {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities {
            kinds: self.kinds(),
        }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        vec![PreviewKind::Pdf]
    }

    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        let mut pack = Pack::default();
        if request.rendition_kind == RenditionKind::Pages {
            pack.part("1", "image/jpeg", vec![1]);
            pack.part(
                PAGE_TEXT_PART,
                "application/json",
                serde_json::to_vec(&self.0).unwrap(),
            );
        } else {
            pack.part("240", "image/png", vec![1]);
        }
        let (sender, facts) = oneshot::channel();
        sender
            .send(Facts {
                pages: Some(self.0.len() as u32),
                ..Facts::default()
            })
            .unwrap();
        Box::pin(async move {
            Ok(RenderStream {
                bytes: stream::iter([Ok(write_pack(pack).unwrap().into())]).boxed(),
                facts,
            })
        })
    }
}

fn cjk_pages(first_text: &str) -> Vec<PageText> {
    vec![
        PageText::builder()
            .text(first_text.to_owned())
            .unread(false)
            .build(),
        PageText::builder()
            .text("あ".to_owned())
            .unread(false)
            .build(),
        PageText::builder()
            .text("가".to_owned())
            .unread(false)
            .build(),
        PageText::builder()
            .text("Page four more hidden".to_owned())
            .unread(true)
            .hidden_runs(vec![
                ExtractedRun::builder()
                    .start(15_u64)
                    .end(21_u64)
                    .kind(HiddenKind::OffPage)
                    .build(),
            ])
            .build(),
        PageText::builder()
            .text("Wrong renderer page".to_owned())
            .unread(false)
            .build(),
    ]
}

async fn run_pdf_pages_dispatch(
    store: &StoreFixture,
    pages: Vec<PageText>,
) -> (LibraryState, AgentFileStore) {
    let fixture = &store.fixture;
    fixture.space().await;
    let state = fixture.state_on(
        &fixture.database,
        Gates {
            previews: true,
            renderer_kinds: vec![PreviewKind::Pdf],
            ..Gates::default()
        },
    );
    let task = new_task(&state, &fixture.agent, "CJK PDF preview").await;
    let pdf = include_bytes!("../../fixtures/cjk.pdf");
    let file = uploaded_named(store, &task, "cjk.pdf", pdf).await;
    make_render_jobs_for(store, &file, &[PreviewKind::Pdf]).await;
    let runner = dispatch_with(store, &state, FakePdfRenderer(pages)).await;
    let ready = |event: &Event| {
        is_change(event)
            && names_file(event, &file)
            && event.metadata["rendition"] == "pages"
            && event.metadata["state"] == "ready"
    };
    wait_for_events(&fixture.database, 1, ready).await.unwrap();
    runner.stop().await;
    (state, file)
}

#[tokio::test]
async fn dispatch_replaces_unread_pdf_pages_with_renderer_text() {
    with_blob_stores(async |store| {
        let (state, file) = run_pdf_pages_dispatch(store, cjk_pages("中文")).await;
        let read = read_agent_file(
            &state,
            &store.streams,
            &store.fixture.person,
            &file.file_id,
            None,
        )
        .await
        .unwrap();
        let text = live(read.detail).file.file.text.unwrap();
        assert_eq!(
            text,
            "中文\n\
             あ\n\
             가\n\
             [Page 4: some of its text can't be read]\nPage four more \n\
             Clean page\n"
        );
        assert_eq!(read.hidden_runs, Some(1));
    })
    .await;
}

#[tokio::test]
async fn search_files_uses_verified_pdf_visibility_on_decoded_pages() {
    with_blob_stores(async |store| {
        let mut pages = cjk_pages("中文");
        pages[3].unread = false;
        pages[4] = PageText::builder()
            .text("Clean page")
            .unread(false)
            .hidden_runs(vec![
                ExtractedRun::builder()
                    .start(0_u64)
                    .end(6_u64)
                    .kind(HiddenKind::BackgroundColor)
                    .build();
                2
            ])
            .build();
        for page in &mut pages {
            page.visibility_verified = true;
        }
        let (state, file) = run_pdf_pages_dispatch(store, pages).await;
        let person = &store.fixture.person;
        let read = read_agent_file(&state, &store.streams, person, &file.file_id, None)
            .await
            .unwrap();
        assert!(!live(read.detail).file.file.text.unwrap().contains("Clean"));
        assert_eq!(read.hidden_runs, Some(2));
        let state = indexed_search_state(store, 1).await;
        assert_eq!(search(&state, person, "中文").await.matches[0].count, 1);
        assert!(search(&state, person, "Clean").await.matches.is_empty());
    })
    .await;
}

#[tokio::test]
async fn search_files_requires_proof_from_the_pdf_renderer() {
    with_blob_stores(async |store| {
        let mut pages = cjk_pages("中文");
        pages[3].unread = false;
        pages[4].text = "Clean page".to_owned();
        let (state, file) = run_pdf_pages_dispatch(store, pages).await;
        let fixture = &store.fixture;
        let read = read_agent_file(&state, &store.streams, &fixture.person, &file.file_id, None)
            .await
            .unwrap();
        assert!(live(read.detail).file.file.text.unwrap().contains("中文"));
        let task = fixture.task("Text search control").await;
        let plain = uploaded_named(store, &task, "reading.txt", "中文".as_bytes()).await;
        let state = indexed_search_state(store, 1).await;
        let answer = search(&state, &fixture.person, "中文").await;
        assert_eq!(answer.matches.len(), 1);
        assert_eq!(answer.items[0].files[0].file.file.id, plain.file_id);
    })
    .await;
}

#[tokio::test]
async fn search_files_migration_clears_earlier_pdf_visibility() {
    with_blob_stores(async |store| {
        let mut pages = cjk_pages("中文");
        pages[3].unread = false;
        pages[4].text = "Clean page".to_owned();
        for page in &mut pages {
            page.visibility_verified = true;
        }
        let (_, pdf) = run_pdf_pages_dispatch(store, pages).await;
        let fixture = &store.fixture;
        let task = fixture.task("Text search control").await;
        let plain = uploaded_named(store, &task, "reading.txt", "中文".as_bytes()).await;
        let state = indexed_search_state(store, 2).await;
        assert_eq!(
            search(&state, &fixture.person, "中文").await.matches.len(),
            2
        );

        let tx = fixture.database.begin().await.unwrap();
        let migration = migrations()
            .into_iter()
            .find(|entry| entry.name() == "m20261201_28_reset_pdf_visibility")
            .unwrap();
        migration.up(&SchemaManager::new(&tx)).await.unwrap();
        let indexed_pdf = Query::select()
            .column(Alias::new("version_id"))
            .from(Alias::new("space_file_text"))
            .and_where(Expr::col(Alias::new("version_id")).eq(version_scope(&pdf).id))
            .to_owned();
        assert!(tx.query_one(&indexed_pdf).await.unwrap().is_none());
        tx.commit().await.unwrap();

        let answer = search(&state, &fixture.person, "中文").await;
        assert_eq!(answer.matches.len(), 1);
        assert_eq!(answer.items[0].files[0].file.file.id, plain.file_id);
    })
    .await;
}

#[tokio::test]
async fn dispatch_keeps_stored_text_when_renderer_text_holds_secret() {
    with_blob_stores(async |store| {
        let (state, file) = run_pdf_pages_dispatch(store, cjk_pages("password=secret12")).await;
        let read = read_agent_file(
            &state,
            &store.streams,
            &store.fixture.person,
            &file.file_id,
            None,
        )
        .await
        .unwrap();
        let text = live(read.detail).file.file.text.unwrap();
        assert!(!text.contains("secret12"));
        assert!(text.contains("[Page 1: its text can't be read]"));
        assert!(text.contains("Page four"));
        assert!(text.contains("Clean page"));
        assert_eq!(read.hidden_runs, Some(0));
    })
    .await;
}
