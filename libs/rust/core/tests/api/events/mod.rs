use std::slice::from_ref;

use anyhow::Result;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AgentFile, AgentFileError, AgentFileRead, AgentFileStore,
    AllowAll, Allowance, COMMENT_ADDED, COMMENT_DELETED, COMMENT_EDITED, CallContext, Caller,
    CallerPolicy, CallerResolver, Comment, CommentCall, CommentEdit, CommentError,
    CommentRecordRef, CommentReplay, CommentTarget, CreatedTask, Event, EventError, EventLog,
    EventRetentionJob, EventScopes, EventWake, FileAt, HandlerVersion, LibraryState, LinkAddress,
    NewAgentFileLink, NewComment, NotificationObjectKind, NotificationReadCandidate, OrgRole,
    PersonIdentities, Position, RecordRef, Refs, States, TaskError, WriteOperation, add_comment,
    applied_position, delete_agent_file, delete_comment, delete_task, edit_comment, event_scopes,
    finish_task, head_position, link_agent_file, list_comments, parked_events,
    prepare_comment_call, read_comment_notifications_in, read_events, read_space_file, read_task,
    record_deletion_purge_functions, remove_position, replay_comment, retire_position,
    unapplied_parks,
};
use lorebay_database::{Backend, WriteError, begin_read};
use lorebay_jobs::{InProcessLeases, LeaseKey, ProcessRole, RunMode};
use lorebay_storage::{
    ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, covering_tombstones,
    unjournaled_entries_for_tenant,
};
use lorebay_types::SystemClock;
use sea_orm::{DatabaseConnection, DatabaseTransaction};
use serde_json::Value;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::timeout;
use uuid::Uuid;

use self::harness::{
    CommitPause, CommitResult, Effect, EventsDatabase, KIND, Recorder, append,
    await_committed_events, backlog_event, event, on_both_backends, register, run, run_job, start,
    start_at, start_observed, start_observed_with, start_retention_keeping, wait_effects,
};

use super::agent_file_stores::support::StoresRecorded;
use super::helpers::{
    Fixture, Gates, RefuseRead, RefuseReadForPerson, SPACE, TestCallerResolver, add_test_comment,
    complete_registered_file, org_member, page, put, state, target, wait_for_events, with_postgres,
    with_sqlite,
};

pub(crate) use self::harness::{WAIT, eventually};

mod committed_prefix;
mod handler_database;
pub(super) mod harness;
mod moment_facts;
mod recipients;
mod registration;
mod retention_publication;
mod wake;
mod writer;
mod writer_parity;

#[tokio::test]
async fn comment_record_read_policy_and_events_sqlite() {
    with_sqlite(async |fixture, _| assert_comment_policy_and_events(fixture).await).await;
}

#[tokio::test]
async fn comment_record_read_policy_and_events_postgres() {
    with_postgres(assert_comment_policy_and_events).await;
}

async fn assert_comment_policy_and_events(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Review reconciliation").await;
    let file = link_test_file(fixture, &task).await;
    fixture
        .state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(&task), super::ended()).await
        })
        .await
        .unwrap();
    let thread = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::Result(&task.key),
    };
    assert_refused_read(fixture, thread).await;
    let (row, recipients) = assert_mention_writes(fixture, thread).await;
    let ids = prepare_comment_call(
        &fixture.state,
        &fixture.person,
        CommentCall {
            target: thread,
            operation: WriteOperation::DeleteComment,
            number: Some(row.number),
        },
    )
    .await
    .unwrap();
    fixture
        .state
        .run_write(async |write| delete_comment(write, &fixture.person, thread, &ids).await)
        .await
        .unwrap();
    assert_comment_events(fixture, &row, recipients).await;
    let file_read = comment_candidate(fixture, CommentRecordRef::File(&file.key)).await;
    assert_file_mention_sign_ins(fixture, &file_read).await;
    let task_read = comment_candidate(fixture, CommentRecordRef::Result(&task.key)).await;
    assert_deletion_replay(fixture).await;
    assert_deletion_tombstones(fixture, &task, &file, ids.record_id, [file_read, task_read]).await;
}

async fn comment_candidate(
    fixture: &Fixture,
    record: CommentRecordRef<'_>,
) -> NotificationReadCandidate {
    let comment = add_test_comment(
        fixture,
        CommentTarget {
            space: SPACE,
            record,
        },
    )
    .await;
    let matches = |event: &Event| {
        event.kind == "comment.added"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == comment.id)
    };
    let event = wait_for_events(&fixture.database, 1, matches)
        .await
        .unwrap()
        .into_iter()
        .find(matches)
        .unwrap();
    let outer = event.refs.outermost.unwrap();
    NotificationReadCandidate::builder()
        .id(comment.id)
        .agent_id(None)
        .event_id(Some(event.id))
        .kind(NotificationObjectKind::Notice)
        .refs(vec![("comment".into(), comment.id), (outer.kind, outer.id)])
        .space_id(event.refs.space_id)
        .type_key("comments.mentioned")
        .build()
}

async fn assert_file_mention_sign_ins(fixture: &Fixture, candidate: &NotificationReadCandidate) {
    let tx = begin_read(&fixture.database).await.unwrap();
    let cli = Uuid::now_v7().to_string();
    for (sign_in, visible) in [(Uuid::now_v7().to_string(), true), (cli.clone(), false)] {
        let caller = Caller {
            person_sign_in_id: Some(sign_in),
            ..fixture.person.clone()
        };
        let got = read_comment_notifications_in(
            &tx,
            &caller,
            &RefuseSignIn(&cli),
            (&"https://lorebay.example.com/".parse().unwrap(), true),
            from_ref(candidate),
        )
        .await
        .unwrap();
        assert_eq!(
            got.contains_key(&candidate.id),
            visible,
            "The file policy applies to this sign-in"
        );
    }
}

struct RefuseSignIn<'a>(&'a str);

impl CallerPolicy for RefuseSignIn<'_> {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if call.caller.person_sign_in_id.as_deref() == Some(self.0) {
            return Box::pin(async move {
                RefuseRead {
                    operation: "get_file",
                    space_id: None,
                }
                .allow(tx, call)
                .await
            });
        }
        AllowAll.allow(tx, call)
    }
}

async fn link_test_file(fixture: &Fixture, task: &CreatedTask) -> AgentFile {
    fixture
        .state
        .run_write(async |write| {
            link_agent_file(
                write,
                &fixture.agent,
                target(task),
                NewAgentFileLink::builder()
                    .address(
                        LinkAddress::try_from("https://example.com/report".to_owned()).unwrap(),
                    )
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .file
}

async fn assert_deletion_replay(fixture: &Fixture) {
    let task = fixture.task("Replay deletions").await;
    let file = store_replay_file(fixture, &task).await;
    let deliverable = store_replay_file(fixture, &task).await;
    let entitlements = Arc::new(StoresRecorded::default());
    let state = &fixture.state;
    let person = &fixture.person;
    let tenant = person.tenant_id.parse().unwrap();
    let tx = fixture.runtime.begin_write().await.unwrap();
    state
        .run_write_in_transaction(&tx, async |write| {
            delete_agent_file(write, person, target(&task), &file.key).await
        })
        .await
        .unwrap();
    state
        .run_write_in_transaction(&tx, async |write| {
            delete_task(write, person, target(&task)).await
        })
        .await
        .unwrap();
    let file_parts = deletion_replay_parts(&tx, tenant, ScopeKind::File).await;
    let task_parts = deletion_replay_parts(&tx, tenant, ScopeKind::Record).await;
    tx.rollback().await.unwrap();

    read_replayed_file(fixture, &file.key).await.unwrap();
    read_task(state, person, SPACE, &task.key, None)
        .await
        .unwrap();
    await_committed_uploads(fixture, &deliverable.file_id).await;
    let before = head_position(&fixture.database).await.unwrap();
    replay_deletion_parts(fixture, ScopeKind::File, &file_parts, entitlements.clone()).await;
    assert!(matches!(
        read_replayed_file(fixture, &file.key).await,
        Err(AgentFileError::NotFound)
    ));
    read_task(state, person, SPACE, &task.key, None)
        .await
        .unwrap();
    replay_deletion_parts(
        fixture,
        ScopeKind::Record,
        &task_parts,
        entitlements.clone(),
    )
    .await;
    assert!(matches!(
        read_task(state, person, SPACE, &task.key, None).await,
        Err(TaskError::NotFound)
    ));
    let released: Vec<_> = entitlements
        .freed
        .lock()
        .unwrap()
        .iter()
        .map(|row| row.id.to_string())
        .collect();
    assert_eq!(released, [file.id, deliverable.id]);
    assert_eq!(head_position(&fixture.database).await.unwrap(), before);
}

// Another scenario's transaction on the shared Postgres server can hold back the committed prefix.
async fn await_committed_uploads(fixture: &Fixture, file_id: &str) {
    let uploaded = |event: &Event| {
        event.kind == "file.uploaded"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == file_id)
    };
    wait_for_events(&fixture.database, 2, uploaded)
        .await
        .unwrap();
}

async fn read_replayed_file(
    fixture: &Fixture,
    file: &str,
) -> Result<AgentFileRead, AgentFileError> {
    read_space_file(
        &fixture.state,
        &fixture.streams,
        &fixture.person,
        FileAt { space: SPACE, file },
        None,
    )
    .await
}

async fn store_replay_file(fixture: &Fixture, task: &CreatedTask) -> AgentFileStore {
    let store =
        super::helpers::register(&fixture.state, &fixture.streams, &fixture.agent, task).await;
    put(fixture, &store, b"result").await;
    complete_registered_file(&fixture.state, &fixture.streams, &fixture.agent, &store).await;
    store
}

async fn deletion_replay_parts(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    kind: ScopeKind,
) -> ErasureParts {
    let [(_, parts)] = <[_; 1]>::try_from(
        unjournaled_entries_for_tenant(tx, tenant, kind)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(parts.len(), 1);
    parts
}

async fn replay_deletion_parts(
    fixture: &Fixture,
    kind: ScopeKind,
    parts: &ErasureParts,
    entitlements: Arc<StoresRecorded>,
) {
    let function = record_deletion_purge_functions(entitlements)
        .into_iter()
        .find(|f| f.scope_kind() == kind && f.cause() == ErasureCause::Deletion)
        .unwrap();
    let part = &parts[function.name()];
    fixture
        .runtime
        .write(async |tx| {
            function.replay(tx, part).await?;
            function.replay(tx, part).await
        })
        .await
        .unwrap();
}

async fn assert_comment_events(fixture: &Fixture, row: &Comment, [added, edited]: [Uuid; 2]) {
    let kinds = [
        COMMENT_ADDED.name,
        COMMENT_EDITED.name,
        COMMENT_DELETED.name,
    ];
    let is_comment = |event: &Event| kinds.contains(&event.kind.as_str());
    let events = wait_for_events(&fixture.database, 3, is_comment)
        .await
        .unwrap();
    let events: Vec<_> = events.iter().filter(|event| is_comment(event)).collect();
    assert_eq!(
        events
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        kinds
    );
    for (event, recipients) in events
        .into_iter()
        .zip([from_ref(&added), from_ref(&edited), &[]])
    {
        assert_eq!(event.refs.record.as_ref().unwrap().id, row.id);
        assert_eq!(event.recipients, recipients);
        assert!(event.metadata.get("body").is_none());
        assert!(event.metadata.get("recipients").is_none());
    }
}

async fn assert_deletion_tombstones(
    fixture: &Fixture,
    task: &CreatedTask,
    file: &AgentFile,
    task_id: Uuid,
    candidates: [NotificationReadCandidate; 2],
) {
    assert_mention_count(fixture, &candidates, 2).await;
    fixture
        .state
        .run_write(async |write| {
            delete_agent_file(write, &fixture.person, target(task), &file.key).await
        })
        .await
        .unwrap();
    assert_mention_count(fixture, &candidates, 1).await;
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    assert_mention_count(fixture, &candidates, 0).await;
    let scopes = [
        Scope {
            kind: ScopeKind::File,
            id: file.id.parse().unwrap(),
        },
        Scope {
            kind: ScopeKind::Record,
            id: task_id,
        },
    ];
    let tombstones = covering_tombstones(&fixture.database, &scopes)
        .await
        .unwrap();
    let journal = fixture.personal_context_erasure.entries();
    assert_eq!(tombstones.len(), scopes.len());
    for tombstone in tombstones {
        assert_eq!(tombstone.cause, ErasureCause::Deletion);
        assert_eq!(tombstone.class, PurgeClass::Hour);
        assert!(
            journal
                .iter()
                .any(|entry| entry.tombstone_ids.contains(&tombstone.id))
        );
    }
}

async fn assert_mention_count(
    fixture: &Fixture,
    candidates: &[NotificationReadCandidate],
    expected: usize,
) {
    let tx = begin_read(&fixture.database).await.unwrap();
    let reads = read_comment_notifications_in(
        &tx,
        &fixture.person,
        &AllowAll,
        (&"https://lorebay.example.com/".parse().unwrap(), true),
        candidates,
    )
    .await
    .unwrap();
    assert_eq!(
        reads.len(),
        expected,
        "A delete immediately hides the record's mentions"
    );
}

struct MentionIdentities {
    people: PersonIdentities,
    reads: AtomicUsize,
}

impl CallerResolver for MentionIdentities {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn person_identities_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        ids: &'a [Uuid],
    ) -> BoxFuture<'a, anyhow::Result<PersonIdentities>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            Ok(ids
                .iter()
                .filter_map(|id| Some((*id, *self.people.get(id)?)))
                .collect())
        })
    }
}

async fn assert_mention_writes(
    fixture: &Fixture,
    target: CommentTarget<'_>,
) -> (Comment, [Uuid; 2]) {
    let [allowed, refused, unlinked, added] = mention_people(fixture).await;
    let identities = Arc::new(MentionIdentities {
        people: [allowed, refused, added]
            .into_iter()
            .map(|id| (id, (Uuid::now_v7(), Some(OrgRole::Member))))
            .collect(),
        reads: AtomicUsize::new(0),
    });
    let policy = Arc::new(RefuseReadForPerson {
        person: refused.to_string(),
        refuse: RefuseRead {
            operation: "get_task",
            space_id: None,
        },
        batch_sizes: Default::default(),
    });
    let (connection, lookups) = observe_comment_queries(fixture.database.clone());
    let state = state(
        connection,
        Gates {
            caller: Some(identities.clone()),
            caller_policy: Some(policy.clone()),
            ..Gates::default()
        },
    );
    let person = &fixture.person;
    let initial = "@IVY @ivy @Ivy @ivy @sam @ivy.com @ivy_x foo@ivy";
    let row = add_mention_comment(&state, person, target, initial, &lookups).await;
    assert_eq!(
        row.mentions
            .iter()
            .map(|person| person.id)
            .collect::<Vec<_>>(),
        [allowed, refused, unlinked]
    );
    assert_eq!(
        row.body.as_deref().unwrap(),
        format!(
            "@IVY @{{person:{allowed}}} @{{person:{refused}}} @{{person:{allowed}}} @{{person:{unlinked}}} @ivy.com @ivy_x foo@ivy"
        )
    );
    assert_eq!(*policy.batch_sizes.lock().unwrap(), [2, 2]);
    edit_and_replay(&state, person, target, &row, format!("{initial} @FERN")).await;
    assert_eq!(*policy.batch_sizes.lock().unwrap(), [2, 2, 1, 1]);
    assert_eq!(identities.reads.load(Ordering::Relaxed), 2);
    (row, [allowed, added])
}

async fn mention_people(fixture: &Fixture) -> [Uuid; 4] {
    let resolver = TestCallerResolver::default();
    let mut ids = [Uuid::nil(); 4];
    for (id, username) in ids.iter_mut().zip(["ivy", "Ivy", "sam", "fern"]) {
        let (_, person) = org_member(
            &fixture.state,
            &resolver,
            &fixture.person,
            username,
            &[SPACE],
        )
        .await;
        *id = person.parse().unwrap();
    }
    ids
}

async fn add_mention_comment(
    state: &LibraryState,
    person: &Caller,
    target: CommentTarget<'_>,
    initial: &str,
    lookups: &AtomicUsize,
) -> Comment {
    let expected = prepare_comment_call(
        state,
        person,
        CommentCall {
            target,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    assert_pre_scan(state, person, target, &expected, lookups).await;
    state
        .run_write(async |write| {
            add_comment(
                write,
                person,
                target,
                NewComment::builder().body(initial).build(),
                &expected,
            )
            .await
        })
        .await
        .unwrap()
        .comment
}

async fn assert_pre_scan(
    state: &LibraryState,
    person: &Caller,
    target: CommentTarget<'_>,
    expected: &lorebay_core::CommentCallIds,
    lookups: &AtomicUsize,
) {
    let mut queries = Vec::new();
    for (body, error) in [
        (" ".to_owned(), CommentError::Blank),
        (
            "word".repeat(1251),
            CommentError::TooLong {
                actual: 5004,
                limit: 5_000,
            },
        ),
        (
            "@bo ".repeat(1251),
            CommentError::TooLong {
                actual: 5004,
                limit: 5_000,
            },
        ),
    ] {
        let before = lookups.load(Ordering::Relaxed);
        let rejected = state
            .run_write(async |write| {
                add_comment(
                    write,
                    person,
                    target,
                    NewComment::builder().body(body).build(),
                    expected,
                )
                .await
            })
            .await;
        assert_eq!(rejected.unwrap_err().to_string(), error.to_string());
        queries.push(lookups.load(Ordering::Relaxed) - before);
    }
    let [blank, plain, handles] = <[usize; 3]>::try_from(queries).unwrap();
    assert!(
        blank > 0,
        "the baseline includes the membership access check"
    );
    assert_eq!(
        [plain, handles],
        [blank; 2],
        "oversized bodies need only the access lookups shared with blank bodies"
    );
}

fn observe_comment_queries(
    mut connection: DatabaseConnection,
) -> (DatabaseConnection, Arc<AtomicUsize>) {
    let lookups = Arc::new(AtomicUsize::new(0));
    let count = lookups.clone();
    connection.set_metric_callback(move |info| {
        let sql = &info.statement.sql;
        if sql.contains("\"member\"") || sql.contains("\"space_person\"") {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    (connection, lookups)
}

async fn assert_refused_read(fixture: &Fixture, thread: CommentTarget<'_>) {
    let ids = prepare_comment_call(
        &fixture.state,
        &fixture.person,
        CommentCall {
            target: thread,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    let refused = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_task",
            space_id: None,
        })),
        ..Gates::default()
    });
    let person = &fixture.person;
    assert!(matches!(
        list_comments(&refused, person, thread, page()).await,
        Err(CommentError::NotFound)
    ));
    assert!(matches!(
        refused
            .run_write(async |write| {
                add_comment(
                    write,
                    person,
                    thread,
                    NewComment::builder()
                        .body("Keep the reconciliation.")
                        .build(),
                    &ids,
                )
                .await
            })
            .await,
        Err(CommentError::NotFound)
    ));
}

async fn edit_and_replay(
    state: &LibraryState,
    person: &Caller,
    thread: CommentTarget<'_>,
    row: &Comment,
    body: String,
) {
    let ids = prepare_comment_call(
        state,
        person,
        CommentCall {
            target: thread,
            operation: WriteOperation::EditComment,
            number: Some(row.number),
        },
    )
    .await
    .unwrap();
    let edit = CommentEdit {
        number: row.number,
        body,
    };
    let changed = state
        .run_write(async |write| edit_comment(write, person, thread, edit.clone(), &ids).await)
        .await
        .unwrap()
        .comment;
    let identical = state
        .run_write(async |write| edit_comment(write, person, thread, edit.clone(), &ids).await)
        .await
        .unwrap()
        .comment;
    assert_eq!(identical.edited_at, changed.edited_at);
    let replayed = replay_comment(
        state,
        person,
        CommentReplay {
            target: thread,
            operation: WriteOperation::AddComment,
            comment_id: row.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(replayed.body, changed.body);
    assert_eq!(replayed.mentions.last().unwrap().username, "fern");
}

#[tokio::test(flavor = "multi_thread")]
async fn append_rejects_ambiguous_scopes_and_rolls_back_the_write() {
    on_both_backends(async |db| {
        let consumer = Arc::new(Recorder::new("scope_validation", 913));
        let log = EventLog::new(vec![consumer], EventWake::default());
        let [account, tenant] = accepted_events();
        let mut no_scope = tenant.clone();
        no_scope.id = Uuid::now_v7();
        no_scope.tenant_id = None;
        let mut two_scopes = no_scope.clone();
        two_scopes.id = Uuid::now_v7();
        two_scopes.tenant_id = tenant.tenant_id;
        two_scopes.account_id = account.account_id;

        for invalid in [no_scope, two_scopes] {
            let batch = [invalid, tenant.clone()];
            let result = db.database.write(async |tx| {
                log.append(tx, from_ref(&account)).await?;
                log.append(tx, &batch).await
            }).await;
            assert!(
                matches!(result, Err(WriteError::Operation(EventError::Database(error)))
                    if error.to_string().contains("event_tenant_id_account_id_check")),
                "each event needs exactly one owner even when its batch also contains a valid event"
            );
            let stored = read_events(db.database.connection(), Position::START, 10)
                .await
                .unwrap();
            assert!(
                stored.is_empty() && applied(db, "in_write").await.is_empty(),
                "the invalid batch rolls back an earlier append and consumer effects in the same write"
            );
        }

        let valid = [account, tenant];
        append(&db.database, &log, &valid).await.unwrap();
        await_committed_events(db, &ids(&valid)).await;
        assert!(
            applied(db, "in_write").await == ids(&valid),
            "account and tenant events can share a batch and both reach the in-write consumer"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deliveries_carry_assigned_log_positions() {
    on_both_backends(async |db| {
        let consumer = Arc::new(Recorder::new("positioned", 901));
        register(db, consumer.clone()).await;
        let log = EventLog::new(vec![consumer.clone()], EventWake::default());
        let occurred_at = DateTime::from_timestamp(Utc::now().timestamp(), 123_456_789).unwrap();
        let events = [event(KIND, occurred_at), event(KIND, occurred_at)];
        append(&db.database, &log, &events).await.unwrap();

        let in_write = db.effects("in_write").await.unwrap();
        assert!(
            in_write.len() == 2
                && in_write[0].position > Position::START
                && in_write[0].position < in_write[1].position,
            "in-write delivery carries distinct assigned positions in append order"
        );
        assert!(
            in_write
                .iter()
                .map(|effect| effect.event_id)
                .eq(ids(&events)),
            "in-write positions are attached to the original event identities"
        );
        let xid = in_write[0].position.xid;
        assert!(
            match db.database.backend() {
                Backend::Postgres => xid > 0 && xid == in_write[1].position.xid,
                Backend::Sqlite => xid == 0 && in_write[1].position.xid == 0,
            },
            "both deliveries from one append share the backend's transaction coordinate"
        );
        let connection = db.database.connection();
        assert!(
            eventually(WAIT, async || {
                read_events(connection, Position::START, 10)
                    .await
                    .is_ok_and(|stored| {
                        in_write
                            .iter()
                            .map(|effect| (effect.event_id, effect.position))
                            .eq(stored.iter().map(|event| (event.id, event.position)))
                    })
            })
            .await,
            "in-write positions identify the same events in the committed log"
        );
        let running = start(db, consumer.clone()).await;
        assert!(
            wait_effects(db, consumer.observer, 2).await,
            "the log handler sees both appended events"
        );
        running.stop().await;
        assert!(
            db.effects(consumer.observer).await.unwrap() == in_write,
            "log and in-write delivery agree on identity, position and stored time for submicrosecond inputs"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_retention_keeps_every_event_a_consumer_has_not_applied() {
    on_both_backends(async |db| {
        let log = empty_log();
        let aged = Utc::now() - TimeDelta::days(100);
        let background: Vec<_> = (0..150).map(|_| event(KIND, aged)).collect();
        append(&db.database, &log, &background).await.unwrap();
        await_committed_events(db, &ids(&background)).await;
        let consumer = Arc::new(Recorder::new("retention_floor", 902));
        register(db, consumer).await;

        let mut pending: Vec<_> = (0..50).map(|_| event(KIND, aged)).collect();
        pending.push(event(KIND, Utc::now()));
        append(&db.database, &log, &pending).await.unwrap();
        let expected = [background.last().unwrap().id].into_iter().chain(ids(&pending)).collect::<Vec<_>>();
        let running = run_job(db, Arc::new(EventRetentionJob::new(Arc::new(SystemClock)))).await;
        assert!(
            eventually(WAIT, async || {
                read_events(db.database.connection(), Position::START, 1_000)
                    .await
                    .is_ok_and(|stored| ids(&stored) == expected)
            }).await,
            "retention removes old history and keeps the floor event, the backlog and the recent event"
        );
        running.stop().await;
    }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_retention_deletes_events_older_than_history_changes() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let events = [31, 29].map(|days| event(KIND, now - TimeDelta::days(days)));
        append(&db.database, &empty_log(), &events).await.unwrap();
        await_committed_events(db, &ids(&events)).await;
        let month = Duration::from_secs(30 * 86_400);
        let running = start_retention_keeping(db, month).await;
        assert!(
            eventually(WAIT, async || {
                read_events(db.database.connection(), Position::START, 10)
                    .await
                    .is_ok_and(|stored| ids(&stored) == [events[1].id])
            })
            .await,
            "history.changes of 30d deletes the event 31 days old and keeps the one 29 days old"
        );
        running.stop().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_event_is_parked_and_the_consumer_moves_on() {
    on_both_backends(async |db| {
        let events = [
            event(KIND, Utc::now()),
            event(KIND, Utc::now()),
            event(KIND, Utc::now()),
        ];
        let failing_id = events[1].id;
        let consumer = Arc::new(Recorder {
            check_apply: Arc::new(move |event| {
                anyhow::ensure!(event.id != failing_id, "apply failure");
                Ok(())
            }),
            ..Recorder::new("parks_failures", 903)
        });
        register(db, consumer.clone()).await;
        append(&db.database, &empty_log(), &events).await.unwrap();
        let running = start(db, consumer.clone()).await;
        assert!(
            wait_effects(db, consumer.observer, 2).await,
            "parking one event lets a later event through"
        );
        running.stop().await;
        assert!(
            applied(db, consumer.observer).await == [events[0].id, events[2].id],
            "rolled-back batch effects leave no duplicate and the failing event commits no effect"
        );
        let parked = parked_events(db.database.connection(), consumer.name)
            .await
            .unwrap();
        assert!(
            parked.len() == 1
                && parked[0].event_id == failing_id
                && parked[0].error == "apply_failed"
                && parked[0].attempts == 3
                && parked[0].applied_at.is_none(),
            "a failing event stays parked with its public error code and exhausted attempts"
        );
        assert!(
            unapplied_parks(db.database.connection(), consumer.name)
                .await
                .unwrap()
                == 1,
            "a parked event that no replay applied counts as unapplied"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_in_write_consumer_fails_the_write() {
    on_both_backends(async |db| {
        let consumer = Arc::new(Recorder::new("rejects_write", 904));
        consumer.fail_in_write.store(true, Ordering::SeqCst);
        let log = EventLog::new(vec![consumer.clone()], EventWake::default());
        let first = event(KIND, Utc::now());
        assert!(
            matches!(
                append(&db.database, &log, from_ref(&first)).await,
                Err(WriteError::Operation(EventError::InWrite { consumer: name, .. }))
                    if name == consumer.name
            ),
            "a rejecting in-write consumer aborts the enclosing write"
        );
        let stored = read_events(db.database.connection(), Position::START, 10)
            .await
            .unwrap();
        assert!(
            stored.is_empty() && applied(db, "in_write").await.is_empty(),
            "the rejected event and the consumer effect roll back together"
        );

        consumer.fail_in_write.store(false, Ordering::SeqCst);
        let mut accepted = accepted_events();
        append(&db.database, &log, &accepted).await.unwrap();
        await_committed_events(db, &ids(&accepted)).await;
        let effects = db.effects("in_write").await.unwrap();
        assert!(
            effects
                .iter()
                .map(|effect| effect.event_id)
                .eq(ids(&accepted)),
            "each accepted event commits its effect in append order"
        );
        for (event, effect) in accepted.iter_mut().zip(effects) {
            event.position = effect.position;
            event.occurred_at = DateTime::parse_from_rfc3339(&effect.occurred_at)
                .unwrap()
                .with_timezone(&Utc);
        }
        let connection = db.database.connection();
        let stored = read_events(connection, Position::START, u64::MAX)
            .await
            .unwrap();
        assert!(
            stored == accepted,
            "accepted events retain their full payloads and match the positions and timestamps delivered in the write"
        );
        let [_, scoped] = &accepted;
        let scopes = event_scopes(connection, Position::START, scoped.position, u64::MAX)
            .await
            .unwrap();
        assert!(
            matches!(scopes, EventScopes::Named(scopes)
                if scopes == [(scoped.tenant_id.unwrap(), scoped.refs.space_id)]),
            "scope reads include the tenant space at the upper bound and exclude account events"
        );
    })
    .await;
}

fn accepted_events() -> [Event; 2] {
    let occurred_at = DateTime::from_timestamp(Utc::now().timestamp(), 987_654_321).unwrap();
    let person = Uuid::now_v7();
    let mut scoped = event(KIND, occurred_at);
    scoped.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(person)
            .agent_id(Uuid::now_v7())
            .sign_in_id(Uuid::now_v7())
            .channel(ActorChannel::Mcp)
            .build(),
    );
    scoped.refs = Refs::builder()
        .space_id(Uuid::now_v7())
        .record(
            RecordRef::builder()
                .kind("task")
                .id(Uuid::now_v7())
                .key(Some("T1".into()))
                .token(Some("a1b2c3".into()))
                .build(),
        )
        .version(2_i64)
        .build();
    scoped.states = Some(States {
        before: Some("working".into()),
        after: Some("done".into()),
    });
    scoped.recipients = vec![person];
    scoped.metadata.insert("owner".into(), Value::Bool(true));

    let account = Event::builder()
        .id(Uuid::now_v7())
        .kind("account.deleted")
        .schema_version(1_i16)
        .operation("DeleteAccount")
        .occurred_at(occurred_at)
        .account_id(Uuid::now_v7())
        .build();
    [account, scoped]
}

#[tokio::test(flavor = "multi_thread")]
async fn log_consumer_resumes_from_its_position() {
    on_both_backends(async |db| {
        let consumer = Arc::new(Recorder::new("resumes", 905));
        let events: Vec<_> = (0..5).map(|_| event(KIND, Utc::now())).collect();
        let log = empty_log();
        register(db, consumer.clone()).await;
        append(&db.database, &log, &events[..3]).await.unwrap();
        let first = run(db, consumer.clone()).await;
        assert!(
            wait_effects(db, consumer.observer, 3).await,
            "the first runner applies the backlog after registration"
        );
        first.stop().await;

        append(&db.database, &log, &events[3..]).await.unwrap();
        let second = run(db, consumer.clone()).await;
        assert!(
            wait_effects(db, consumer.observer, 5).await,
            "the restarted runner applies the remaining backlog"
        );
        second.stop().await;
        assert!(
            applied(db, consumer.observer).await == ids(&events),
            "restarting from saved progress applies every event once and in order"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn older_handler_version_applies_nothing_after_a_newer_one() {
    on_both_backends(async |db| {
        let newer = Arc::new(Recorder {
            version: HandlerVersion::builder().library(2).build(),
            observer: "version_two",
            ..Recorder::new("versioned_consumer", 906)
        });
        let older = Arc::new(Recorder {
            observer: "version_one",
            ..Recorder::new("versioned_consumer", 906)
        });
        let log = empty_log();
        let events = [event(KIND, Utc::now()), event(KIND, Utc::now())];
        let first = run(db, newer.clone()).await;
        append(&db.database, &log, &events[..1]).await.unwrap();
        assert!(
            wait_effects(db, newer.observer, 1).await,
            "the newer handler takes and applies log work"
        );
        first.stop().await;

        append(&db.database, &log, &events[1..]).await.unwrap();
        let (stale, finished) = start_observed(db, older.clone()).await;
        assert!(
            timeout(WAIT, finished.notified()).await.is_ok(),
            "the older handler returns control to its runner after seeing a newer version"
        );
        let second = start(db, newer.clone()).await;
        assert!(
            wait_effects(db, newer.observer, 2).await,
            "the newer handler can resume under the shared lease"
        );
        stale.stop().await;
        second.stop().await;
        assert!(
            applied(db, older.observer).await.is_empty()
                && applied(db, newer.observer).await == ids(&events),
            "the saved newer version fences writes by the older handler"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retire_position_refuses_running_holder_and_later_takes() {
    on_both_backends(async |db| {
        let read = Arc::new(CommitPause::new(CommitResult::Succeed));
        let consumer = Arc::new(Recorder {
            read_pause: Some(read.clone()),
            ..Recorder::new("retired_consumer", 930)
        });
        register(db, consumer.clone()).await;
        assert!(
            saved_position(db, consumer.name).await == Some(Position::START)
                && saved_position(db, "unknown_consumer").await.is_none(),
            "a registered instance reads its saved position and an unknown one has none"
        );
        let (holder, finished) = start_observed(db, consumer.clone()).await;
        let event = event(KIND, Utc::now());
        append(&db.database, &empty_log(), from_ref(&event))
            .await
            .unwrap();
        assert!(read.reached().await, "the running holder reads the event");

        let retired = retire(db, consumer.name).await;
        read.release();
        assert!(retired, "a registered instance retires");
        assert!(
            timeout(WAIT, finished.notified()).await.is_ok(),
            "the retired holder stops at its next commit"
        );
        holder.stop().await;

        let (later, finished) = start_observed(db, consumer.clone()).await;
        assert!(
            timeout(WAIT, finished.notified()).await.is_ok(),
            "a later take steps aside"
        );
        later.stop().await;
        assert!(
            applied(db, consumer.observer).await.is_empty()
                && saved_position(db, consumer.name).await == Some(Position::START),
            "a retired instance applies nothing and keeps its position"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retire_position_ends_idle_holder_run() {
    on_both_backends(async |db| {
        let consumer = Arc::new(Recorder::new("idle_retired_consumer", 932));
        register(db, consumer.clone()).await;
        let (holder, finished) = start_observed(db, consumer.clone()).await;
        append(&db.database, &empty_log(), &[event(KIND, Utc::now())])
            .await
            .unwrap();
        assert!(
            wait_effects(db, consumer.observer, 1).await,
            "the holder applies the backlog, then waits for more events"
        );

        assert!(
            retire(db, consumer.name).await,
            "a registered instance retires"
        );
        assert!(
            timeout(WAIT, finished.notified()).await.is_ok(),
            "an idle holder returns once its instance retires, so its lease can pass on"
        );
        holder.stop().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn parked_replay_resumes_after_the_saved_recipient() {
    on_both_backends(async |db| {
        let (mut parked, recipients) = recipient_event();
        parked.schema_version = 2;
        park_unsupported(db, &parked).await;
        assert!(
            unapplied_parks(db.database.connection(), "parked_replay")
                .await
                .unwrap()
                == 1,
            "a parked event waiting for replay counts as unapplied"
        );

        let pause = Arc::new(CommitPause::new(CommitResult::Succeed));
        let first = start(
            db,
            Arc::new(Recorder {
                pause: Some(pause.clone()),
                ..replay_recorder()
            }),
        )
        .await;
        let reached = pause.reached().await;
        let first_visible = reached
            && db.effects("parked_replay").await.is_ok_and(|effects| {
                matches!(effects.as_slice(), [effect] if effect.event_id == parked.id
                    && effect.recipient_id == Some(recipients[0]))
            });
        pause.stop(first).await;
        assert!(
            reached,
            "replay publishes after committing its first recipient"
        );
        assert!(
            first_visible,
            "the first recipient effect is durable before replay continues"
        );

        finish_parked_replay(db, &parked, recipients[0]).await;
        assert!(
            recorded_recipients(db, "parked_replay").await == recipients.map(Some),
            "each recipient effect commits exactly once across restart"
        );
        assert!(
            unapplied_parks(db.database.connection(), "parked_replay")
                .await
                .unwrap()
                == 0,
            "a replayed park no longer counts as unapplied"
        );
        remove_and_check(db, "parked_replay").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn parked_replay_rolls_back_a_part_when_its_epoch_is_deposed() {
    on_both_backends(async |db| {
        let (mut parked, recipients) = recipient_event();
        parked.schema_version = 2;
        park_unsupported(db, &parked).await;

        let stale_read = Arc::new(CommitPause::new(CommitResult::Succeed));
        let stale_commit = Arc::new(CommitPause::new(CommitResult::Succeed));
        let (cursor, mut cursors) = unbounded_channel();
        let (stale, finished) = start_observed(
            db,
            Arc::new(Recorder {
                observer: "deposed",
                read_pause: Some(stale_read.clone()),
                pause: Some(stale_commit.clone()),
                cursors: Some(cursor),
                ..replay_recorder()
            }),
        )
        .await;
        assert!(
            stale_read.reached().await,
            "the old holder reads the replay"
        );

        let new_read = Arc::new(CommitPause::new(CommitResult::Succeed));
        // Independent lease sessions simulate the prior holder executing after loss of its lease.
        let (successor, _) = start_observed_with(
            db,
            Arc::new(Recorder {
                read_pause: Some(new_read.clone()),
                ..replay_recorder()
            }),
            Arc::new(InProcessLeases::default()),
        )
        .await;
        assert!(
            new_read.reached().await,
            "the successor takes before either replay writes"
        );
        stale_read.release();
        let ended = tokio::select! {
            result = timeout(WAIT, finished.notified()) => result.is_ok(),
            _ = stale_commit.reached() => false,
        };
        stale_commit.stop(stale).await;
        let attempted = cursors.try_recv().is_ok_and(|cursor| cursor.is_none());
        let stale_effects = db.effects("deposed").await.unwrap();
        if !attempted || !ended || !stale_effects.is_empty() {
            new_read.stop(successor).await;
            panic!("a stale replay attempts its part but its effects roll back at the newer epoch");
        }
        new_read.release();
        let completed = wait_effects(db, "parked_replay", recipients.len()).await;
        successor.stop().await;
        assert!(
            completed && recorded_recipients(db, "parked_replay").await == recipients.map(Some),
            "the successor applies each recipient once"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn takeover_resyncs_scopes_after_another_drainer_empties_the_outbox() {
    on_both_backends(async |db| {
        let complete = event(KIND, Utc::now());
        resync_after_drain(db, complete, Recorder::new("resync_complete", 908)).await;

        let (partial, _) = recipient_event();
        resync_after_drain(db, partial, Recorder::new("resync_partial", 909)).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn backlog_skip_finishes_a_saved_fan_out_before_advancing() {
    on_both_backends(async |db| {
        let (input, recipients) = recipient_event();
        let first = Arc::new(CommitPause::new(CommitResult::Succeed));
        let handler = Arc::new(skip_recorder("aged_fanout", 911, first.clone()));
        register(db, handler.clone()).await;
        let original = start_at(db, handler, input.occurred_at).await;
        append(&db.database, &empty_log(), from_ref(&input))
            .await
            .unwrap();
        let reached = first.reached().await;
        first.stop(original).await;
        assert!(
            reached && recorded_recipients(db, "aged_fanout").await == [Some(recipients[0])],
            "the initial lease leaves one committed recipient and durable fan-out progress"
        );

        let aged = input.occurred_at + TimeDelta::seconds(2);
        let second = Arc::new(CommitPause::new(CommitResult::Succeed));
        let successor = start_at(
            db,
            Arc::new(skip_recorder("aged_fanout", 911, second.clone())),
            aged,
        )
        .await;
        let reached = second.reached().await;
        second.stop(successor).await;
        assert!(
            reached && recorded_recipients(db, "aged_fanout").await == recipients.map(Some),
            "the saved fan-out completes without duplicates after the event ages past the skip limit"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_scopes_caps_named_results_at_caller_and_consumer_limits() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let input: Vec<_> = (1..=1_001)
            .map(|space| {
                let mut event = event(KIND, now);
                event.refs.space_id = Some(Uuid::from_u128(space));
                event
            })
            .collect();
        let log = empty_log();
        for batch in input.chunks(100) {
            append(&db.database, &log, batch).await.unwrap();
        }
        await_committed_events(db, &ids(&input)).await;
        let connection = db.database.connection();
        let events = read_events(connection, Position::START, 1_001).await.unwrap();
        assert!(
            matches!(event_scopes(connection, Position::START, events[1].position, 1).await.unwrap(),
                EventScopes::TooMany),
            "a caller asking for one scope receives the fallback when the range has two"
        );
        assert!(
            matches!(event_scopes(connection, Position::START, events[999].position, u64::MAX).await.unwrap(),
                EventScopes::Named(scopes) if scopes.len() == 1_000),
            "a range with exactly one thousand distinct scopes fits the consumer limit"
        );
        assert!(
            matches!(event_scopes(connection, Position::START, events[1_000].position, u64::MAX).await.unwrap(),
                EventScopes::TooMany),
            "a larger caller limit cannot raise the number of scopes named for a consumer"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn backlog_skip_resyncs_all_when_one_scope_exceeds_candidate_budget() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let pause = Arc::new(CommitPause::new(CommitResult::Succeed));
        let handler = Arc::new(Recorder {
            outbox: true,
            ..skip_recorder("skip_candidate_budget", 915, pause.clone())
        });
        register(db, handler.clone()).await;
        let log = empty_log();
        let aged = now - TimeDelta::seconds(2);
        let backlog: Vec<_> = (0..4_097).map(|_| backlog_event(KIND, aged)).collect();
        for batch in backlog.chunks(100) {
            append(&db.database, &log, batch).await.unwrap();
        }
        await_committed_events(db, &ids(&backlog)).await;
        let connection = db.database.connection();
        let head = head_position(connection).await.unwrap();
        assert!(
            matches!(
                event_scopes(connection, Position::START, head, 1)
                    .await
                    .unwrap(),
                EventScopes::TooMany
            ),
            "a repeated scope still consumes the range read's candidate budget"
        );

        let running = start_at(db, handler.clone(), now).await;
        let resyncs_all = pause.reached().await && db.has_outbox_key(Uuid::nil()).await.unwrap();
        pause.release();
        let fresh = event(KIND, now);
        append(&db.database, &log, from_ref(&fresh)).await.unwrap();
        let continued = wait_effects(db, handler.observer, 1).await;
        running.stop().await;
        assert!(
            resyncs_all,
            "a skip resyncs every stream when the candidate budget cannot enumerate every scope"
        );
        assert!(
            continued && applied(db, handler.observer).await == [fresh.id],
            "a bounded skip advances past the backlog and leaves fresh work for application"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn backlog_skip_resyncs_scopes_from_unhandled_kinds_after_takeover() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let mut ignored = backlog_event("task.unhandled", now - TimeDelta::seconds(2));
        ignored.refs.space_id = Some(Uuid::now_v7());
        let scope = (ignored.tenant_id.unwrap(), ignored.refs.space_id);
        let pause = Arc::new(CommitPause::new(CommitResult::Fail));
        let handler = Arc::new(Recorder {
            outbox: true,
            ..skip_recorder("skip_recovery", 912, pause.clone())
        });
        register(db, handler.clone()).await;
        let before = start_at(db, handler, now).await;
        append(&db.database, &empty_log(), from_ref(&ignored))
            .await
            .unwrap();
        let reached = pause.reached().await;
        let drained = reached && db.drain_outbox().await.is_ok_and(|count| count == 1);
        pause.stop(before).await;
        assert!(
            drained && db.outbox_is_empty().await.unwrap(),
            "the skip commits a scope hint for the unhandled kind before publication fails"
        );

        let (resyncs, mut scopes) = unbounded_channel();
        let successor = start_at(
            db,
            Arc::new(Recorder {
                skip_after: Some(Duration::from_secs(1)),
                resyncs: Some(resyncs),
                ..Recorder::new("skip_recovery", 912)
            }),
            now,
        )
        .await;
        let fresh = event(KIND, now);
        append(&db.database, &empty_log(), from_ref(&fresh))
            .await
            .unwrap();
        let continued = wait_effects(db, "skip_recovery", 1).await;
        successor.stop().await;
        assert!(
            continued && applied(db, "skip_recovery").await == [fresh.id],
            "the successor applies fresh work after recovering the skipped range"
        );
        assert!(
            scopes.try_recv().is_ok_and(|scopes| scopes == [scope]),
            "takeover reconstructs the skipped scope after its hint is drained"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unregistered_consumer_takes_no_lease_work() {
    on_both_backends(async |db| {
        let log = empty_log();
        let consumer = Arc::new(Recorder::new("unregistered", 910));
        let aged = event(KIND, Utc::now() - TimeDelta::days(100));
        append(&db.database, &log, from_ref(&aged)).await.unwrap();
        await_committed_events(db, &[aged.id]).await;
        let (unregistered, finished) = start_observed(db, consumer.clone()).await;
        assert!(
            timeout(WAIT, finished.notified()).await.is_ok(),
            "an unregistered job returns without starting log work"
        );
        unregistered.stop().await;
        assert!(
            applied(db, consumer.observer).await.is_empty(),
            "the unregistered handler applies no event"
        );
        let history = read_events(db.database.connection(), Position::START, 10).await;
        assert!(
            history.is_ok_and(|stored| ids(&stored) == [aged.id]),
            "the old event remains before retention"
        );

        let retention = lorebay_core::jobs()
            .into_iter()
            .find(|job| job.key() == "event_retention")
            .expect("core registers event retention with the server's jobs");
        assert!(
            retention.role() == ProcessRole::Work
                && retention.mode() == RunMode::Leased(LeaseKey::new(8)),
            "event retention uses the work role and its stable library lease"
        );
        let retention = run_job(db, retention).await;
        assert!(
            eventually(WAIT, async || {
                read_events(db.database.connection(), Position::START, 10)
                    .await
                    .is_ok_and(|stored| stored.is_empty())
            })
            .await,
            "an unregistered consumer creates no retention floor"
        );
        retention.stop().await;

        let history = event(KIND, Utc::now());
        append(&db.database, &log, from_ref(&history))
            .await
            .unwrap();
        await_committed_events(db, &[history.id]).await;
        let registered = run(db, consumer.clone()).await;
        let fresh = event(KIND, Utc::now());
        append(&db.database, &log, from_ref(&fresh)).await.unwrap();
        assert!(
            wait_effects(db, consumer.observer, 1).await,
            "the registered handler takes new log work"
        );
        registered.stop().await;
        assert!(
            applied(db, consumer.observer).await == [fresh.id],
            "first registration starts at the head and applies only later appends"
        );
    })
    .await;
}

async fn applied(db: &EventsDatabase, observer: &str) -> Vec<Uuid> {
    db.effects(observer)
        .await
        .unwrap()
        .into_iter()
        .map(|effect| effect.event_id)
        .collect()
}

fn empty_log() -> EventLog {
    EventLog::new(Vec::new(), EventWake::default())
}

async fn finish_parked_replay(db: &EventsDatabase, parked: &Event, last_recipient: Uuid) {
    let pause = Arc::new(CommitPause::new(CommitResult::Fail));
    let (cursor, mut cursors) = unbounded_channel();
    let second = start(
        db,
        Arc::new(Recorder {
            pause: Some(pause.clone()),
            cursors: Some(cursor),
            outbox: true,
            ..replay_recorder()
        }),
    )
    .await;
    let resumed = timeout(WAIT, cursors.recv())
        .await
        .is_ok_and(|value| value == Some(Some(last_recipient)));
    let reached = resumed && pause.reached().await;
    let completed = reached
        && parked_events(db.database.connection(), "parked_replay")
            .await
            .is_ok_and(|rows| rows.len() == 1 && rows[0].applied_at.is_some());
    let drained = completed && db.drain_outbox().await.is_ok_and(|count| count == 1);
    pause.stop(second).await;
    assert!(
        resumed,
        "the first replay call after restart receives the durable recipient cursor"
    );
    assert!(
        completed && drained,
        "the final replay effect and its intent commit before publication"
    );

    let (resyncs, mut scopes) = unbounded_channel();
    let successor = start(
        db,
        Arc::new(Recorder {
            observer: "replay_successor",
            resyncs: Some(resyncs),
            ..replay_recorder()
        }),
    )
    .await;
    let fresh = event(KIND, Utc::now());
    append(&db.database, &empty_log(), from_ref(&fresh))
        .await
        .unwrap();
    let continued = wait_effects(db, "replay_successor", 1).await;
    successor.stop().await;
    let expected = vec![(parked.tenant_id.unwrap(), parked.refs.space_id)];
    let recovered = scopes.try_recv().is_ok_and(|value| value == expected);
    assert!(
        continued && applied(db, "replay_successor").await == vec![fresh.id],
        "the successor applies only the new event after the completed replay"
    );
    assert!(
        recovered,
        "takeover recovers the completed replay's scope after its intent is drained"
    );
}

async fn saved_position(db: &EventsDatabase, consumer: &str) -> Option<Position> {
    applied_position(db.database.connection(), consumer)
        .await
        .unwrap()
}

async fn remove_and_check(db: &EventsDatabase, consumer: &str) {
    db.database
        .write(async |transaction| {
            Ok::<_, WriteError<EventError>>(remove_position(transaction, consumer).await?)
        })
        .await
        .unwrap();
    assert!(
        saved_position(db, consumer).await.is_none()
            && parked_events(db.database.connection(), consumer)
                .await
                .unwrap()
                .is_empty(),
        "a removed instance leaves neither its position nor its parks"
    );
}

async fn retire(db: &EventsDatabase, consumer: &str) -> bool {
    db.database
        .write(async |transaction| {
            Ok::<_, WriteError<EventError>>(
                retire_position(transaction, consumer, Utc::now()).await?,
            )
        })
        .await
        .unwrap()
}

fn ids(events: &[Event]) -> Vec<Uuid> {
    events.iter().map(|event| event.id).collect()
}

async fn park_unsupported(db: &EventsDatabase, parked: &Event) {
    let first = run(db, Arc::new(Recorder::new("parked_replay", 907))).await;
    append(&db.database, &empty_log(), from_ref(parked))
        .await
        .unwrap();
    assert!(
        eventually(WAIT, async || {
            parked_events(db.database.connection(), "parked_replay")
                .await
                .is_ok_and(|rows| {
                    rows.len() == 1
                        && rows[0].event_id == parked.id
                        && rows[0].error == "unsupported_version"
                        && rows[0].applied_at.is_none()
                })
        })
        .await,
        "an unsupported event is durably parked before upgrading the handler"
    );
    first.stop().await;
}

fn recipient_event() -> (Event, [Uuid; 2]) {
    let recipients = [Uuid::from_u128(10), Uuid::from_u128(20)];
    let mut event = event(KIND, Utc::now());
    event.recipients = recipients.to_vec();
    (event, recipients)
}

async fn recorded_recipients(db: &EventsDatabase, observer: &str) -> Vec<Option<Uuid>> {
    db.effects(observer)
        .await
        .unwrap()
        .into_iter()
        .map(|effect| effect.recipient_id)
        .collect()
}

fn replay_recorder() -> Recorder {
    let mut recorder = Recorder::new("parked_replay", 907);
    recorder.version = HandlerVersion::builder().library(2).build();
    recorder.kinds.insert(KIND.to_owned(), vec![1, 2]);
    recorder
}

fn skip_recorder(name: &'static str, key: i32, pause: Arc<CommitPause>) -> Recorder {
    Recorder {
        skip_after: Some(Duration::from_secs(1)),
        pause: Some(pause),
        ..Recorder::new(name, key)
    }
}

async fn resync_after_drain(db: &EventsDatabase, mut input: Event, consumer: Recorder) {
    input.refs.space_id = Some(Uuid::now_v7());
    let scope = (input.tenant_id.unwrap(), input.refs.space_id);
    let name = consumer.name;
    let lease_key = consumer.lease_key;
    let mut expected = if input.recipients.is_empty() {
        vec![(input.id, None)]
    } else {
        input
            .recipients
            .iter()
            .map(|&id| (input.id, Some(id)))
            .collect()
    };
    interrupt_publication(db, &input, consumer).await;

    let (resync, mut resyncs) = unbounded_channel();
    let next = start(
        db,
        Arc::new(Recorder {
            lease_key,
            outbox: true,
            resyncs: Some(resync),
            ..Recorder::new(name, lease_key.key())
        }),
    )
    .await;
    assert!(
        timeout(WAIT, resyncs.recv())
            .await
            .is_ok_and(|value| value == Some(vec![scope])),
        "takeover reconstructs the affected scope from durable progress after the outbox is drained"
    );
    let fresh = event(KIND, Utc::now());
    expected.push((fresh.id, None));
    append(&db.database, &empty_log(), from_ref(&fresh))
        .await
        .unwrap();
    assert!(
        wait_effects(db, name, expected.len()).await,
        "takeover finishes the remaining effects"
    );
    next.stop().await;
    let committed = db.effects(name).await.unwrap();
    assert!(
        committed
            .iter()
            .map(
                |Effect {
                     event_id,
                     recipient_id,
                     ..
                 }| (*event_id, *recipient_id)
            )
            .eq(expected),
        "recovery does not duplicate an effect already committed before takeover"
    );
}

async fn interrupt_publication(db: &EventsDatabase, event: &Event, consumer: Recorder) {
    let name = consumer.name;
    let pause = Arc::new(CommitPause::new(CommitResult::Fail));
    let first = run(
        db,
        Arc::new(Recorder {
            outbox: true,
            pause: Some(pause.clone()),
            ..consumer
        }),
    )
    .await;
    append(&db.database, &empty_log(), from_ref(event))
        .await
        .unwrap();
    let reached = pause.reached().await;
    let drained = reached
        && db
            .effects(name)
            .await
            .is_ok_and(|effects| effects.len() == 1)
        && db.drain_outbox().await.is_ok_and(|removed| removed == 1);
    pause.stop(first).await;
    assert!(reached, "publication starts after the first effect commits");
    assert!(
        drained,
        "another drainer removes the outbox row while publication is pending"
    );
    let first_recipient = event.recipients.first().copied();
    assert!(
        matches!(db.effects(name).await.unwrap().as_slice(),
            [effect] if effect.event_id == event.id && effect.recipient_id == first_recipient),
        "only the first event effect is committed when the successor takes over"
    );
    assert!(
        db.outbox_is_empty().await.unwrap(),
        "the drained outbox is still empty when the successor takes over"
    );
}
