use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::Context;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, try_join_all};
use lorebay_core::{
    Allowance, ApprovePersonRequestOutcome, CallContext, CallOperation, CallTarget, Caller,
    CallerPolicy, KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeInputError,
    KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry, NewSpace, PageOptions,
    PersonRequest, PersonRequestContent, PersonRequestError, PersonRequestFilters,
    PersonRequestRevision, PersonRequestSource, SpaceChanges, SubmittedPersonRequest, TargetKind,
    TaskTarget, VersionedKnowledgeTarget, WaitingRequestFilters, WriteOperation,
    approve_person_request, change_knowledge_entry, change_space, count_waiting_requests,
    create_knowledge_entry, create_space_as_owner, list_agent_waiting_requests,
    list_knowledge_versions, list_person_requests, list_waiting_requests, read_knowledge_entry,
    read_person_request, read_person_request_by_proposal_id, read_person_request_in_namespace,
    read_space, revise_person_request, submit_person_request,
};
use lorebay_core::{SpaceRole::Contributor, reject_person_request};
use lorebay_http::PageSizes;
use tokio::sync::{Barrier, mpsc};

use super::helpers::{
    Fixture, Gates, Pause, Records, RefuseRead, SPACE, assert_read_refusal, assert_record_refs,
    next_pid, target as task_target, with_postgres, with_sqlite,
};

use super::task_claims::StepClock;

pub(crate) use questions::{backdate, settlement_job_with};
pub(crate) use relays::relay_state;
pub(super) use writes::cross_tenant_pass;

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps both contenders and complete readback in one concurrency scenario."
)]
async fn approve_person_request_decides_once_when_approved_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let submitted = submit(&fixture.state, &fixture.person, "Guide")
            .await
            .unwrap();
        let proposal = submitted.proposal_ids[0].clone();
        let hash = submitted.person_request.details.proposals[0].hash.clone();
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let approval = {
            let proposal = proposal.clone();
            let hash = hash.clone();
            tokio::spawn(async move { approve(&first, &person, &proposal, hash).await })
        };
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let concurrent =
            tokio::spawn(async move { approve(&second, &person, &proposal, hash).await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(
            approval.await.unwrap().unwrap().details.status.as_str(),
            "resolved"
        );
        assert_eq!(
            concurrent.await.unwrap().unwrap_err().code(),
            "request.already_decided"
        );
        let entry = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target().unwrap())
            .await
            .unwrap();
        assert_eq!(entry.version, Some(1));
        assert_eq!(entry.content.as_deref(), Some("Proposed"));
        assert_eq!(
            read_person_request(&fixture.state, &fixture.person, SPACE, "R-1")
                .await
                .unwrap()
                .details
                .status
                .as_str(),
            "resolved"
        );
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::ApprovePersonRequest
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
        {
            let committed = records.lock().unwrap();
            assert_eq!(committed.len(), 1);
            let operations = &committed[0];
            assert_eq!(operations.len(), 2);
            assert_eq!(
                operations[0].event_kind,
                Some(lorebay_core::KNOWLEDGE_APPROVED)
            );
            assert_eq!(
                operations[1].event_kind,
                Some(lorebay_core::REQUEST_RESOLVED)
            );
            assert_eq!(
                operations[1].refs[0].record.as_ref().unwrap().kind,
                "request"
            );
        }
        repeated_deletion(fixture).await;
    })
    .await;
}

#[tokio::test]
async fn reject_person_request_names_first_reviewer_when_already_approved() {
    with_sqlite(async |fixture, _| late_proposal_decline(fixture).await.unwrap()).await;
    with_postgres(async |fixture| late_proposal_decline(fixture).await.unwrap()).await;
}

async fn late_proposal_decline(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let Fixture { person, state, .. } = fixture;
    let bob = writes::person(fixture, "bob").await?;
    writes::member(fixture, "bob", Contributor).await?;
    let submitted = submit(state, &fixture.agent, "Guide").await?;
    let proposal = &submitted.person_request.details.proposals[0];
    let rejection = writes::rejection(proposal.hash.clone(), "Keep the existing guide")?;
    writes::decide(fixture, person, &proposal.id).await?;
    let error = state
        .run_write(async |write| {
            reject_person_request(write, &bob, SPACE, &proposal.id, rejection).await
        })
        .await
        .err()
        .context("The late decline should be refused")?;
    let detail = error.message().english();
    assert!(detail.contains("Nothing new was recorded."), "{detail}");
    assert!(detail.contains("already approved by alice"), "{detail}");
    Ok(())
}

#[tokio::test]
async fn approve_person_request_refuses_outdated_request_when_entry_changes_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let proposal = prepare_change(&fixture.state, &fixture.person)
            .await
            .unwrap();
        let (parent, _) =
            read_person_request_by_proposal_id(&fixture.state, &fixture.person, &proposal)
                .await
                .unwrap();
        let hash = parent.details.proposals[0].hash.clone();
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let changing = tokio::spawn(async move { change(&first, &person).await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let approval =
            tokio::spawn(async move { approve(&second, &person, &proposal, hash).await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(changing.await.unwrap().unwrap().version, Some(2));
        assert_eq!(
            approval.await.unwrap().unwrap_err().code(),
            "knowledge.proposal_out_of_date"
        );
        let entry = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target().unwrap())
            .await
            .unwrap();
        assert_eq!(entry.version, Some(2));
        assert_eq!(entry.content.as_deref(), Some("Intervening"));
        assert_eq!(entry.summary.as_deref(), Some("Concurrent"));
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::ChangeKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn submit_person_request_assigns_distinct_keys_when_submitted_concurrently() {
    assert!(matches!(
        PersonRequestFilters::new(None, Some("Bad\0keyword".to_owned())),
        Err(PersonRequestError::InvalidFilter)
    ));

    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Concurrent requests").await;
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let submission = tokio::spawn(async move { submit(&first, &person, "First").await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let agent = fixture.agent.clone();
        let concurrent =
            tokio::spawn(async move { submit_agent(&second, &agent, task.task_id.expose()).await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        let first = submission.await.unwrap().unwrap();
        assert_eq!(first.person_request.details.key.as_deref(), Some("R-1"));
        let second = concurrent.await.unwrap().unwrap();
        assert_eq!(second.person_request.details.key.as_deref(), Some("R-2"));
        assert_eq!(second.task_title.as_deref(), Some("Concurrent requests"));
        let submissions = submit_many(&fixture.state, &fixture.person).await.unwrap();
        assert_eq!(
            submissions.into_iter().collect::<BTreeSet<_>>(),
            (3..=22).map(|number| format!("R-{number}")).collect()
        );
        let listed = list_person_requests(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(Some(20), None, PageSizes::default()).unwrap(),
            PersonRequestFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(listed.items.len(), 20);
        assert!(listed.next_cursor.is_some());
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::SubmitPersonRequest
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "request");
    })
    .await;
}

async fn submit(
    state: &LibraryState,
    caller: &Caller,
    name: &str,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        name.to_owned(),
                        None,
                        "Summary".to_owned(),
                        "Proposed".to_owned(),
                    )?,
                    rationale: caller.is_agent().then(|| "Improve the guide".to_owned()),
                },
            )
            .await
        })
        .await
}

async fn approve(
    state: &LibraryState,
    caller: &Caller,
    proposal_id: &str,
    hash: String,
) -> Result<PersonRequest, PersonRequestError> {
    let ApprovePersonRequestOutcome::Done { request, .. } = state
        .run_write(async |write| {
            approve_person_request(write, caller, SPACE, proposal_id, (hash, None)).await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected done approval").into());
    };
    Ok(*request)
}

fn target() -> Result<KnowledgeTarget, KnowledgeInputError> {
    KnowledgeTarget::new(None, Some("K-1".to_owned()))
}

async fn prepare_change(
    state: &LibraryState,
    caller: &Caller,
) -> Result<String, PersonRequestError> {
    let input = NewKnowledgeEntry::new(
        "Guide".to_owned(),
        None,
        "Initial".to_owned(),
        "Initial".to_owned(),
    )?;
    state
        .run_write(async |write| create_knowledge_entry(write, caller, SPACE, input).await)
        .await?;
    let content = PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(target()?, 1)?,
        changes: KnowledgeChanges::new(
            None,
            lorebay_core::DisplayNameChange::Keep,
            None,
            Some("Proposed".to_owned()),
            None,
        )?,
        rationale: caller.is_agent().then(|| "Improve the guide".to_owned()),
    };
    let submitted = state
        .run_write(async |write| {
            submit_person_request(write, caller, PersonRequestSource::Space(SPACE), content).await
        })
        .await?;
    Ok(submitted.proposal_ids[0].clone())
}

async fn change(state: &LibraryState, caller: &Caller) -> Result<KnowledgeEntry, KnowledgeError> {
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        Some("Concurrent".to_owned()),
        Some("Intervening".to_owned()),
        None,
    )?;
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(target()?, 1)?,
                changes,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

async fn submit_agent(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    let content = PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(
            "Second".to_owned(),
            None,
            "Summary".to_owned(),
            "Proposed".to_owned(),
        )?,
        rationale: caller.is_agent().then(|| "Improve the guide".to_owned()),
    };
    state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                PersonRequestSource::Task(TaskTarget {
                    path_space: None,
                    task_id,
                }),
                content,
            )
            .await
        })
        .await
}

async fn submit_many(
    state: &LibraryState,
    caller: &Caller,
) -> Result<Vec<String>, PersonRequestError> {
    let barrier = Barrier::new(20);
    try_join_all((0..20).map(|number| {
        let barrier = &barrier;
        async move {
            barrier.wait().await;
            submit(state, caller, &format!("Entry {number}"))
                .await?
                .person_request
                .details
                .key
                .ok_or(PersonRequestError::NotFound)
        }
    }))
    .await
}

#[tokio::test]
async fn approve_person_request_keeps_real_changed_refs_for_repeated_deletion_sqlite() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        for field in ["space", "agent"] {
            let mut filters = WaitingRequestFilters::default();
            if field == "space" {
                filters.space = Some("Bad\0space".to_owned());
            } else {
                filters.agent = Some("Bad\0agent".to_owned());
            }
            assert!(matches!(
                list_waiting_requests(
                    &fixture.state,
                    &fixture.person,
                    PageOptions::new(None, None, PageSizes::default()).unwrap(),
                    filters,
                    None
                )
                .await,
                Err(PersonRequestError::InvalidFilter)
            ));
        }

        let submitted = submit(&fixture.state, &fixture.person, "Guide")
            .await
            .unwrap();
        approve(
            &fixture.state,
            &fixture.person,
            &submitted.proposal_ids[0],
            submitted.person_request.details.proposals[0].hash.clone(),
        )
        .await
        .unwrap();
        repeated_deletion(fixture).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario revises a pending deletion after another request already deleted its entry"
)]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps the stale refusal and unchanged deletion history together."
)]
async fn repeated_deletion(fixture: &Fixture) {
    assert_history_read(fixture, &fixture.state, 1, Ok(()))
        .await
        .unwrap();
    let task = fixture
        .task("Resume without another Knowledge version")
        .await;
    let first = delete_request(
        &fixture.state,
        &fixture.person,
        PersonRequestSource::Space(SPACE),
    )
    .await
    .unwrap();
    assert_waiting_counts(fixture).await.unwrap();
    assert_other_space_policy(fixture, &first).await.unwrap();
    assert_read_policy(fixture, &first).await.unwrap();
    assert_namespace_key_policy(fixture, &first).await.unwrap();
    let reported = Records::default();
    super::report_task(
        &fixture.recording_state(&reported),
        &fixture.agent,
        &task,
        super::report_changes(Some(
            lorebay_core::TaskResultInput::try_new(
                lorebay_core::TaskResultDraft::builder()
                    .next(Some("First result".to_owned()))
                    .build(),
            )
            .unwrap(),
        )),
    )
    .await;
    let submitted = Records::default();
    let second = delete_request(
        &fixture.recording_state(&submitted),
        &fixture.agent,
        PersonRequestSource::Task(task_target(&task)),
    )
    .await
    .unwrap();
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    let records = Records::default();
    let state = fixture.recording_state(&records);
    decide(&state, &fixture.person, &first, 1).await.unwrap();
    assert_history_read(fixture, &state, 2, Err("knowledge.not_found"))
        .await
        .unwrap();
    let error = refresh_deletion(&state, &fixture.agent, &second)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Entry was removed"));
    let before = read_knowledge_entry(&state, &fixture.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(before.version, Some(2));
    let (parent, _) =
        lorebay_core::read_person_request_by_proposal_id(&state, &fixture.person, &second)
            .await
            .unwrap();
    assert_eq!(parent.details.status.as_str(), "stale");
    assert_eq!(parent.details.proposals[0].status.as_str(), "stale");
    let error = decide(&state, &fixture.person, &second, 1)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "knowledge.proposal_stale");
    assert_resumed_deletion(fixture, &task, before)
        .await
        .unwrap();
    assert_repeated_deletion_refs(&records, &reported, &submitted);
}

async fn refresh_deletion(
    state: &LibraryState,
    agent: &Caller,
    proposal: &str,
) -> anyhow::Result<lorebay_core::RevisedPersonRequest> {
    let (parent, _) =
        lorebay_core::read_person_request_by_proposal_id(state, agent, proposal).await?;
    Ok(state
        .run_write(async |write| {
            revise_person_request(
                write,
                agent,
                SPACE,
                &parent.details.id,
                PersonRequestRevision {
                    proposal_id: proposal.to_owned(),
                    changes: None,
                },
            )
            .await
        })
        .await?)
}

async fn assert_resumed_deletion(
    fixture: &Fixture,
    task: &lorebay_core::CreatedTask,
    before: KnowledgeEntry,
) -> anyhow::Result<()> {
    let after = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target()?).await?;
    assert_eq!(serde_json::to_value(before)?, serde_json::to_value(after)?);
    assert_eq!(fixture.read(task).await.task.state.as_str(), "working");
    Ok(())
}

async fn decide(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    revision: i64,
) -> Result<PersonRequest, PersonRequestError> {
    let (parent, _) = lorebay_core::read_person_request_by_proposal_id(state, caller, key).await?;
    let proposal = parent
        .details
        .proposals
        .iter()
        .find(|p| p.id == key)
        .ok_or(PersonRequestError::NotFound)?;
    assert_eq!(proposal.revision, revision);
    let hash = proposal.hash.clone();
    let ApprovePersonRequestOutcome::Done { request, .. } = state
        .run_write(async |write| {
            approve_person_request(write, caller, SPACE, key, (hash, None)).await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected done approval").into());
    };
    Ok(*request)
}

async fn delete_request(
    state: &LibraryState,
    caller: &Caller,
    source: PersonRequestSource<'_>,
) -> Result<String, PersonRequestError> {
    Ok(state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                source,
                PersonRequestContent::Delete {
                    target: VersionedKnowledgeTarget::new(target()?, 1)?,
                    rationale: caller.is_agent().then(|| "Improve the guide".to_owned()),
                },
            )
            .await
        })
        .await?
        .proposal_ids[0]
        .clone())
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts only the request and a real task resumption changed"
)]
fn assert_repeated_deletion_refs(records: &Records, reported: &Records, submitted: &Records) {
    let committed = records.lock().unwrap();
    let reported = reported.lock().unwrap();
    let submitted = submitted.lock().unwrap();
    assert_eq!(reported[0][0].refs.len(), 1);
    assert_eq!(submitted[0][0].refs.len(), 1);
    let stale = &committed[0][0];
    assert_eq!(stale.event_kind, Some(lorebay_core::REQUEST_STALE));
    assert_eq!(stale.refs.len(), 1);
    assert_eq!(stale.refs[0].record.as_ref().unwrap().kind, "request");

    let committed = committed[0][1..]
        .iter()
        .filter(|record| record.operation == WriteOperation::ApprovePersonRequest)
        .collect::<Vec<_>>();
    let shapes: Vec<_> = committed
        .iter()
        .map(|record| {
            assert_eq!(record.refs.len(), 1);
            let refs = &record.refs[0];
            (
                record.event_kind,
                refs.record.as_ref().unwrap().kind.as_str(),
                refs.version,
            )
        })
        .collect();
    assert_eq!(
        shapes,
        [
            (Some(lorebay_core::KNOWLEDGE_REMOVED), "knowledge", Some(2)),
            (Some(lorebay_core::KNOWLEDGE_APPROVED), "knowledge", Some(2)),
            (Some(lorebay_core::REQUEST_RESOLVED), "request", None),
        ]
    );
    assert_eq!(committed[0].refs, committed[1].refs);
}

fn recorded_task_id(events: &[lorebay_core::Event], task_id: &str) -> anyhow::Result<uuid::Uuid> {
    events
        .iter()
        .find(|event| {
            event
                .metadata
                .get("target_public_id")
                .and_then(|value| value.as_str())
                == Some(task_id)
        })
        .and_then(|event| event.refs.record.as_ref())
        .map(|record| record.id)
        .context("The originating task has no published event")
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
pub(super) mod writes;

mod control_agents;
#[expect(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
mod control_changes;

#[expect(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
mod member_changes;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
mod declined_duplicates;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
mod proposal_notices;

#[expect(
    clippy::unwrap_used,
    reason = "integration race assertions fail on missing public outcomes"
)]
mod races;

async fn assert_waiting_counts(fixture: &Fixture) -> Result<(), PersonRequestError> {
    let counts = count_waiting_requests(&fixture.state, &fixture.person).await?;
    let waiting = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        Some("UTC"),
    )
    .await?;
    assert_eq!(waiting.counts.as_ref(), Some(&counts));
    let head = waiting
        .head
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Missing waiting head"))?;
    assert_eq!(head.total, counts.values().sum::<u64>());
    assert!(head.total > 0);
    let agent = list_agent_waiting_requests(
        &fixture.state,
        &fixture.agent,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
    )
    .await?;
    assert_eq!(agent.items.len(), waiting.items.len());
    let also_decide = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters {
            view: lorebay_core::WaitingRequestView::AlsoDecide,
            ..WaitingRequestFilters::default()
        },
        Some("UTC"),
    )
    .await?;
    assert!(also_decide.head.is_none());
    assert!(also_decide.also_decide.is_none());
    assert!(also_decide.also_decide_count.is_none());
    assert!(also_decide.resolved.is_none());
    assert!(also_decide.counts.is_none());
    let encoded = serde_json::to_value(&also_decide).map_err(anyhow::Error::from)?;
    for field in [
        "head",
        "also_decide",
        "also_decide_count",
        "resolved",
        "counts",
    ] {
        assert!(encoded.get(field).is_none(), "{field}");
    }
    assert_eq!(
        count_waiting_requests(&fixture.state, &fixture.agent)
            .await
            .err()
            .map(|error| error.code()),
        Some("caller.person_only")
    );
    Ok(())
}

async fn assert_history_read(
    fixture: &Fixture,
    state: &LibraryState,
    version: i64,
    agent: Result<(), &str>,
) -> anyhow::Result<()> {
    for (caller, expected) in [
        (&fixture.person, Ok(Some(version))),
        (&fixture.agent, agent.map(|()| Some(version))),
    ] {
        assert_eq!(
            list_knowledge_versions(
                state,
                caller,
                SPACE,
                target()?,
                PageOptions::new(None, None, PageSizes::default())?
            )
            .await
            .map(|page| page.items.first().map(|version| version.version))
            .map_err(|error| error.code()),
            expected
        );
    }
    let history = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_knowledge_history",
            space_id: None,
        })),
        ..Gates::default()
    });
    assert!(
        matches!(list_knowledge_versions(&history, &fixture.agent, SPACE, target()?,
        PageOptions::new(None, None, PageSizes::default())?).await, Err(KnowledgeError::Caller(error)) if error.code() == "test.read_refused")
    );
    Ok(())
}

#[tokio::test]
async fn list_agent_waiting_requests_resumes_cursor_when_space_is_renamed() {
    with_postgres(async |fixture| {
        assert_agent_waiting_cursor_after_rename(fixture)
            .await
            .unwrap()
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_agent_waiting_cursor_after_rename(fixture)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_agent_waiting_cursor_after_rename(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for title in ["First guide", "Second guide"] {
        submit(&fixture.state, &fixture.agent, title).await?;
    }
    let page = async |space: &str, cursor| -> anyhow::Result<_> {
        Ok(list_agent_waiting_requests(
            &fixture.state,
            &fixture.agent,
            PageOptions::new(Some(1), cursor, PageSizes::default())?,
            WaitingRequestFilters {
                space: Some(space.to_owned()),
                ..WaitingRequestFilters::default()
            },
        )
        .await?)
    };
    let first = page(SPACE, None).await?;
    let renamed = fixture
        .state
        .run_write(async |write| {
            let change = SpaceChanges::new(None, None, Some("renamed-team".into()), None, None)?;
            change_space(write, &fixture.person, SPACE, change).await
        })
        .await?;
    let cursor = first.next_cursor.context("missing first-page cursor")?;
    for space in [&renamed.slug, &renamed.id] {
        let next = page(space, Some(cursor.clone())).await?;
        assert_eq!(next.items.len(), 1);
        assert_ne!(next.items[0].request_id, first.items[0].request_id);
        assert!(next.next_cursor.is_none());
    }
    Ok(())
}

#[tokio::test]
async fn list_agent_waiting_requests_returns_empty_when_space_id_is_noncanonical() {
    with_postgres(async |fixture| {
        assert_noncanonical_agent_waiting_space(fixture)
            .await
            .unwrap()
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_noncanonical_agent_waiting_space(fixture)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_noncanonical_agent_waiting_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    submit(&fixture.state, &fixture.agent, "Guide").await?;
    let id = read_space(&fixture.state, &fixture.person, SPACE).await?.id;
    let list = async |space: String| -> anyhow::Result<_> {
        Ok(list_agent_waiting_requests(
            &fixture.state,
            &fixture.agent,
            PageOptions::new(None, None, PageSizes::default())?,
            WaitingRequestFilters {
                space: Some(space),
                ..Default::default()
            },
        )
        .await?)
    };
    let canonical = list(id.clone()).await?;
    assert_eq!(canonical.items.len(), 1);
    let compact = list(id.replace('-', "")).await?;
    assert!(compact.items.is_empty());
    assert!(compact.next_cursor.is_none());
    assert_eq!(compact.elsewhere, canonical.elsewhere);
    Ok(())
}

#[tokio::test]
async fn list_waiting_requests_returns_not_found_when_space_id_is_noncanonical() {
    with_postgres(async |fixture| assert_noncanonical_waiting_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_noncanonical_waiting_space(fixture).await.unwrap()).await;
}

async fn assert_noncanonical_waiting_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let id = read_space(&fixture.state, &fixture.person, SPACE).await?.id;
    let response = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters {
            space: Some(id.replace('-', "")),
            ..Default::default()
        },
        None,
    )
    .await;
    assert!(matches!(response, Err(PersonRequestError::NotFound)));
    Ok(())
}

async fn assert_agent_waiting_policy(fixture: &Fixture, space: &str) -> anyhow::Result<()> {
    for space_id in [Some(space.to_owned()), None] {
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "list_requests",
                space_id: space_id.clone(),
            })),
            ..Gates::default()
        });
        let page = list_agent_waiting_requests(
            &state,
            &fixture.agent,
            PageOptions::new(None, None, PageSizes::default())?,
            WaitingRequestFilters {
                space: Some(SPACE.into()),
                ..Default::default()
            },
        )
        .await;
        if space_id.is_some() {
            let page = page?;
            assert!(page.items.is_empty() && page.elsewhere > 0);
        } else {
            assert!(
                matches!(page, Err(PersonRequestError::Caller(error)) if error.code() == "test.read_refused")
            );
        }
    }
    Ok(())
}

async fn assert_read_policy(fixture: &Fixture, request: &str) -> anyhow::Result<()> {
    let (request, space) =
        read_person_request_by_proposal_id(&fixture.state, &fixture.person, request).await?;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_request",
            space_id: Some(space.id.clone()),
        })),
        ..Gates::default()
    });
    assert_agent_waiting_policy(fixture, &space.id).await?;
    let caller = &fixture.person;
    let key = request
        .details
        .key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("space request key"))?;
    let id = &request.details.id;
    let key_read = read_person_request_in_namespace(&state, caller, key).await;
    let id_read = read_person_request_in_namespace(&state, caller, id).await;
    let space_read = read_person_request(&state, caller, SPACE, key).await;
    assert!(matches!(
        read_person_request_in_namespace(&state, caller, "R-1").await,
        Err(PersonRequestError::AmbiguousKey)
    ));
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "list_requests",
            space_id: None,
        })),
        ..Gates::default()
    });
    let counts = count_waiting_requests(&state, caller).await;
    let waiting = list_waiting_requests(
        &state,
        caller,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await;
    for error in [
        key_read.err(),
        id_read.err(),
        space_read.err(),
        counts.err(),
        waiting.err(),
    ] {
        let Some(PersonRequestError::Caller(error)) = error else {
            anyhow::bail!("Expected the Host read refusal");
        };
        assert_read_refusal(error);
    }
    Ok(())
}

struct RequestReadPolicy {
    calls: Mutex<Vec<(CallOperation, Option<String>)>>,
    rule: RefuseRead,
}

impl CallerPolicy for RequestReadPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        self.rule.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        async move {
            let request = match call.target {
                CallTarget::Object(TargetKind::Request, id) => Some(id.to_owned()),
                _ => None,
            };
            self.calls
                .lock()
                .map_err(|_| anyhow::anyhow!("Poisoned policy calls"))?
                .push((call.operation, request));
            self.rule.allow(transaction, call).await
        }
        .boxed()
    }
}

async fn assert_namespace_key_policy(fixture: &Fixture, proposal: &str) -> anyhow::Result<()> {
    let (request, _) =
        read_person_request_by_proposal_id(&fixture.state, &fixture.person, proposal).await?;
    let policy = Arc::new(RequestReadPolicy {
        calls: Mutex::default(),
        rule: RefuseRead {
            operation: "get_request",
            space_id: None,
        },
    });
    let state = fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        ..Gates::default()
    });
    let ambiguous = read_person_request_in_namespace(&state, &fixture.person, "R-1").await;
    assert!(
        matches!(ambiguous, Err(PersonRequestError::AmbiguousKey)),
        "{ambiguous:?}"
    );
    let matched = read_person_request_in_namespace(
        &state,
        &fixture.person,
        request
            .details
            .key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("space request key"))?,
    )
    .await;
    let missing = read_person_request_in_namespace(&state, &fixture.person, "R-999999").await;
    let Some(PersonRequestError::Caller(error)) = matched.err() else {
        anyhow::bail!("Expected the Host read refusal");
    };
    assert_read_refusal(error);
    let calls = policy
        .calls
        .lock()
        .map_err(|_| anyhow::anyhow!("Poisoned policy calls"))?
        .clone();
    assert_eq!(
        (missing.err().map(|error| error.code()), calls,),
        (
            Some("person_request.not_found"),
            vec![(CallOperation::Read("get_request"), Some(request.details.id))],
        ),
        "resolved keys ask once about the request; missing keys answer not found before policy"
    );
    Ok(())
}

#[tokio::test]
async fn read_person_request_in_namespace_refuses_agent_when_sign_in_names_no_agent() {
    with_sqlite(async |fixture, _| assert_unnamed_agent_key_refusal(fixture).await.unwrap()).await;
    with_postgres(async |fixture| assert_unnamed_agent_key_refusal(fixture).await.unwrap()).await;
}

async fn assert_unnamed_agent_key_refusal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    submit(&fixture.state, &fixture.person, "Guide").await?;
    let other = NewSpace::new("Other".into(), None)?;
    let other = create_space_as_owner(&fixture.state, &fixture.person, other).await?;
    let source = PersonRequestSource::Space(&other.slug);
    let entry = NewKnowledgeEntry::new("Guide".into(), None, "Summary".into(), "Text".into())?;
    let content = PersonRequestContent::Create {
        entry,
        rationale: None,
    };
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(write, &fixture.person, source, content).await
        })
        .await?;
    let unnamed = Caller {
        agent: None,
        agent_sign_in_id: Some(uuid::Uuid::now_v7().to_string()),
        ..fixture.person.clone()
    };
    let mut codes = Vec::new();
    for key in ["R-1", "R-999999"] {
        let read = read_person_request_in_namespace(&fixture.state, &unnamed, key).await;
        codes.push(read.err().map(|error| error.code()));
    }
    assert_eq!(codes, [Some("agent.not_named"); 2]);
    Ok(())
}

async fn assert_other_space_policy(fixture: &Fixture, proposal: &str) -> anyhow::Result<()> {
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other".into(), None)?,
    )
    .await?;
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(&other.slug),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Other entry".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let (request, _) =
        read_person_request_by_proposal_id(&fixture.state, &fixture.person, proposal).await?;
    let caller = &fixture.person;
    let key = request
        .details
        .key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("space request key"))?;
    let id = &request.details.id;
    let allowed = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_request",
            space_id: Some(other.id.clone()),
        })),
        ..Gates::default()
    });
    assert_eq!(
        read_person_request_in_namespace(&allowed, caller, key)
            .await?
            .details
            .id,
        *id
    );
    assert!(matches!(
        read_person_request_in_namespace(&allowed, caller, "R-1").await,
        Err(PersonRequestError::AmbiguousKey)
    ));
    Ok(())
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on unexpected responses"
)]
mod questions;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on unexpected responses"
)]
mod host_kinds;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on missing public outcomes"
)]
mod host_removal;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on unexpected responses"
)]
mod held_joins;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on unexpected responses"
)]
mod reminders;

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario assertions fail on unexpected responses"
)]
mod knowledge_proposals;

pub(super) struct ArchiveRequests {
    pub state: LibraryState,
    pub withdrawn: [String; 2],
    due: [String; 2],
    effects: Arc<host_kinds::Counts>,
}

pub(super) async fn archive_requests(fixture: &Fixture) -> anyhow::Result<ArchiveRequests> {
    use lorebay_core::{ActorChannel, RequestForm};
    use questions::{answer, backdate, hold_question};

    let person = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let ahead = SystemTime::now() + Duration::from_secs(60);
    let (state, effects) = host_kinds::registered_with(
        fixture,
        RequestForm::Question,
        Gates {
            clock: Some(Arc::new(StepClock::at(ahead))),
            ..Gates::default()
        },
    );
    let host = host_kinds::hold(&state, fixture, &person, None).await?;
    let plain = hold_question(fixture, &person).await?;
    let live = hold_question(fixture, &person).await?;
    for request in [&plain, &live] {
        let words = serde_json::to_value(&request.request.details.words)?;
        answer(
            fixture,
            &person,
            &request.request.details.id,
            serde_json::json!({"option":words["options"][0]["id"],"hold":true}),
        )
        .await?;
    }
    let plain = plain.request.details.id;
    backdate(fixture, &plain).await?;
    backdate(fixture, &host).await?;
    let independent = submit(&state, &person, "independent.md").await?;
    Ok(ArchiveRequests {
        state,
        effects,
        due: [plain, host],
        withdrawn: [
            independent.person_request.details.id,
            live.request.details.id,
        ],
    })
}

impl ArchiveRequests {
    pub(super) fn host_effects(&self) -> usize {
        self.effects.effect.load(Ordering::SeqCst)
    }

    pub(super) async fn check(&self, fixture: &Fixture) -> anyhow::Result<()> {
        use lorebay_core::PersonRequestStatus::{Resolved, Withdrawn};
        for id in &self.due {
            let item = read_person_request(&self.state, &fixture.person, SPACE, id).await?;
            assert_eq!(item.details.status, Resolved);
            assert_eq!(item.details.hold.context("settled hold")?.state, "settled");
        }
        let [person, agent] = &self.withdrawn;
        for id in [person, agent] {
            let item = read_person_request(&self.state, &fixture.person, SPACE, id).await?;
            assert_eq!(item.details.status, Withdrawn);
            if id == agent {
                assert_eq!(
                    item.details.hold.context("returned hold")?.state,
                    "taken_back"
                );
            }
        }
        assert_eq!(self.host_effects(), 1);
        Ok(())
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "integration assertions require successful public outcomes"
)]
mod held_not_me;

#[expect(
    clippy::unwrap_used,
    reason = "integration assertions require successful public outcomes"
)]
pub(super) mod relays;

#[expect(
    clippy::unwrap_used,
    reason = "integration assertions require successful public outcomes"
)]
mod verdict_relays;

mod keywords;

#[expect(
    clippy::unwrap_used,
    reason = "integration assertions require successful public outcomes"
)]
mod join_offers;

#[expect(
    clippy::unwrap_used,
    reason = "integration assertions require successful public outcomes"
)]
mod not_me_click_only;
