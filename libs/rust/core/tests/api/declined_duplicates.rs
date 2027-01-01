use std::future::ready;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, CallOperation, CallTarget, Caller,
    CallerPolicy, CreatedTask, DeclineTaskInput, InboxPlace, InboxRecordRef, InboxRequestFilters,
    LibraryState, PersonRequestFilters, PersonRequestStatus, Refusal, RefusalKind, Task,
    TaskDeclineReason, TaskError, TaskOutlineContent, TaskOutlineInput, TaskTarget, TaskVerdict,
    TaskVerdictOutcome, WaitingRequestFilters, decline_task, delete_task, inbox_scope_in,
    list_inbox_requests, list_person_requests, list_waiting_requests, read_authorized_inbox_record,
    read_inbox_records_in, read_person_request, read_space, read_task, read_task_outline,
    read_task_results, read_task_verdict, resolve_task_viewer,
};
use lorebay_messages::Message;
use lorebay_storage::{Erasure, ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, erase};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use crate::request_reads::RequestReadExt;

use super::helpers::{Fixture, Gates, SPACE, page, target, uid, with_postgres, with_sqlite};
use super::pins::tombstone;
use super::{
    add_space_admin, create_and_finish_review, finish_and_ask_review_on_delivered, space_target,
};

pub(super) struct RefuseReadTarget {
    pub operation: &'static str,
    pub target: String,
    pub agent_only: bool,
}

impl CallerPolicy for RefuseReadTarget {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        let refused = call.operation == CallOperation::Read(self.operation)
            && (call.caller.is_agent() || !self.agent_only)
            && matches!(
                call.target,
                CallTarget::Space(id) | CallTarget::Object(_, id) if id == self.target
            );
        Box::pin(ready(Ok(if refused {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.read_refused")
                    .sentence(Message::verbatim("This read is refused by the Host."))
                    .build(),
            )
        } else {
            Allowance::Allowed
        })))
    }
}

pub(super) async fn task_id(fixture: &Fixture, reference: &str) -> Uuid {
    let (state, person) = (&fixture.state, &fixture.person);
    resolve_task_viewer(state, person, ("team", SPACE), reference, |_| Vec::new())
        .await
        .unwrap()
        .0
}

#[tokio::test]
async fn decline_task_names_duplicate_only_to_its_readers() {
    with_postgres(assert_reader_policy).await;
    with_sqlite(async |fixture, _| assert_reader_policy(fixture).await).await;
}

#[tokio::test]
async fn decline_task_drops_duplicate_when_erased() {
    with_postgres(assert_erased_duplicate).await;
    with_sqlite(async |fixture, _| assert_erased_duplicate(fixture).await).await;
}

#[tokio::test]
async fn decline_task_refuses_unreadable_duplicate() {
    with_postgres(assert_refused_decline).await;
    with_sqlite(async |fixture, _| assert_refused_decline(fixture).await).await;
}

#[tokio::test]
async fn inbox_omits_source_task_titles_for_denied_or_erased_tasks() {
    with_postgres(assert_unreadable_source_title).await;
    with_sqlite(async |fixture, _| assert_unreadable_source_title(fixture).await).await;
}

#[tokio::test]
async fn delete_task_clears_verdict_decline_of_and_deletes_verdict_task() {
    with_postgres(assert_delete_task_with_verdicts).await;
    with_sqlite(async |fixture, _| assert_delete_task_with_verdicts(fixture).await).await;
}

async fn assert_delete_task_with_verdicts(fixture: &Fixture) {
    let (bob, dup_target, verdict_task, _, _) = setup_declined_duplicate(fixture).await;
    let dup_ref = TaskTarget {
        path_space: Some(SPACE),
        task_id: &dup_target.key,
    };
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, dup_ref).await)
        .await
        .unwrap();
    let dup_err = read_task(&fixture.state, &bob, SPACE, &dup_target.key, None)
        .await
        .unwrap_err();
    assert_eq!(dup_err.code(), "task.not_found");
    let read = read_task(&fixture.state, &bob, SPACE, &verdict_task.key, None)
        .await
        .unwrap();
    assert_eq!(read.task.verdicts.len(), 1);
    assert!(read.task.verdicts[0].decline_of.is_none());

    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&verdict_task)).await)
        .await
        .unwrap();
    let verdict_err = read_task(&fixture.state, &bob, SPACE, &verdict_task.key, None)
        .await
        .unwrap_err();
    assert_eq!(verdict_err.code(), "task.not_found");
}

async fn inbox_source_title(
    state: &LibraryState,
    reader: &Caller,
    key: &str,
    source: &CreatedTask,
) -> Option<String> {
    let request = list_inbox_requests(
        state,
        reader,
        page(),
        InboxRequestFilters::default(),
        InboxPlace::default(),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|item| item.request.key.as_deref() == Some(key))
    .unwrap()
    .request;
    let target = request.target.unwrap();
    assert_eq!(&target.id, source.task_id.expose());
    assert_eq!(
        target.title,
        request
            .source_task_title
            .as_ref()
            .unwrap_or(&source.key)
            .as_str(),
    );
    request.source_task_title
}

async fn assert_unreadable_source_title(fixture: &Fixture) {
    let (reader, _, source, key, _) = setup_declined_duplicate(fixture).await;
    assert_eq!(
        inbox_source_title(&fixture.state, &reader, &key, &source)
            .await
            .as_deref(),
        Some(source.task_title.as_str())
    );
    let denied = refused_state(fixture, source.task_id.expose().clone());
    assert_eq!(
        inbox_source_title(&denied, &reader, &key, &source).await,
        None
    );
    let detail = read_person_request(&denied, &reader, SPACE, &key)
        .await
        .unwrap();
    assert_eq!(detail.details.source_task_title, None);
    assert_eq!(detail.details.target.unwrap().title, source.key);

    let source_id = task_id(fixture, &source.key).await;
    let space = read_space(&fixture.state, &reader, SPACE).await.unwrap();
    let title = Some(source.task_title.as_str());
    assert_update_task_title(&fixture.state, &reader, source_id, (title, title)).await;
    assert_update_task_title(&denied, &reader, source_id, (None, None)).await;
    let denied_space = refused_state(fixture, space.id.clone());
    assert_update_task_title(&denied_space, &reader, source_id, (None, None)).await;
    tombstone(
        fixture,
        uid(&space.id),
        Scope {
            kind: ScopeKind::Record,
            id: source_id,
        },
    )
    .await;
    assert_eq!(
        inbox_source_title(&fixture.state, &reader, &key, &source).await,
        None
    );
    assert_update_task_title(&fixture.state, &reader, source_id, (None, Some("Erased"))).await;
}

async fn assert_update_task_title(
    state: &LibraryState,
    reader: &Caller,
    id: Uuid,
    (list_title, detail_title): (Option<&str>, Option<&str>),
) {
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let scope = inbox_scope_in(tx, reader, "team").await?;
            let records = read_inbox_records_in(tx, (state, reader), &scope, &[id]).await?;
            let title = records.tasks.get(&id).map(|task| task.title.as_str());
            assert_eq!(title, list_title);
            let target = InboxRecordRef::builder().id(id).kind("task").build();
            let detail =
                read_authorized_inbox_record(tx, state.settings(), &scope, &target, &records)
                    .await?;
            assert_eq!(detail.and_then(|fact| fact.title).as_deref(), detail_title);
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
}

async fn assert_reader_policy(fixture: &Fixture) {
    let (bob, t1, t2, req_key, verdict_id) = setup_declined_duplicate(fixture).await;
    let allowed_words = format!("declined: duplicate of {}", t1.key);
    assert_request_reads(&fixture.state, &bob, &req_key, &allowed_words).await;
    assert_task_reads(
        (&fixture.state, &bob),
        (&t2, verdict_id),
        &t1.key,
        Some(&t1),
    )
    .await;

    let refused_task = refused_state(fixture, t1.task_id.expose().clone());
    assert_request_reads(&refused_task, &bob, &req_key, "declined: duplicate").await;
    assert_task_reads((&refused_task, &bob), (&t2, verdict_id), &t1.key, None).await;

    let space = read_space(&fixture.state, &bob, SPACE).await.unwrap().id;
    let refused_space = refused_state(fixture, space);
    assert_request_reads(&refused_space, &bob, &req_key, "declined: duplicate").await;
}

async fn assert_erased_duplicate(fixture: &Fixture) {
    let (bob, t1, t2, req_key, verdict_id) = setup_declined_duplicate(fixture).await;
    let t1_id = task_id(fixture, &t1.key).await;
    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    let erasure = Erasure {
        covers_record: None,
        scope: Scope {
            kind: ScopeKind::Record,
            id: t1_id,
        },
        tenant_id: Some(uid(&fixture.person.tenant_id)),
        space_id: Some(uid(&space.id)),
        cause: ErasureCause::Erasure,
        class: PurgeClass::Hour,
    };
    fixture
        .runtime
        .write(async |tx| erase(tx, &fixture.registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
    assert_request_reads(&fixture.state, &bob, &req_key, "declined: duplicate").await;
    assert_task_reads((&fixture.state, &bob), (&t2, verdict_id), &t1.key, None).await;
}

async fn assert_refused_decline(fixture: &Fixture) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let bob = Caller {
        person_id: bob_id.clone(),
        account_id: Some(Uuid::now_v7().to_string()),
        agent: None,
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let t1 = create_and_finish_review(&fixture.state, &fixture.agent, SPACE, "First task", false)
        .await
        .read
        .task;
    let t2 = finish_and_ask_review_on_delivered(&fixture.state, fixture, &bob_id).await;
    let missing = try_decline(&fixture.state, &bob, &t2.key, "T-999")
        .await
        .unwrap_err();
    assert_invalid_decline_duplicate(&missing);
    let space = read_space(&fixture.state, &bob, SPACE).await.unwrap().id;
    for state in [
        refused_state(fixture, t1.task_id.expose().clone()),
        refused_state(fixture, space.clone()),
    ] {
        let error = try_decline(&state, &bob, &t2.key, &t1.key)
            .await
            .unwrap_err();
        assert_invalid_decline_duplicate(&error);
        assert_eq!(error.to_string(), missing.to_string());
    }
    let t1_id = task_id(fixture, &t1.key).await;
    tombstone(
        fixture,
        uid(&space),
        Scope {
            kind: ScopeKind::Record,
            id: t1_id,
        },
    )
    .await;
    let erased = try_decline(&fixture.state, &bob, &t2.key, &t1.key)
        .await
        .unwrap_err();
    assert_invalid_decline_duplicate(&erased);
    assert_eq!(erased.to_string(), missing.to_string());
    let read = read_task(&fixture.state, &bob, SPACE, &t2.key, None)
        .await
        .unwrap()
        .task;
    assert!(read.verdicts.is_empty());
    assert!(read.review_request.is_some());
}

async fn setup_declined_duplicate(fixture: &Fixture) -> (Caller, Task, CreatedTask, String, Uuid) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let bob = Caller {
        person_id: bob_id.clone(),
        account_id: Some(Uuid::now_v7().to_string()),
        agent: None,
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let t1 = create_and_finish_review(&fixture.state, &fixture.agent, SPACE, "First task", false)
        .await
        .read
        .task;
    let t2 = finish_and_ask_review_on_delivered(&fixture.state, fixture, &bob_id).await;
    let req_key = read_task(&fixture.state, &bob, SPACE, &t2.key, None)
        .await
        .unwrap()
        .task
        .review_request
        .unwrap()
        .expect_full()
        .key
        .clone();
    let declined = decline(&fixture.state, &bob, &t2.key, &t1.key).await;
    let verdict_id = Uuid::parse_str(&declined.verdict.id).unwrap();
    (bob, t1, t2, req_key, verdict_id)
}

pub(super) fn refused_state(fixture: &Fixture, target_id: String) -> LibraryState {
    fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_task",
            target: target_id,
            agent_only: false,
        })),
        ..Gates::default()
    })
}

async fn try_decline(
    state: &LibraryState,
    bob: &Caller,
    key: &str,
    of: &str,
) -> Result<TaskVerdictOutcome, TaskError> {
    let input = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::Duplicate)
        .of(Some(of.to_owned()))
        .build();
    state
        .run_write(async |write| decline_task(write, bob, space_target(key), input).await)
        .await
}

async fn decline(state: &LibraryState, bob: &Caller, key: &str, of: &str) -> TaskVerdictOutcome {
    try_decline(state, bob, key, of).await.unwrap()
}

async fn assert_request_reads(
    state: &LibraryState,
    bob: &Caller,
    req_key: &str,
    expected_outcome: &str,
) {
    let single = read_person_request(state, bob, SPACE, req_key)
        .await
        .unwrap();
    assert_eq!(single.details.resolution.unwrap().outcome, expected_outcome);
    let filters = PersonRequestFilters::new(Some(PersonRequestStatus::Resolved), None).unwrap();
    let listed = list_person_requests(state, bob, SPACE, page(), filters)
        .await
        .unwrap();
    let listed_item = listed
        .items
        .iter()
        .find(|item| item.key.as_deref() == Some(req_key))
        .unwrap();
    assert_eq!(
        listed_item.resolution.as_ref().unwrap().outcome,
        expected_outcome
    );
    let waiting = list_waiting_requests(state, bob, page(), WaitingRequestFilters::default(), None)
        .await
        .unwrap();
    let resolved = waiting
        .resolved
        .unwrap()
        .into_iter()
        .find(|item| item.request.key.as_deref() == Some(req_key))
        .unwrap();
    assert_eq!(
        resolved.request.resolution.unwrap().outcome,
        expected_outcome
    );
    let inbox = list_inbox_requests(
        state,
        bob,
        page(),
        InboxRequestFilters::default(),
        InboxPlace::default(),
    )
    .await
    .unwrap();
    let inbox_item = inbox
        .items
        .into_iter()
        .find(|item| item.request.key.as_deref() == Some(req_key))
        .unwrap();
    assert_eq!(
        inbox_item.request.resolution.unwrap().outcome,
        expected_outcome
    );
}

async fn assert_task_reads(
    (state, bob): (&LibraryState, &Caller),
    (t2, verdict_id): (&CreatedTask, Uuid),
    t1_key: &str,
    expected_t1: Option<&Task>,
) {
    let task_read = read_task(state, bob, SPACE, &t2.key, None).await.unwrap();
    assert_verdict(&task_read.task.verdicts[0], expected_t1);
    let results = read_task_results(state, bob, SPACE, &t2.key, page())
        .await
        .unwrap();
    assert_verdict(&results.items[0].verdicts[0], expected_t1);
    let outline = read_task_outline(
        state,
        bob,
        SPACE,
        &t2.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    let outline_verdict = outline
        .objects
        .iter()
        .find_map(|object| match &object.content {
            TaskOutlineContent::Verdict(verdict) => Some(verdict),
            _ => None,
        })
        .unwrap();
    assert_verdict(outline_verdict, expected_t1);
    let outcome = outline
        .objects
        .iter()
        .find_map(|object| match &object.content {
            TaskOutlineContent::Outcome(request) => Some(request),
            _ => None,
        })
        .unwrap();
    let expected_words = expected_t1.map_or_else(
        || "declined: duplicate".to_owned(),
        |task| format!("declined: duplicate of {}", task.key),
    );
    assert_eq!(
        outcome.details.resolution.as_ref().unwrap().outcome,
        expected_words
    );
    let verdict_read = read_task_verdict(state, bob, t2.task_id.expose(), verdict_id)
        .await
        .unwrap();
    assert_verdict(&verdict_read.verdict, expected_t1);
    if expected_t1.is_some() {
        let repeat = decline(state, bob, &t2.key, t1_key).await;
        assert_verdict(&repeat.verdict, expected_t1);
    } else {
        let error = try_decline(state, bob, &t2.key, t1_key).await.unwrap_err();
        assert_invalid_decline_duplicate(&error);
    }
}

fn assert_invalid_decline_duplicate(error: &TaskError) {
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        TaskError::Validation {
            field: "of",
            code: "invalid",
            ..
        }
    ));
}

fn assert_verdict(verdict: &TaskVerdict, expected_t1: Option<&Task>) {
    assert_eq!(verdict.decline_reason, Some(TaskDeclineReason::Duplicate));
    match expected_t1 {
        Some(t1) => {
            assert_eq!(verdict.words, format!("declined: duplicate of {}", t1.key));
            let decline_of = verdict.decline_of.as_ref().unwrap();
            assert_eq!(decline_of.key, t1.key);
            assert_eq!(decline_of.task_id.expose(), t1.task_id.expose());
        }
        None => {
            assert_eq!(verdict.words, "declined: duplicate");
            assert!(verdict.decline_of.is_none());
        }
    }
}
