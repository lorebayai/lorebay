use chrono::{TimeDelta, Timelike, Utc};
use futures_util::future::try_join_all;
use lorebay_core::{
    AgentIdentity, ApprovePersonRequestOutcome, AskQuestion, Caller, CancelTaskInput, CreatedTask,
    DeclineReason, DisplayNameChange, Event, KnowledgeChanges, KnowledgeEntryState,
    KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewCheckpoint, NewKnowledgeEntry,
    NewSpace, NewTask, PageOptions, PersonDetails, PersonGrantChanges, PersonRequest,
    PersonRequestAction, PersonRequestContent, PersonRequestError, PersonRequestFilters,
    PersonRequestRejection, PersonRequestRevision, PersonRequestSource, PersonRequestStatus,
    PersonRequestTarget, Position, ProposalRevisionsTarget, RevisedPersonRequest, SpaceAccessError,
    SpaceChanges, SpaceMemberError, SpaceRole, SpaceRoleCapInput, SubmittedPersonRequest,
    TaskCancelCode, TaskCancelReason, TaskChanges, TaskEnding, TaskFinishInput, TaskOutlineContent,
    TaskOutlineInput, TaskResultDraft, TaskResultInput, TaskSettings, TaskTitle, TenantKind,
    VersionedKnowledgeTarget, WriteOperation, add_checkpoint, add_person, add_space_member,
    approve_person_request, ask_question, cancel_task, change_knowledge_entry,
    change_lapsed_claims, change_person, change_person_grants, change_space, change_space_role_cap,
    change_task, claim_task, create_knowledge_entry, create_space_as_owner,
    create_space_as_owner_in, create_task, decode_task_id, delete_knowledge_entry, delete_task,
    deliver_ordinary_arrivals, finish_task, list_arrivals, list_knowledge_versions,
    list_person_requests, list_request_revisions, move_knowledge_entry, person_by_id, plan_task,
    read_events, read_knowledge_entry, read_person_request, read_role, read_space, read_task,
    read_task_outline, record_session_start_floor, reject_person_request, remove_person,
    remove_person_as, remove_space_member, revise_person_request, roll_back_knowledge_entry,
    rule_knowledge, submit_person_request, submit_person_requests, withdraw_person_request,
};
use lorebay_core::{RemovalConfirmation, SpaceVisibility, preview_person_departure};
use lorebay_http::PageSizes;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::time::timeout;
use uuid::Uuid;

use super::super::catch_up::{
    index_change_at, read_seen, seen_at, shared_channel_state, space_counts,
};
use super::super::events::{WAIT, eventually};
use super::super::helpers::{
    Fixture, Gates, Pause, Records, RefuseRead, SPACE, admit_agent, browser,
    change_space_member_role, complete, page, put, register, target,
    wait_for_database_lock_waiters, wait_for_events, with_postgres, with_sqlite,
};
use super::super::task_claims::StepClock;
use crate::space_hold::hold_for_review;

#[tokio::test]
async fn read_task_outline_moves_decided_proposals_from_the_shelf() {
    with_postgres(check_outline_proposals).await;
    with_sqlite(async |fixture, _| check_outline_proposals(fixture).await).await;
}

async fn check_outline_proposals(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Record a guide").await;
    let proposal = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(&task)),
                create("A guide")?,
            )
            .await
        })
        .await
        .unwrap();
    let id = &proposal.person_request.details.id;
    let read = async || {
        read_task_outline(
            &fixture.state,
            &fixture.person,
            SPACE,
            &task.key,
            TaskOutlineInput::builder().build(),
        )
        .await
        .unwrap()
    };
    let pending = read().await;
    let header = pending.header.unwrap();
    assert_eq!(header.proposals[0].details.id, *id);
    assert!(header.waits.is_empty());
    assert!(pending.objects.iter().all(|object| object.id != *id));

    decide(fixture, &fixture.person, &proposal.proposal_ids[0])
        .await
        .unwrap();
    let decided = read().await;
    assert!(decided.header.unwrap().proposals.is_empty());
    assert!(decided.objects.iter().any(|object| object.id == *id
        && matches!(&object.content, TaskOutlineContent::Outcome(request) if request.details.resolution.is_some())));
}

pub(crate) async fn cross_tenant_pass(fixture: &Fixture, other: &Caller) -> anyhow::Result<()> {
    let protected = proposal(fixture, other, "Protected request").await?;
    let key = protected
        .person_request
        .details
        .key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("space request key"))?;
    let before = read_person_request(&fixture.state, other, SPACE, key).await?;
    pass_in_first_tenant(fixture).await?;
    let after = read_person_request(&fixture.state, other, SPACE, key).await?;
    assert_eq!(serde_json::to_value(after)?, serde_json::to_value(before)?);
    Ok(())
}

#[tokio::test]
async fn submit_routes_new_requests_in_turn_and_keeps_open_task_batch() {
    with_postgres(async |fixture| route_and_batch(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| route_and_batch(fixture).await.unwrap()).await;
}

async fn route_and_batch(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let first = proposal(fixture, &fixture.person, "First").await?;
    let second = proposal(fixture, &fixture.person, "Second").await?;
    let third = proposal(fixture, &fixture.person, "Third").await?;
    assert_eq!(
        first.person_request.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        second.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    assert_eq!(
        third.person_request.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    independent_spaces(fixture, &bob, &third.person_request).await?;
    cross_space_task_is_hidden(fixture, &bob).await?;
    concurrent_openings(fixture, &bob).await?;
    task_batch(fixture, &bob).await?;
    withdrawal_paths(fixture, &bob).await?;
    decide(fixture, &bob, &first.proposal_ids[0]).await?;
    assert_request_event_kinds(
        fixture,
        &first.person_request.details.id,
        &[
            "knowledge.proposed",
            "request.created",
            "knowledge.approved",
            "request.resolved",
        ],
        (&fixture.person, &fixture.person.person_id, false),
    )
    .await?;
    proposal_contract(fixture).await
}

async fn independent_spaces(
    fixture: &Fixture,
    bob: &Caller,
    previous: &PersonRequest,
) -> anyhow::Result<()> {
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other space".into(), None)?,
    )
    .await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        &other.slug,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        &other.slug,
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    let submit = async |space: &str, name: &str| {
        fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.person,
                    PersonRequestSource::Space(space),
                    person_content(name)?,
                )
                .await
            })
            .await
    };
    let first = submit(&other.slug, "Other first").await?;
    let team = submit(SPACE, "Team keeps its turn").await?;
    let second = submit(&other.slug, "Other second").await?;
    assert_eq!(
        first.person_request.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        team.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    assert_eq!(
        second.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    let unchanged =
        read_person_request(&fixture.state, &fixture.person, SPACE, &previous.details.id).await?;
    assert_eq!(
        unchanged.details.waits_on.as_ref().map(|person| &person.id),
        previous.details.waits_on.as_ref().map(|person| &person.id)
    );
    Ok(())
}

async fn concurrent_openings(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let KnowledgeWriteOutcome::Direct(existing) = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Existing target")?)
                .await
        })
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    let one = fixture.task("First opening").await;
    let two = fixture.task("Second opening").await;
    let open = async |task: &CreatedTask, name: &str| {
        fixture
            .state
            .run_write(async |write| {
                submit_person_requests(
                    write,
                    &fixture.agent,
                    PersonRequestSource::Task(target(task)),
                    vec![
                        PersonRequestContent::Change {
                            target: VersionedKnowledgeTarget::new(
                                KnowledgeTarget::new(None, Some(existing.entry.id.clone()))?,
                                1,
                            )?,
                            changes: KnowledgeChanges::new(
                                None,
                                lorebay_core::DisplayNameChange::Keep,
                                None,
                                Some(name.to_owned()),
                                None,
                            )?,
                            rationale: Some("Improve the guide".to_owned()),
                        },
                        create(name)?,
                    ],
                )
                .await
            })
            .await
    };
    let (one, two) = tokio::try_join!(open(&one, "Parallel one"), open(&two, "Parallel two"))?;
    let one = one.into_iter().next().unwrap();
    let two = two.into_iter().next().unwrap();
    assert_eq!(one.person_request.details.proposals.len(), 2);
    assert_eq!(two.person_request.details.proposals.len(), 2);
    assert_ne!(one.person_request.details.id, two.person_request.details.id);
    let waiters: BTreeSet<_> = [one, two]
        .into_iter()
        .map(|request| request.person_request.details.waits_on.unwrap().id)
        .collect();
    assert_eq!(
        waiters,
        BTreeSet::from([fixture.person.person_id.clone(), bob.person_id.clone()])
    );
    Ok(())
}

async fn task_batch(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let task = fixture.task("Review both changes").await;
    let submit = async |name: &str| {
        fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.agent,
                    PersonRequestSource::Task(target(&task)),
                    create(name)?,
                )
                .await
            })
            .await
    };
    let one = submit("Task one").await?;
    let two = submit("Task two").await?;
    assert_eq!(one.person_request.details.id, two.person_request.details.id);
    assert_eq!(
        one.person_request.details.waits_on.as_ref().unwrap().id,
        two.person_request.details.waits_on.as_ref().unwrap().id
    );
    assert_ne!(one.proposal_ids, two.proposal_ids);
    assert!(two.person_request.details.target.is_none());
    assert_eq!(two.person_request.details.proposals.len(), 2);
    let partial = decide(fixture, bob, &one.proposal_ids[0]).await?;
    assert_eq!(partial.details.status, PersonRequestStatus::Pending);
    assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
    let final_request = fixture
        .state
        .run_write(async |write| {
            reject_person_request(
                write,
                bob,
                SPACE,
                &two.proposal_ids[0],
                rejection(submitted_hash(&two, 0), "Unneeded")?,
            )
            .await
        })
        .await?;
    assert_finished_batch(fixture, &task, &final_request.request).await?;
    let reopened = submit("Task three").await?;
    assert_ne!(
        reopened.person_request.details.id,
        one.person_request.details.id
    );
    assert_ne!(
        reopened
            .person_request
            .details
            .waits_on
            .as_ref()
            .unwrap()
            .id,
        one.person_request.details.waits_on.as_ref().unwrap().id
    );
    Ok(())
}

async fn assert_finished_batch(
    fixture: &Fixture,
    task: &CreatedTask,
    final_request: &PersonRequest,
) -> anyhow::Result<()> {
    assert_eq!(final_request.details.status, PersonRequestStatus::Resolved);
    assert_eq!(
        final_request.details.proposals[0].status,
        PersonRequestStatus::Approved
    );
    assert_eq!(
        final_request.details.proposals[1].status,
        PersonRequestStatus::Rejected
    );
    assert!(final_request.details.target.is_none());
    assert_eq!(
        final_request
            .details
            .resolution
            .as_ref()
            .map(|resolution| resolution.decision.as_str()),
        Some("decline_knowledge")
    );
    assert_eq!(fixture.read(task).await.task.state.as_str(), "working");
    assert_request_event_kinds(
        fixture,
        &final_request.details.id,
        &[
            "knowledge.proposed",
            "request.created",
            "knowledge.proposed",
            "knowledge.approved",
            "knowledge.declined",
            "request.resolved",
        ],
        (
            &fixture.agent,
            &final_request.details.waits_on.as_ref().unwrap().id,
            false,
        ),
    )
    .await
}

#[tokio::test]
async fn proposed_entries_keep_identity_and_release_declined_paths() {
    with_postgres(async |fixture| proposed_identity(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| proposed_identity(fixture).await.unwrap()).await;
}

async fn assert_proposed_visibility(
    fixture: &Fixture,
    lookup: &KnowledgeTarget,
) -> anyhow::Result<()> {
    let proposed =
        lorebay_core::read_knowledge_entry(&fixture.state, &fixture.person, SPACE, lookup.clone())
            .await?;
    assert_eq!(proposed.state, KnowledgeEntryState::Proposed);
    assert!(
        proposed.version.is_none() && proposed.content.is_none() && proposed.provenance.is_none()
    );
    assert_eq!(
        lorebay_core::read_knowledge_entry(&fixture.state, &fixture.agent, SPACE, lookup.clone())
            .await
            .unwrap_err()
            .code(),
        "knowledge.not_found"
    );
    assert_eq!(
        list_knowledge_versions(
            &fixture.state,
            &fixture.agent,
            SPACE,
            lookup.clone(),
            PageOptions::new(None, Some("invalid".into()), PageSizes::default())?
        )
        .await
        .unwrap_err()
        .code(),
        "knowledge.not_found"
    );
    Ok(())
}

async fn proposed_identity(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                vec![create("Guide")?, create("Other")?],
            )
            .await
        })
        .await?;
    assert_eq!(submitted.len(), 1);
    let parent = &submitted[0];
    let entry = &parent.person_request.details.proposals[0].target;
    assert_eq!(entry.key.as_deref(), Some("K-1"));
    assert_eq!(entry.version, Some(1));
    let lookup = KnowledgeTarget::new(None, Some(entry.id.clone()))?;
    assert_proposed_visibility(fixture, &lookup).await?;
    assert_name_taken_by_proposal(fixture, parent).await?;
    fixture
        .state
        .run_write(async |write| {
            reject_person_request(
                write,
                &fixture.person,
                SPACE,
                &parent.proposal_ids[0],
                rejection(
                    parent.person_request.details.proposals[0].hash.clone(),
                    "Different approach",
                )?,
            )
            .await
        })
        .await?;
    let KnowledgeWriteOutcome::Direct(replacement) = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
        })
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    assert_ne!(replacement.entry.id, entry.id);
    assert_eq!(replacement.entry.key, "K-3");
    assert_declined_identity(fixture, &parent.person_request.details.id, entry, lookup).await?;
    retained_entry_paths(fixture, &replacement.entry).await?;
    resolve_batch_and_check_isolation(fixture, parent).await
}

async fn assert_name_taken_by_proposal(
    fixture: &Fixture,
    parent: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    let request_key = parent.person_request.details.key.as_deref().unwrap();
    let request_id = parent.person_request.details.id.as_str();
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    for caller in [&fixture.person, &bob] {
        let taken = fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(write, caller, SPACE, new_entry("GUIDE")?).await
            })
            .await
            .unwrap_err();
        assert_eq!(taken.code(), "knowledge.name_taken");
        assert!(
            matches!(
                &taken,
                lorebay_core::KnowledgeError::NameTakenByProposal {
                    request_key: key,
                    request_id: id,
                } if key == request_key && id == request_id
            ),
            "{taken:?}"
        );
    }
    Ok(())
}

async fn assert_declined_identity(
    fixture: &Fixture,
    request_id: &str,
    entry: &lorebay_core::PersonRequestEntry,
    lookup: KnowledgeTarget,
) -> anyhow::Result<()> {
    let declined =
        lorebay_core::read_knowledge_entry(&fixture.state, &fixture.person, SPACE, lookup.clone())
            .await;
    assert_eq!(declined.unwrap_err().code(), "knowledge.not_found");
    let history = lorebay_core::list_knowledge_versions(
        &fixture.state,
        &fixture.person,
        SPACE,
        lookup,
        page(),
    )
    .await;
    assert_eq!(history.unwrap_err().code(), "knowledge.not_found");
    let request = read_person_request(&fixture.state, &fixture.person, SPACE, request_id).await?;
    assert_eq!(request.details.proposals[0].target.id, entry.id);
    assert_eq!(request.details.proposals[0].target.key, entry.key);
    Ok(())
}

async fn resolve_batch_and_check_isolation(
    fixture: &Fixture,
    parent: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    let approved = decide(fixture, &fixture.person, &parent.proposal_ids[1]).await?;
    assert_request_event_kinds(
        fixture,
        &parent.person_request.details.id,
        &[
            "knowledge.proposed",
            "request.created",
            "knowledge.declined",
            "knowledge.approved",
            "request.resolved",
        ],
        (
            &fixture.agent,
            &parent.person_request.details.waits_on.as_ref().unwrap().id,
            false,
        ),
    )
    .await?;
    let other = &approved.details.proposals[1].target;
    assert_eq!(
        other.id,
        parent.person_request.details.proposals[1].target.id
    );
    assert_eq!(other.key.as_deref(), Some("K-2"));
    assert_eq!(other.version, Some(1));
    let new_parent = proposal(fixture, &fixture.agent, "Third").await?;
    assert_ne!(
        new_parent.person_request.details.id,
        parent.person_request.details.id
    );
    let people = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.person,
                PersonRequestSource::Space(SPACE),
                vec![person_content("Human one")?, person_content("Human two")?],
            )
            .await
        })
        .await?;
    assert_eq!(people.len(), 2);
    assert_ne!(
        people[0].person_request.details.id,
        people[1].person_request.details.id
    );
    failed_batch_is_atomic(fixture).await
}

async fn failed_batch_is_atomic(fixture: &Fixture) -> anyhow::Result<()> {
    let before = lorebay_core::list_person_requests(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        lorebay_core::PersonRequestFilters::new(None, None)?,
    )
    .await?;
    let refused = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                vec![create("Atomic")?, create("Guide")?],
            )
            .await
        })
        .await;
    assert_eq!(refused.unwrap_err().code(), "knowledge.name_taken");
    let after = lorebay_core::list_person_requests(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        lorebay_core::PersonRequestFilters::new(None, None)?,
    )
    .await?;
    assert_eq!(
        serde_json::to_value(before.items)?,
        serde_json::to_value(after.items)?
    );
    assert_eq!(
        proposal(fixture, &fixture.person, "Atomic")
            .await?
            .person_request
            .details
            .target
            .unwrap()
            .key
            .as_deref(),
        Some("K-7")
    );
    Ok(())
}

#[tokio::test]
async fn revise_request_selects_one_child_and_preserves_parent_and_neighbors() {
    with_postgres(async |fixture| selected_revision(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| selected_revision(fixture).await.unwrap()).await;
}

fn assert_selected_revision(
    parent: &PersonRequest,
    changed: &RevisedPersonRequest,
    submitted: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    assert_eq!(changed.proposal_id, submitted.proposal_ids[1]);
    assert_eq!(changed.person_request.details.id, parent.details.id);
    assert_eq!(
        changed.person_request.details.waits_on.as_ref().unwrap().id,
        parent.details.waits_on.as_ref().unwrap().id
    );
    for index in [0, 2] {
        assert_eq!(
            serde_json::to_value(&changed.person_request.details.proposals[index])?,
            serde_json::to_value(&parent.details.proposals[index])?
        );
    }
    assert_eq!(changed.person_request.details.proposals[1].revision, 2);
    assert_eq!(
        changed.person_request.details.proposals[1]
            .new_summary
            .as_deref(),
        Some("Revised")
    );
    Ok(())
}

async fn selected_revision(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let parents = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                vec![create("One")?, create("Two")?, create("Three")?],
            )
            .await
        })
        .await?;
    let submitted = &parents[0];
    let parent = &submitted.person_request;
    let changed = fixture
        .state
        .run_write(async |write| {
            revise_person_request(
                write,
                &fixture.agent,
                SPACE,
                &parent.details.id,
                PersonRequestRevision {
                    proposal_id: submitted.proposal_ids[1].clone(),
                    changes: Some(lorebay_core::KnowledgeChanges::new(
                        None,
                        lorebay_core::DisplayNameChange::Keep,
                        Some("Revised".into()),
                        None,
                        None,
                    )?),
                },
            )
            .await
        })
        .await?;
    assert_eq!(
        changed.person_request.details.proposals[1].rationale,
        parent.details.proposals[1].rationale
    );
    assert_selected_revision(parent, &changed, submitted)?;
    refuse_stale_and_wrong_child(fixture, submitted).await?;
    proposer_only_revision(fixture, submitted).await
}

async fn refuse_stale_and_wrong_child(
    fixture: &Fixture,
    submitted: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    let parent = &submitted.person_request;
    let refused = fixture
        .state
        .run_write(async |write| {
            approve_person_request(
                write,
                &fixture.person,
                SPACE,
                &submitted.proposal_ids[1],
                (
                    submitted.person_request.details.proposals[1].hash.clone(),
                    None,
                ),
            )
            .await
        })
        .await;
    assert_eq!(refused.unwrap_err().code(), "knowledge.proposal_changed");
    let other = proposal(fixture, &fixture.person, "Another parent").await?;
    let mismatch = fixture
        .state
        .run_write(async |write| {
            revise_person_request(
                write,
                &fixture.person,
                SPACE,
                &other.person_request.details.id,
                PersonRequestRevision {
                    proposal_id: submitted.proposal_ids[1].clone(),
                    changes: None,
                },
            )
            .await
        })
        .await;
    assert_eq!(mismatch.unwrap_err().code(), "person_request.not_found");
    assert_eq!(
        read_person_request(&fixture.state, &fixture.person, SPACE, &parent.details.id)
            .await?
            .details
            .proposals[1]
            .revision,
        2
    );
    Ok(())
}

#[tokio::test]
async fn list_request_revisions_keeps_each_superseded_revision() {
    with_postgres(async |fixture| superseded_revisions(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| superseded_revisions(fixture).await.unwrap()).await;
}

async fn superseded_revisions(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (id, proposal) = revised_twice(fixture).await?;
    let target = ProposalRevisionsTarget::builder()
        .space(SPACE)
        .request(id.as_str())
        .proposal_id(Some(proposal.as_str()))
        .build();

    let read = async |caller: &Caller, cursor: Option<String>| {
        let page = PageOptions::builder()
            .page_size(2_u64)
            .cursor(cursor)
            .build();
        list_request_revisions(&fixture.state, caller, target.clone(), page).await
    };
    let first = read(&fixture.person, None).await?;
    let last = read(&fixture.person, first.next_cursor.clone()).await?;
    assert_eq!(last.next_cursor, None);
    let items: Vec<_> = first.items.into_iter().chain(last.items).collect();
    let kept: Vec<_> = items
        .iter()
        .map(|item| {
            assert_eq!(item.author.id, fixture.agent.person_id);
            assert_eq!(item.agent, fixture.agent.agent);
            assert!(item.at > 0);
            assert_eq!(item.rationale.as_deref(), Some("Improve the guide"));
            (
                (item.revision, item.current, item.base_version),
                (item.content.as_deref(), item.summary.as_deref()),
            )
        })
        .collect();
    assert_eq!(
        kept,
        [
            ((3, true, Some(2)), (Some("Second"), Some("Revised"))),
            ((2, false, Some(1)), (Some("Second"), Some("Revised"))),
            ((1, false, Some(1)), (Some("First"), None)),
        ]
    );
    let outsider = person(fixture, "outsider").await?;
    let refused = read(&outsider, None).await.unwrap_err();
    assert_eq!(refused.code(), "space.not_found");

    let refusing = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "list_request_revisions",
            space_id: None,
        })),
        ..Gates::default()
    });
    let page = PageOptions::builder().page_size(2_u64).cursor(None).build();
    let refused = list_request_revisions(&refusing, &fixture.person, target, page).await;
    assert_eq!(refused.unwrap_err().code(), "test.read_refused");
    Ok(())
}

// A revision over changed words, then a revision with content onto the entry's newer version.
async fn revised_twice(fixture: &Fixture) -> anyhow::Result<(String, String)> {
    let (key, submitted) = proposed_content_change(fixture).await?;
    let id = submitted.person_request.details.id.clone();
    let proposal = submitted.proposal_ids[0].clone();
    let revise = async |changes| {
        fixture
            .state
            .run_write(async |write| {
                let revision = PersonRequestRevision {
                    proposal_id: proposal.clone(),
                    changes,
                };
                revise_person_request(write, &fixture.agent, SPACE, &id, revision).await
            })
            .await
    };
    revise(Some(content_and_summary("Second", Some("Revised"))?)).await?;
    fixture
        .state
        .run_write(async |write| {
            let changes = content_and_summary("Landed", None)?;
            let target = versioned_target(&key, 1)?;
            change_knowledge_entry(write, &fixture.person, SPACE, target, changes).await
        })
        .await?;
    revise(Some(content_and_summary("Second", Some("Revised"))?)).await?;
    Ok((id, proposal))
}

#[tokio::test]
async fn revise_outdated_change_refuses_no_fields() {
    with_sqlite(async |fixture, _| assert_outdated_refused(fixture, None).await.unwrap()).await;
}

#[tokio::test]
async fn revise_outdated_change_refuses_summary_only() {
    let summary = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some("New".into()),
        None,
        None,
    )
    .unwrap();
    with_sqlite(async |fixture, _| {
        assert_outdated_refused(fixture, Some(summary))
            .await
            .unwrap()
    })
    .await;
}

#[tokio::test]
async fn revise_outdated_change_with_content_compares_with_latest() {
    with_postgres(async |fixture| outdated_content_revision(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| outdated_content_revision(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn revise_outdated_delete_refreshes_without_content() {
    with_sqlite(async |fixture, _| outdated_delete_refresh(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn revise_fresh_change_allows_summary_only() {
    with_sqlite(async |fixture, _| fresh_summary_revision(fixture).await.unwrap()).await;
}

async fn outdated_change(fixture: &Fixture) -> anyhow::Result<(String, SubmittedPersonRequest)> {
    fixture.space().await;
    let (key, submitted) = proposed_content_change(fixture).await?;
    fixture
        .state
        .run_write(async |write| {
            let target = versioned_target(&key, 1)?;
            change_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                target,
                content_and_summary("Landed", None)?,
            )
            .await
        })
        .await?;
    Ok((key, submitted))
}

async fn call_revise(
    fixture: &Fixture,
    submitted: &SubmittedPersonRequest,
    changes: Option<KnowledgeChanges>,
) -> Result<RevisedPersonRequest, PersonRequestError> {
    let id = &submitted.person_request.details.id;
    let revision = PersonRequestRevision {
        proposal_id: submitted.proposal_ids[0].clone(),
        changes,
    };
    fixture
        .state
        .run_write(async |write| {
            revise_person_request(write, &fixture.agent, SPACE, id, revision).await
        })
        .await
}

async fn assert_outdated_refused(
    fixture: &Fixture,
    changes: Option<KnowledgeChanges>,
) -> anyhow::Result<()> {
    let (_, submitted) = outdated_change(fixture).await?;
    let error = call_revise(fixture, &submitted, changes).await.unwrap_err();
    assert_eq!(error.code(), "knowledge.proposal_out_of_date");
    assert!(
        error.message().english().contains("version 2"),
        "{}",
        error.message().english()
    );
    let current = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &submitted.person_request.details.id,
    )
    .await?;
    assert_eq!(current.details.proposals[0].outdated, Some(true));
    assert_eq!(current.details.proposals[0].base_version, Some(1));
    Ok(())
}

async fn outdated_content_revision(fixture: &Fixture) -> anyhow::Result<()> {
    let (_, submitted) = outdated_change(fixture).await?;
    let first_hash = submitted.person_request.details.proposals[0].hash.clone();
    let revised = call_revise(
        fixture,
        &submitted,
        Some(content_and_summary("First", None)?),
    )
    .await?;
    assert!(revised.was_outdated);
    let proposal = &revised.person_request.details.proposals[0];
    assert_eq!(proposal.outdated, Some(false));
    assert_eq!(proposal.base_version, Some(2));
    assert!(proposal.revised_at.is_some());
    assert_ne!(proposal.hash, first_hash);
    let diff = serde_json::to_string(&revised.person_request.details.words)?;
    assert!(diff.contains("Landed") && diff.contains("First"), "{diff}");
    let refused = fixture
        .state
        .run_write(async |write| {
            approve_person_request(
                write,
                &fixture.person,
                SPACE,
                &submitted.proposal_ids[0],
                (first_hash, None),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "knowledge.proposal_changed");
    Ok(())
}

async fn outdated_delete_refresh(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let created = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Remove")?).await
        })
        .await?;
    let key = direct_entry(created)?.entry.key;
    let submitted = fixture
        .state
        .run_write(async |write| {
            let content = PersonRequestContent::Delete {
                target: versioned_target(&key, 1)?,
                rationale: Some("Drop it".into()),
            };
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                content,
            )
            .await
        })
        .await?;
    fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                versioned_target(&key, 1)?,
                content_and_summary("Edited", None)?,
            )
            .await
        })
        .await?;
    let revised = call_revise(fixture, &submitted, None).await?;
    assert!(revised.was_outdated);
    assert_eq!(
        revised.person_request.details.proposals[0].outdated,
        Some(false)
    );
    Ok(())
}

async fn fresh_summary_revision(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (_, submitted) = proposed_content_change(fixture).await?;
    let summary = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some("Summary".into()),
        None,
        None,
    )?;
    let revised = call_revise(fixture, &submitted, Some(summary)).await?;
    assert!(!revised.was_outdated);
    assert_eq!(
        revised.person_request.details.proposals[0]
            .new_summary
            .as_deref(),
        Some("Summary")
    );
    Ok(())
}

async fn proposed_content_change(
    fixture: &Fixture,
) -> anyhow::Result<(String, SubmittedPersonRequest)> {
    let created = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
        })
        .await?;
    let key = direct_entry(created)?.entry.key;
    let submitted = fixture
        .state
        .run_write(async |write| {
            let content = PersonRequestContent::Change {
                target: versioned_target(&key, 1)?,
                changes: content_and_summary("First", None)?,
                rationale: Some("Improve the guide".to_owned()),
            };
            let source = PersonRequestSource::Space(SPACE);
            submit_person_request(write, &fixture.agent, source, content).await
        })
        .await?;
    Ok((key, submitted))
}

fn content_and_summary(
    content: &str,
    summary: Option<&str>,
) -> Result<KnowledgeChanges, lorebay_core::KnowledgeInputError> {
    KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        summary.map(str::to_owned),
        Some(content.into()),
        None,
    )
}

#[tokio::test]
async fn member_eligibility_changes_pass_requests_to_correct_lead() {
    with_postgres(async |fixture| eligibility(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| eligibility(fixture).await.unwrap()).await;
}

async fn pass_in_first_tenant(fixture: &Fixture) -> anyhow::Result<()> {
    let lead = person(fixture, "lead").await?;
    member(fixture, "lead", SpaceRole::Admin).await?;
    proposal(fixture, &fixture.person, "First request").await?;
    let waiting = proposal(fixture, &fixture.person, "Second request").await?;
    assert_eq!(
        waiting.person_request.details.waits_on.as_ref().unwrap().id,
        lead.person_id
    );
    let records = Records::default();
    let state = fixture.recording_state(&records);
    change_space_member_role(&state, &fixture.person, SPACE, "lead", SpaceRole::Viewer).await?;
    let passed = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        waiting
            .person_request
            .details
            .key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("space request key"))?,
    )
    .await?;
    assert_eq!(
        passed.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert!(
        records
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .any(|record| record.operation == WriteOperation::PassPersonRequest)
    );
    Ok(())
}

async fn eligibility(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let carol = person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Contributor).await?;
    proposal(fixture, &carol, "First").await?;
    let waiting = proposal(fixture, &carol, "Second").await?;
    let key = waiting
        .person_request
        .details
        .key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("space request key"))?;
    assert_eq!(
        waiting.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    assert_eq!(
        read_person_request(&fixture.state, &carol, SPACE, key)
            .await?
            .details
            .waits_on
            .as_ref()
            .unwrap()
            .id,
        bob.person_id
    );
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let passed = read_person_request(&fixture.state, &carol, SPACE, key).await?;
    assert_eq!(
        passed.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(passed.details.assignments.len(), 1);
    assert_eq!(
        passed.details.assignments[0].from.as_ref().unwrap().id,
        bob.person_id
    );
    assert_eq!(passed.details.assignments[0].cause, "role_changed");
    own_party_contributor_passes_on(fixture, &bob).await?;
    removal_passes_to_lead(fixture, &bob, &carol, key).await
}

async fn removal_passes_to_lead(
    fixture: &Fixture,
    bob: &Caller,
    carol: &Caller,
    request_key: &str,
) -> anyhow::Result<()> {
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    let same = read_person_request(&fixture.state, carol, SPACE, request_key).await?;
    assert_eq!(same.details.assignments.len(), 1);
    let mut next = proposal(fixture, carol, "Third").await?;
    if next.person_request.details.waits_on.as_ref().unwrap().id != bob.person_id {
        next = proposal(fixture, carol, "Fourth").await?;
    }
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "carol",
        SpaceRole::Owner,
    )
    .await?;
    remove_space_member(
        &fixture.state,
        carol,
        SPACE,
        "bob",
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let handed = read_person_request(
        &fixture.state,
        carol,
        SPACE,
        &next.person_request.details.id,
    )
    .await?;
    assert_eq!(
        handed.details.waits_on.as_ref().unwrap().id,
        carol.person_id
    );
    assert_ne!(
        handed.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        handed.details.assignments.last().unwrap().cause,
        "member_removed"
    );
    self_leave_passes_to_remaining_owner(fixture, carol, &handed).await
}

async fn self_leave_passes_to_remaining_owner(
    fixture: &Fixture,
    leaving: &Caller,
    before: &PersonRequest,
) -> anyhow::Result<()> {
    remove_space_member(
        &fixture.state,
        leaving,
        SPACE,
        "carol",
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let after =
        read_person_request(&fixture.state, &fixture.person, SPACE, &before.details.id).await?;
    assert_eq!(
        after.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        after.details.assignments.len(),
        before.details.assignments.len() + 1
    );
    assert_eq!(
        after.details.assignments.last().unwrap().cause,
        "member_left"
    );
    Ok(())
}

#[tokio::test]
async fn last_owner_leaving_makes_the_admins_owners() {
    with_postgres(async |fixture| admins_take_over(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| admins_take_over(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn remove_person_lifts_grants_and_cap() {
    with_postgres(async |fixture| clears_person_access(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| clears_person_access(fixture).await.unwrap()).await;
}

async fn clears_person_access(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let person = &fixture.person;
    let state = &fixture.state;
    let capped = state
        .run_write(async |write| {
            change_person_grants(
                write,
                &person.tenant_id,
                TenantKind::Org,
                &person.person_id,
                PersonGrantChanges::new(Some(Some("first".into())))?.reach(Some(true)),
            )
            .await?;
            Ok::<_, anyhow::Error>(
                change_space_role_cap(
                    write,
                    &person.tenant_id,
                    TenantKind::Org,
                    &person.person_id,
                    SpaceRoleCapInput::new(Some(SpaceRole::Owner), "Team policies")?,
                    true,
                )
                .await?,
            )
        })
        .await?;
    assert!(capped.person.grants.reach);
    assert_eq!(
        capped.person.grants.takes_ownerless.as_deref(),
        Some("first")
    );
    assert!(capped.person.space_role_cap.is_some());
    let removed = state
        .run_write(async |write| remove_person(write, &person.tenant_id, &person.person_id).await)
        .await?;
    assert!(removed.removed_at.is_some());
    assert!(!removed.grants.reach);
    assert!(removed.grants.takes_ownerless.is_none());
    assert!(removed.space_role_cap.is_none());
    let events = committed_request_events(fixture, "person.removed", 1).await?;
    let cleared_grants = events
        .iter()
        .rfind(|event| event.kind == "person.grants_changed")
        .unwrap();
    assert_eq!(cleared_grants.metadata["before"]["reach"], true);
    assert_eq!(cleared_grants.metadata["after"]["reach"], false);
    let cleared_cap = events
        .iter()
        .rfind(|event| event.kind == "person.space_role_cap_changed")
        .unwrap();
    assert_eq!(
        cleared_cap.metadata["before"]["space_role_cap"]["role"],
        "owner"
    );
    assert_eq!(cleared_cap.metadata["after"]["space_role_cap"], Value::Null);
    assert_returned_person_has_no_grant(fixture).await
}

async fn admins_take_over(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let carol = person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Admin).await?;
    let pending = proposal(fixture, &fixture.person, "Guide").await?;
    grants(fixture, &fixture.person, Some("first")).await?;
    grants(fixture, &fixture.person, Some("fallback")).await?;
    grants(fixture, &fixture.person, Some("fallback")).await?;
    let scope = lorebay_core::SpaceHoldScope::Tenant;
    hold_for_review(&fixture.state, &fixture.person.tenant_id, scope).await?;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let depart = async || {
        state
            .run_write(async |write| {
                remove_person(write, &fixture.person.tenant_id, &fixture.person.person_id).await
            })
            .await
    };
    let (one, two) = tokio::try_join!(depart(), depart())?;
    assert_eq!(one.removed_at, two.removed_at);
    for successor in [&bob, &carol] {
        assert_eq!(role(fixture, successor).await?, Some(SpaceRole::Owner));
    }
    let handed = read_person_request(
        &fixture.state,
        &bob,
        SPACE,
        &pending.person_request.details.id,
    )
    .await?;
    assert_eq!(handed.details.waits_on.as_ref().unwrap().id, bob.person_id);
    assert_eq!(
        handed.details.assignments.last().unwrap().cause,
        "person_removed"
    );
    let departed = person_by_id(
        &fixture.database,
        &fixture.person.tenant_id,
        &fixture.person.person_id,
    )
    .await?
    .unwrap();
    assert!(departed.removed_at.is_some());
    assert!(departed.grants.takes_ownerless.is_none());
    assert_takeover_events(fixture, &records, &[bob.clone(), carol.clone()]).await?;
    assert_returned_person_has_no_grant(fixture).await?;
    lorebay_core::change_space_hold(&fixture.state, &fixture.person.tenant_id, scope, None).await?;
    remaining_owner_keeps_ownership(fixture, &bob, &carol).await
}

async fn assert_returned_person_has_no_grant(fixture: &Fixture) -> anyhow::Result<()> {
    let returned = fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                PersonDetails::new("alice".into(), "alice".into())?,
            )
            .await
        })
        .await?;
    assert!(returned.grants.takes_ownerless.is_none());
    assert!(!returned.grants.reach);
    assert!(returned.space_role_cap.is_none());
    Ok(())
}

async fn assert_takeover_events(
    fixture: &Fixture,
    records: &Records,
    people: &[Caller],
) -> anyhow::Result<()> {
    let events = committed_request_events(fixture, "person.grants_changed", 3).await?;
    let grants: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "person.grants_changed")
        .collect();
    assert_eq!(grants.len(), 3);
    assert_eq!(
        grants[0].metadata["before"]["takes_ownerless"],
        serde_json::Value::Null
    );
    assert_eq!(grants[0].metadata["after"]["takes_ownerless"], "first");
    assert_eq!(grants[1].metadata["before"]["takes_ownerless"], "first");
    assert_eq!(grants[1].metadata["after"]["takes_ownerless"], "fallback");
    assert_eq!(grants[2].metadata["before"]["takes_ownerless"], "fallback");
    assert_eq!(
        grants[2].metadata["after"]["takes_ownerless"],
        serde_json::Value::Null
    );
    assert_eq!(records.lock().unwrap().len(), 2);
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "person.removed")
            .count(),
        1
    );
    let promoted: Vec<_> = records
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .filter(|record| record.operation == WriteOperation::ChangeMember)
        .map(|record| record.refs[0].record.as_ref().unwrap().id.to_string())
        .collect();
    assert_eq!(
        promoted,
        [people[0].person_id.clone(), people[1].person_id.clone()]
    );
    for successor in people {
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "member.changed"
                    && event
                        .refs
                        .record
                        .as_ref()
                        .is_some_and(|record| record.id.to_string() == successor.person_id))
                .count(),
            2
        );
    }
    Ok(())
}

#[tokio::test]
async fn ownerless_space_goes_to_first_then_fallback_takers() {
    with_postgres(async |fixture| takers_take_over(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| takers_take_over(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn departure_preview_names_new_owners_and_counts_unseen_private_spaces() {
    with_postgres(async |fixture| preview_owners(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| preview_owners(fixture).await.unwrap()).await;
}

async fn preview_owners(fixture: &Fixture) -> anyhow::Result<()> {
    let state = &fixture.state;
    let viewer = &fixture.person;
    let bob = person(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    let dave = person(fixture, "dave").await?;
    grants(fixture, viewer, Some("first")).await?;
    let open = create_space_as_owner(state, &bob, NewSpace::new("Launch".into(), None)?).await?;
    let private = create_space_as_owner(
        state,
        &bob,
        NewSpace::new("Private notes".into(), None)?.with_visibility(SpaceVisibility::Private),
    )
    .await?;
    for username in ["carol", "dave"] {
        add_space_member(state, &bob, &open.id, username, SpaceRole::Admin).await?;
    }
    let closed = create_space_as_owner(state, &bob, NewSpace::new("Kitchen".into(), None)?).await?;
    add_space_member(state, &bob, &closed.id, "carol", SpaceRole::Admin).await?;
    let viewer_id = viewer.person_id();
    add_space_member(state, &bob, &closed.id, viewer_id, SpaceRole::Viewer).await?;
    remove_space_member(
        state,
        &bob,
        &closed.id,
        viewer_id,
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let cap = SpaceRoleCapInput::new(Some(SpaceRole::Admin), "Team policy")?;
    state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &dave.tenant_id,
                TenantKind::Org,
                &dave.person_id,
                cap,
                true,
            )
            .await
        })
        .await?;
    assert_departure_owner_preview(fixture, &bob, (&open.id, &carol.person_id)).await?;
    state
        .run_write(async |write| remove_person(write, &bob.tenant_id, &bob.person_id).await)
        .await?;
    assert_departure_roles(
        fixture,
        &[
            (carol.person_id(), &open.id, SpaceRole::Owner),
            (carol.person_id(), &closed.id, SpaceRole::Owner),
            (dave.person_id(), &open.id, SpaceRole::Admin),
            (viewer_id, &private.id, SpaceRole::Owner),
        ],
    )
    .await
}

async fn assert_departure_roles(
    fixture: &Fixture,
    expected: &[(&str, &str, SpaceRole)],
) -> anyhow::Result<()> {
    let tx = fixture.database.begin().await?;
    for &(person, space, role) in expected {
        assert_eq!(read_role(&tx, person, space).await?, Some(role));
    }
    tx.commit().await?;
    Ok(())
}

async fn assert_departure_owner_preview(
    fixture: &Fixture,
    departing: &Caller,
    (space_id, owner_id): (&str, &str),
) -> anyhow::Result<()> {
    let tx = fixture.database.begin().await?;
    let preview =
        preview_person_departure(&fixture.state, &tx, &fixture.person, &departing.person_id)
            .await?;
    tx.commit().await?;
    assert_eq!(preview.space_owners.len(), 1);
    let named = &preview.space_owners[0];
    assert_eq!(
        (named.space_id.as_str(), named.space_name.as_str()),
        (space_id, "Launch")
    );
    assert_eq!(named.owners.len(), 1);
    assert_eq!(named.owners[0].id, owner_id);
    let hidden = preview.private_space_owners.unwrap();
    assert_eq!((hidden.spaces, hidden.yours), (2, 1));
    Ok(())
}

async fn takers_take_over(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    let dave = person(fixture, "dave").await?;
    grants(fixture, &bob, Some("first")).await?;
    grants(fixture, &carol, Some("first")).await?;
    grants(fixture, &dave, Some("fallback")).await?;
    member(fixture, "dave", SpaceRole::Viewer).await?;
    let confirm = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &fixture.person, SPACE, "dave", confirm).await?;
    let pending = proposal(fixture, &fixture.person, "Guide").await?;
    let state = succession_boundary(fixture).await?;
    state
        .run_write(async |write| {
            remove_person(write, &fixture.person.tenant_id, &fixture.person.person_id).await
        })
        .await?;
    assert_eq!(role(fixture, &bob).await?, Some(SpaceRole::Owner));
    assert_eq!(read_seen(&state, &bob, space_counts()).await["total"], 0);
    assert_eq!(role(fixture, &carol).await?, Some(SpaceRole::Owner));
    assert_eq!(role(fixture, &dave).await?, None);
    change_space_member_role(&fixture.state, &bob, SPACE, "bob", SpaceRole::Contributor).await?;
    assert_last_owner_cannot_leave(fixture, &bob, &carol).await;
    fixture
        .state
        .run_write(async |write| remove_person(write, &bob.tenant_id, &bob.person_id).await)
        .await?;
    state
        .run_write(async |write| remove_person(write, &carol.tenant_id, &carol.person_id).await)
        .await?;
    assert_eq!(role(fixture, &dave).await?, Some(SpaceRole::Owner));
    assert_eq!(read_seen(&state, &dave, space_counts()).await["total"], 0);
    assert_taker_reactivated(fixture, &dave).await?;
    let handed = read_person_request(
        &fixture.state,
        &dave,
        SPACE,
        &pending.person_request.details.id,
    )
    .await?;
    assert_eq!(handed.details.waits_on.as_ref().unwrap().id, dave.person_id);
    assert_eq!(handed.details.assignments.len(), 3);
    let events = committed_request_events(fixture, "member.added", 4).await?;
    let added: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "member.added")
        .collect();
    assert_eq!(added.len(), 4);
    let ids: BTreeSet<_> = added
        .iter()
        .map(|event| event.refs.record.as_ref().unwrap().id.to_string())
        .collect();
    assert_eq!(ids, [bob.person_id, carol.person_id, dave.person_id].into());
    Ok(())
}

async fn succession_boundary(fixture: &Fixture) -> anyhow::Result<LibraryState> {
    fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                new_entry("BeforeSuccession")?,
            )
            .await
        })
        .await?;
    let events = committed_request_events(fixture, "knowledge.written", 1).await?;
    let change = events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    let join = (Utc::now() + TimeDelta::seconds(1))
        .with_nanosecond(123_800_000)
        .unwrap();
    index_change_at(fixture, change, join - TimeDelta::microseconds(600)).await?;
    Ok(seen_at(fixture, join))
}

async fn assert_taker_reactivated(fixture: &Fixture, dave: &Caller) -> anyhow::Result<()> {
    let former = lorebay_core::list_space_members(
        &fixture.state,
        dave,
        SPACE,
        page(),
        lorebay_core::SpaceMemberFilters {
            former: true,
            ..Default::default()
        },
    )
    .await?;
    assert!(
        !former
            .items
            .iter()
            .any(|row| row.person.id == dave.person_id)
    );
    Ok(())
}

#[tokio::test]
async fn concurrent_task_submissions_keep_every_child_in_one_parent() {
    with_postgres(async |fixture| concurrent_batch(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| concurrent_batch(fixture).await.unwrap()).await;
}

async fn concurrent_batch(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Concurrent proposals").await;
    let submissions = try_join_all((0..4).map(|index| {
        let task = &task;
        async move {
            fixture
                .state
                .run_write(async |write| {
                    submit_person_request(
                        write,
                        &fixture.agent,
                        PersonRequestSource::Task(target(task)),
                        create(&format!("Entry {index}"))?,
                    )
                    .await
                })
                .await
        }
    }))
    .await?;
    let id = &submissions[0].person_request.details.id;
    assert!(
        submissions
            .iter()
            .all(|submission| &submission.person_request.details.id == id)
    );
    let parent = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
    assert_eq!(parent.details.proposals.len(), 4);
    assert!(parent.details.target.is_none());
    let ids: BTreeSet<_> = parent
        .details
        .proposals
        .iter()
        .map(|proposal| &proposal.id)
        .collect();
    assert_eq!(ids.len(), 4);
    Ok(())
}

pub(crate) async fn person(fixture: &Fixture, name: &str) -> anyhow::Result<Caller> {
    let id = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new(name.into(), name.into())?,
            )
            .await
        })
        .await?;
    Ok(Caller {
        person_id: id,
        ..fixture.person.clone()
    })
}
pub(crate) async fn member(fixture: &Fixture, name: &str, role: SpaceRole) -> anyhow::Result<()> {
    member_as(fixture, &fixture.person, name, role).await
}
pub(super) fn new_entry(
    name: &str,
) -> Result<NewKnowledgeEntry, lorebay_core::KnowledgeInputError> {
    NewKnowledgeEntry::new(name.into(), None, "Summary".into(), "Content".into())
}
fn person_content(name: &str) -> Result<PersonRequestContent, PersonRequestError> {
    Ok(PersonRequestContent::Create {
        entry: new_entry(name)?,
        rationale: None,
    })
}
pub(super) fn create(name: &str) -> Result<PersonRequestContent, PersonRequestError> {
    Ok(PersonRequestContent::Create {
        entry: new_entry(name)?,
        rationale: Some("Improve the guide".to_owned()),
    })
}
pub(super) async fn proposal(
    fixture: &Fixture,
    caller: &Caller,
    name: &str,
) -> Result<lorebay_core::SubmittedPersonRequest, PersonRequestError> {
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: new_entry(name)?,
                    rationale: caller.is_agent().then(|| "Improve the guide".to_owned()),
                },
            )
            .await
        })
        .await
}
pub(super) async fn decide(
    fixture: &Fixture,
    caller: &Caller,
    proposal: &str,
) -> Result<PersonRequest, PersonRequestError> {
    let (parent, _) =
        lorebay_core::read_person_request_by_proposal_id(&fixture.state, caller, proposal).await?;
    let hash = parent
        .details
        .proposals
        .iter()
        .find(|p| p.id == proposal)
        .unwrap()
        .hash
        .clone();
    let ApprovePersonRequestOutcome::Done { request, .. } = fixture
        .state
        .run_write(async |write| {
            approve_person_request(write, caller, SPACE, proposal, (hash, None)).await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected done approval").into());
    };
    Ok(*request)
}
pub(super) async fn grants(
    fixture: &Fixture,
    person: &Caller,
    value: Option<&str>,
) -> anyhow::Result<()> {
    fixture
        .state
        .run_write(async |write| {
            change_person_grants(
                write,
                &person.tenant_id,
                TenantKind::Org,
                &person.person_id,
                PersonGrantChanges::new(Some(value.map(str::to_owned)))?,
            )
            .await
        })
        .await?;
    Ok(())
}
pub(super) async fn role(fixture: &Fixture, person: &Caller) -> anyhow::Result<Option<SpaceRole>> {
    let transaction = fixture.database.begin().await?;
    let space = lorebay_core::resolve_space(&transaction, person, SPACE).await;
    let role = if let Ok(space) = space {
        read_role(&transaction, &person.person_id, &space.id).await?
    } else {
        None
    };
    transaction.commit().await?;
    Ok(role)
}

#[tokio::test]
async fn person_grants_refuse_removed_foreign_and_personal_targets() {
    with_postgres(async |fixture| grant_refusals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| grant_refusals(fixture).await.unwrap()).await;
}

async fn add_granted_person(fixture: &Fixture) -> anyhow::Result<String> {
    let id = Uuid::now_v7().to_string();
    let granted = fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("bob".into(), "bob".into())?,
            )
            .await?;
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonGrantChanges::new(Some(Some("first".into())))?,
            )
            .await
        })
        .await?;
    assert_eq!(granted.grants.takes_ownerless.as_deref(), Some("first"));
    let changed = fixture
        .state
        .run_write(async |write| {
            change_person(
                write,
                &fixture.person.tenant_id,
                &id,
                PersonDetails::new("bob".into(), "Updated Bob".into())?,
            )
            .await?;
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonGrantChanges::new(Some(Some("fallback".into())))?,
            )
            .await
        })
        .await?;
    assert_eq!(changed.name, "Updated Bob");
    assert_eq!(changed.grants.takes_ownerless.as_deref(), Some("fallback"));
    Ok(id)
}

async fn grant_refusals(fixture: &Fixture) -> anyhow::Result<()> {
    let id = add_granted_person(fixture).await?;
    let personal = fixture
        .state
        .run_write(async |write| {
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Personal,
                &id,
                PersonGrantChanges::new(Some(None))?,
            )
            .await
        })
        .await;
    assert_eq!(personal.unwrap_err().code(), "request.invalid_body");
    assert!(PersonGrantChanges::new(Some(Some("everyone".into()))).is_err());
    let foreign = foreign_person(fixture).await?;
    let refused = fixture
        .state
        .run_write(async |write| {
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &foreign,
                PersonGrantChanges::new(Some(Some("fallback".into())))?,
            )
            .await
        })
        .await;
    assert_eq!(refused.unwrap_err().code(), "person.not_found");
    let unchanged = person_by_id(&fixture.database, &fixture.person.tenant_id, &id)
        .await?
        .unwrap();
    assert_eq!(
        unchanged.grants.takes_ownerless.as_deref(),
        Some("fallback")
    );
    assert_removed_grants(fixture, &id).await
}

async fn assert_removed_grants(fixture: &Fixture, id: &str) -> anyhow::Result<()> {
    fixture
        .state
        .run_write(async |write| remove_person(write, &fixture.person.tenant_id, id).await)
        .await?;
    let removed = fixture
        .state
        .run_write(async |write| {
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                id,
                PersonGrantChanges::new(Some(Some("fallback".into())))?,
            )
            .await
        })
        .await;
    assert_eq!(removed.unwrap_err().code(), "person.not_found");
    assert!(
        person_by_id(&fixture.database, &fixture.person.tenant_id, id)
            .await?
            .unwrap()
            .grants
            .takes_ownerless
            .is_none()
    );
    let events = committed_request_events(fixture, "person.grants_changed", 3).await?;
    let changed: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "person.grants_changed")
        .collect();
    assert_eq!(changed.len(), 3);
    assert_eq!(changed[0].metadata["after"]["takes_ownerless"], "first");
    assert_eq!(changed[1].metadata["before"]["takes_ownerless"], "first");
    assert_eq!(changed[1].metadata["after"]["takes_ownerless"], "fallback");
    assert_eq!(changed[2].metadata["before"]["takes_ownerless"], "fallback");
    assert_eq!(
        changed[2].metadata["after"]["takes_ownerless"],
        serde_json::Value::Null
    );
    Ok(())
}

async fn foreign_person(fixture: &Fixture) -> anyhow::Result<String> {
    let tenant = Uuid::now_v7().to_string();
    let person = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::create_tenant(
                write,
                None,
                lorebay_core::NewTenant::builder()
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
                    .id(tenant.clone())
                    .details(lorebay_core::TenantDetails::new(
                        "Other".into(),
                        "foreign".to_owned().try_into()?,
                    )?)
                    .creator_person_id(None)
                    .build(),
            )
            .await
        })
        .await?;
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &tenant,
                TenantKind::Org,
                &person,
                PersonDetails::new("bob".into(), "Foreign Bob".into())?,
            )
            .await
        })
        .await?;
    Ok(person)
}

#[tokio::test]
async fn asking_agent_reads_new_waiter_and_cannot_read_inaccessible_handoffs() {
    with_postgres(async |fixture| passing_arrivals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| passing_arrivals(fixture).await.unwrap()).await;
}

async fn passing_arrivals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    proposal(fixture, &fixture.person, "First").await?;
    let asked = proposal(fixture, &fixture.agent, "Asked").await?;
    assert_eq!(
        asked.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    assert!(
        list_arrivals(&fixture.state, &fixture.agent, None)
            .await?
            .items
            .is_empty()
    );
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let arrivals = deliver_ordinary_arrivals(&fixture.state, &fixture.agent).await?;
    assert_eq!(arrivals.items.len(), 1);
    assert_eq!(
        arrivals.items[0].request_id.as_deref(),
        Some(asked.person_request.details.id.as_str())
    );
    assert_eq!(arrivals.items[0].kind, "handoff");
    let link = serde_json::to_value(&asked.person_request.details)?["short_link"].clone();
    assert!(link.is_string());
    assert_eq!(
        serde_json::to_value(&arrivals.items[0])?["short_link"],
        link
    );
    assert_eq!(
        arrivals.items[0].waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert!(
        arrivals.items[0]
            .words
            .as_deref()
            .is_some_and(|words| words.contains("now waits on alice"))
    );
    let repeated = list_arrivals(&fixture.state, &fixture.agent, None).await?;
    assert!(repeated.items.is_empty());
    let peer = fixture.agent_named(&fixture.agent, "Other agent").await;
    assert!(
        list_arrivals(&fixture.state, &peer, None)
            .await?
            .items
            .is_empty()
    );
    assert_inaccessible_arrivals(fixture, &asked).await
}

async fn assert_inaccessible_arrivals(
    fixture: &Fixture,
    asked: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    let dave = person(fixture, "dave").await?;
    member(fixture, "dave", SpaceRole::Owner).await?;
    remove_space_member(
        &fixture.state,
        &dave,
        SPACE,
        "alice",
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let renamed = SpaceChanges::new(None, None, Some("private-renamed".to_owned()), None, None)?;
    fixture
        .state
        .run_write(async |w| change_space(w, &dave, SPACE, renamed).await)
        .await?;
    let shared = shared_channel_state(fixture);
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None).await?;
    let shared_arrivals = list_arrivals(&shared, &fixture.agent, None).await?;
    let told: Vec<_> = arrivals
        .items
        .iter()
        .map(|item| (item.kind.as_str(), item.request_id.as_deref()))
        .collect();
    let id = asked.person_request.details.id.as_str();
    assert_eq!(told, [("withdrawal", Some(id))]);
    for item in [&arrivals.items[0], &shared_arrivals.items[0]] {
        assert!(item.address.is_none());
        let words = item.words.as_deref().unwrap_or_default();
        assert!(!words.contains("private-renamed"), "{words}");
    }
    assert_eq!(
        serde_json::to_value(&arrivals.items[0])?["short_link"],
        serde_json::to_value(&asked.person_request.details)?["short_link"]
    );
    let current = read_person_request(
        &fixture.state,
        &dave,
        "private-renamed",
        &asked.person_request.details.id,
    )
    .await?;
    assert_eq!(current.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(current.details.cause.as_deref(), Some("sponsor_removed"));
    assert!(current.details.waits_on.is_none());
    assert_eq!(current.details.assignments.len(), 1);
    assert!(current.decided_at.is_some());
    assert_eq!(
        current.details.proposals[0].status,
        PersonRequestStatus::Withdrawn
    );
    Ok(())
}

#[tokio::test]
async fn list_person_requests_cursor_survives_rename_and_rejects_old_slug() {
    with_postgres(async |f| assert_cursor_rename(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_cursor_rename(f).await.unwrap()).await;
}

async fn assert_cursor_rename(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for question in ["First?", "Second?"] {
        let input = AskQuestion::builder()
            .to(&fixture.person.person_id)
            .question(question.to_owned())
            .options(Vec::new())
            .build();
        fixture
            .state
            .run_write(async |w| ask_question(w, &fixture.person, SPACE, input).await)
            .await?;
    }
    let one = PageOptions::new(Some(1), None, PageSizes::default())?;
    let first = list_person_requests(
        &fixture.state,
        &fixture.person,
        SPACE,
        one,
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    let cursor = first
        .next_cursor
        .ok_or_else(|| anyhow::anyhow!("second page cursor"))?;
    let renamed = SpaceChanges::new(None, None, Some("renamed-space".to_owned()), None, None)?;
    fixture
        .state
        .run_write(async |w| change_space(w, &fixture.person, SPACE, renamed).await)
        .await?;
    let next = PageOptions::new(Some(1), Some(cursor.clone()), PageSizes::default())?;
    let second = list_person_requests(
        &fixture.state,
        &fixture.person,
        "renamed-space",
        next,
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    assert_eq!(second.items.len(), 1);
    let release = Query::delete()
        .from_table(Alias::new("space_slug"))
        .and_where(Expr::col(Alias::new("slug")).eq(SPACE))
        .to_owned();
    fixture.database.execute(&release).await?;
    let decoy = NewSpace::new("Decoy".to_owned(), Some(SPACE.to_owned()))?;
    create_space_as_owner(&fixture.state, &fixture.person, decoy).await?;
    let wrong = PageOptions::new(Some(1), Some(cursor), PageSizes::default())?;
    let err = list_person_requests(
        &fixture.state,
        &fixture.person,
        SPACE,
        wrong,
        PersonRequestFilters::new(None, None)?,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "request.invalid_query");
    Ok(())
}

#[tokio::test]
async fn last_owner_departure_without_takers_keeps_requests_open_and_unassigned() {
    with_postgres(async |fixture| unassigned_requests(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| unassigned_requests(fixture).await.unwrap()).await;
}

async fn unassigned_requests(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let viewer = person(fixture, "charlie").await?;
    member(fixture, "charlie", SpaceRole::Viewer).await?;
    let decider = person(fixture, "dave").await?;
    member(fixture, "dave", SpaceRole::Contributor).await?;
    let agent = fixture.agent_named(&bob, "Scribe").await;
    let task = super::super::helpers::new_task(&fixture.state, &agent, "Ownerless review").await;
    let request = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &agent,
                PersonRequestSource::Task(target(&task)),
                create("Ownerless guide")?,
            )
            .await
        })
        .await?;
    assert!(
        list_arrivals(&fixture.state, &agent, None)
            .await?
            .items
            .is_empty()
    );
    fixture
        .state
        .run_write(async |write| {
            remove_person(write, &fixture.person.tenant_id, &fixture.person.person_id).await
        })
        .await?;
    assert_removed_sponsor_arrivals_refused(&fixture.state, &fixture.agent).await?;
    let current = read_person_request(
        &fixture.state,
        &bob,
        SPACE,
        &request.person_request.details.id,
    )
    .await?;
    assert_ownerless_visibility(fixture, &viewer, &current).await?;
    assert_ownerless_waiting(fixture, (&bob, &decider, &viewer), &current).await?;
    let arrivals = deliver_ordinary_arrivals(&fixture.state, &agent).await?;
    assert_eq!(arrivals.items.len(), 1);
    assert!(arrivals.items[0].waits_on.is_none());
    assert!(
        arrivals.items[0]
            .words
            .as_deref()
            .is_some_and(|words| words.contains("no Owner remains"))
    );
    assert_unassigned_arrivals(fixture, (&agent, &decider), &task, &request).await
}

async fn assert_removed_sponsor_arrivals_refused(
    state: &LibraryState,
    agent: &Caller,
) -> anyhow::Result<()> {
    let list_err = list_arrivals(state, agent, None).await.unwrap_err();
    assert_eq!(list_err.code(), "not_found.generic");
    let deliver_err = deliver_ordinary_arrivals(state, agent).await.unwrap_err();
    assert_eq!(deliver_err.code(), "not_found.generic");
    let floor_err = record_session_start_floor(state, agent, 0, &[])
        .await
        .unwrap_err();
    assert_eq!(floor_err.code(), "not_found.generic");
    Ok(())
}

async fn assert_unassigned_arrivals(
    fixture: &Fixture,
    (agent, decider): (&Caller, &Caller),
    task: &CreatedTask,
    request: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    assert_agent_task_state(fixture, agent, task, "working").await?;
    let approved = decide(fixture, decider, &request.proposal_ids[0]).await?;
    assert_eq!(approved.details.status, PersonRequestStatus::Resolved);
    assert!(approved.details.waits_on.is_none());
    let after_decide = deliver_ordinary_arrivals(&fixture.state, agent).await?;
    assert_eq!(after_decide.items.len(), 1);
    assert_eq!(after_decide.items[0].kind, "answer");
    assert!(
        list_arrivals(&fixture.state, agent, None)
            .await?
            .items
            .is_empty()
    );
    assert_agent_task_state(fixture, agent, task, "working").await?;
    let next = proposal(fixture, agent, "Next ownerless proposal").await?;
    assert!(next.person_request.details.waits_on.is_none());
    Ok(())
}

async fn assert_agent_task_state(
    fixture: &Fixture,
    agent: &Caller,
    task: &CreatedTask,
    expected: &str,
) -> anyhow::Result<()> {
    let current =
        lorebay_core::read_task_by_id(&fixture.state, agent, task.task_id.expose(), None).await?;
    assert_eq!(current.task.state.as_str(), expected);
    Ok(())
}

async fn assert_ownerless_visibility(
    fixture: &Fixture,
    viewer: &Caller,
    current: &PersonRequest,
) -> anyhow::Result<()> {
    assert_eq!(current.details.status, PersonRequestStatus::Pending);
    assert!(current.details.waits_on.is_none());
    assert!(current.details.assignments.last().unwrap().to.is_none());
    assert_eq!(
        serde_json::to_value(&current.details.proposals[0].decisions)?[0]["operation"],
        "decline_knowledge"
    );
    let visible = read_person_request(&fixture.state, viewer, SPACE, &current.details.id).await?;
    assert!(visible.details.proposals[0].decisions.is_empty());
    assert_eq!(
        read_person_request(&fixture.state, &fixture.person, SPACE, &current.details.id)
            .await
            .unwrap_err()
            .code(),
        "space.not_found"
    );
    Ok(())
}

async fn committed_request_events(
    fixture: &Fixture,
    kind: &str,
    count: usize,
) -> anyhow::Result<Vec<Event>> {
    assert!(
        eventually(WAIT, async || {
            read_events(&fixture.database, Position::START, 1_000)
                .await
                .is_ok_and(|events| {
                    events.iter().filter(|event| event.kind == kind).count() == count
                })
        })
        .await,
        "the committed event prefix includes this write's complete history"
    );
    Ok(read_events(&fixture.database, Position::START, 1_000).await?)
}

async fn assert_request_event_kinds(
    fixture: &Fixture,
    request_id: &str,
    expected: &[&str],
    (asker, waiter, blocking): (&Caller, &str, bool),
) -> anyhow::Result<()> {
    let matches_request =
        |event: &Event| {
            event.refs.record.as_ref().is_some_and(|record| {
                record.kind == "request" && record.id.to_string() == request_id
            }) || event.metadata.get("request").and_then(Value::as_str) == Some(request_id)
        };
    assert!(
        eventually(WAIT, async || {
            read_events(&fixture.database, Position::START, 1_000)
                .await
                .is_ok_and(|events| {
                    events.iter().filter(|event| matches_request(event)).count() == expected.len()
                })
        })
        .await,
        "the committed event prefix includes the request's complete history"
    );
    let log = read_events(&fixture.database, Position::START, 1_000).await?;
    let request = read_person_request(&fixture.state, &fixture.person, SPACE, request_id).await?;
    let task_id = request
        .from_task_id
        .as_ref()
        .map(|task| super::recorded_task_id(&log, task.expose()))
        .transpose()?;
    let events: Vec<_> = log.into_iter().filter(matches_request).collect();
    let kinds: Vec<_> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, expected);
    assert_request_event_facts(&events, asker, waiter, blocking, (task_id, &request))?;
    Ok(())
}

/// The proposer hears of each decision that was not theirs, and which agent proposed for them.
fn proposer_facts(
    event: &Event,
    asker: &Caller,
    expected: &mut Value,
) -> anyhow::Result<Vec<Uuid>> {
    if let Some(agent) = asker.agent_id() {
        expected["agent"] = json!(agent);
    }
    let proposer = Uuid::parse_str(&asker.person_id)?;
    let actor = event.actor.as_ref().map(|actor| actor.person_id);
    Ok(Vec::from_iter(
        (actor != Some(proposer)).then_some(proposer),
    ))
}

fn assert_request_event_facts(
    events: &[Event],
    asker: &Caller,
    waiter: &str,
    blocking: bool,
    (task_id, request): (Option<Uuid>, &PersonRequest),
) -> anyhow::Result<()> {
    let mut decisions = BTreeSet::new();
    let mut event_ids = BTreeSet::new();
    let mut previous = (Value::Null, "");
    for event in events {
        assert!(event_ids.insert(event.id));
        let (mut expected, recipients) =
            request_moment_facts(event, asker, waiter, blocking, task_id)?;
        if matches!(
            event.kind.as_str(),
            "knowledge.approved" | "knowledge.declined" | "knowledge.removed" | "request.resolved"
        ) {
            let decision = event.metadata.get("decision").unwrap();
            let id = Uuid::parse_str(decision.as_str().unwrap())?;
            assert_eq!(id.get_version_num(), 7);
            assert_ne!(id, event.id);
            let shares_decision = event.operation == "WithdrawRequest"
                || (event.operation == "ApprovePersonRequest" && event.kind == "request.resolved")
                || (event.kind == "knowledge.approved" && previous.1 == "knowledge.removed")
                || (event.kind == "request.resolved"
                    && previous.1 == "knowledge.declined"
                    && *decision == previous.0);
            if shares_decision {
                assert_eq!(*decision, previous.0);
            } else {
                assert!(decisions.insert(id));
            }
            expected["decision"] = decision.clone();
            previous = (decision.clone(), &event.kind);
        }
        if matches!(
            event.kind.as_str(),
            "knowledge.approved" | "knowledge.removed"
        ) {
            approval_event_facts(event, task_id, request, &mut expected)?;
        }
        if event.operation == "RejectPersonRequest" {
            expected["request"] = json!(event.refs.record.as_ref().unwrap().id);
        }
        let recipients = match event.kind.as_str() {
            "knowledge.approved" | "knowledge.declined" => {
                proposer_facts(event, asker, &mut expected)?
            }
            _ => recipients,
        };
        assert_eq!(
            serde_json::to_value(&event.metadata)?,
            expected,
            "{}",
            event.kind
        );
        assert_eq!(event.recipients, recipients, "{}", event.kind);
    }
    Ok(())
}

fn request_moment_facts(
    event: &Event,
    asker: &Caller,
    waiter: &str,
    blocking: bool,
    task_id: Option<Uuid>,
) -> anyhow::Result<(Value, Vec<Uuid>)> {
    let mut expected = json!({});
    let mut recipients = Vec::new();
    if matches!(event.kind.as_str(), "request.created" | "request.resolved") {
        let created = event.kind == "request.created";
        expected = json!({
            "kind": "proposal", "blocking": blocking, "task_id": task_id,
            "asker": (!asker.is_agent()).then_some(&asker.person_id),
            "asker_agent": asker.agent_id(),
            "asker_sponsor": asker.agent_id().map(|_| &asker.person_id),
            "waits_on_before": if created {None} else {Some(waiter)},
            "waits_on_after": if created {Some(waiter)} else {None}
        });
        let states = event.states.as_ref().unwrap();
        assert_eq!(states.before.as_deref(), (!created).then_some("pending"));
        assert_eq!(
            states.after.as_deref(),
            Some(if created { "pending" } else { "resolved" })
        );
        if created || !asker.is_agent() {
            recipients.push(Uuid::parse_str(if created {
                waiter
            } else {
                &asker.person_id
            })?);
        }
    }
    Ok((expected, recipients))
}

fn approval_event_facts(
    event: &Event,
    task_id: Option<Uuid>,
    request: &PersonRequest,
    expected: &mut Value,
) -> anyhow::Result<()> {
    let record = event.refs.record.as_ref().unwrap();
    assert_eq!(record.kind, "knowledge");
    let proposal = request
        .details
        .proposals
        .iter()
        .find(|proposal| proposal.target.id == record.id.to_string())
        .ok_or_else(|| anyhow::anyhow!("The approval names no affected entry"))?;
    assert_eq!(
        event.refs.version,
        Some(proposal.base_version.unwrap_or(0) + 1)
    );
    let version = Uuid::parse_str(event.metadata["version_id"].as_str().unwrap())?;
    assert_eq!(version.get_version_num(), 7);
    *expected = json!({
        "action": proposal.action, "decision": expected["decision"], "edited": false,
        "relayed": false, "request": request.details.id, "task_id": task_id, "version_id": version,
    });
    Ok(())
}

async fn cross_space_task_is_hidden(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    let task = fixture.task("Private task").await;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    let refused = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                bob,
                PersonRequestSource::Task(
                    lorebay_core::TaskTarget::builder()
                        .task_id(task.task_id.expose().as_str())
                        .path_space(Some("other-space"))
                        .build(),
                ),
                person_content("Wrong space")?,
            )
            .await
        })
        .await;
    assert_eq!(refused.unwrap_err().code(), "task.not_found");
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    Ok(())
}

async fn retained_entry_paths(
    fixture: &Fixture,
    existing: &lorebay_core::KnowledgeEntry,
) -> anyhow::Result<()> {
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        Some("Suggested".into()),
        None,
        None,
    )?;
    for content in [
        PersonRequestContent::Change {
            target: VersionedKnowledgeTarget::new(
                KnowledgeTarget::new(None, Some(existing.id.clone()))?,
                1,
            )?,
            changes,
            rationale: Some("Improve the guide".to_owned()),
        },
        PersonRequestContent::Delete {
            target: VersionedKnowledgeTarget::new(
                KnowledgeTarget::new(None, Some(existing.key.clone()))?,
                1,
            )?,
            rationale: Some("Improve the guide".to_owned()),
        },
    ] {
        assert_retained_declined_path(fixture, content).await?;
    }
    Ok(())
}

async fn assert_retained_declined_path(
    fixture: &Fixture,
    content: PersonRequestContent,
) -> anyhow::Result<()> {
    let requested = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                content,
            )
            .await
        })
        .await?;
    fixture
        .state
        .run_write(async |write| {
            reject_person_request(
                write,
                &fixture.person,
                SPACE,
                &requested.proposal_ids[0],
                rejection(submitted_hash(&requested, 0), "Keep the existing entry")?,
            )
            .await
        })
        .await?;
    let refused = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
        })
        .await;
    assert_eq!(refused.unwrap_err().code(), "knowledge.name_taken");
    assert_eq!(
        proposal(fixture, &fixture.agent, "Guide")
            .await
            .unwrap_err()
            .code(),
        "knowledge.name_taken"
    );
    Ok(())
}

async fn own_party_contributor_passes_on(fixture: &Fixture, bob: &Caller) -> anyhow::Result<()> {
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    let mut own = proposal(fixture, bob, "Own first").await?;
    if own.person_request.details.waits_on.as_ref().unwrap().id != bob.person_id {
        own = proposal(fixture, bob, "Own second").await?;
    }
    assert_eq!(
        own.person_request.details.waits_on.as_ref().unwrap().id,
        bob.person_id
    );
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let passed =
        read_person_request(&fixture.state, bob, SPACE, &own.person_request.details.id).await?;
    assert_eq!(
        passed.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        passed.details.assignments.last().unwrap().cause,
        "role_changed"
    );
    assert_eq!(
        serde_json::to_value(&passed.details.proposals[0].decisions)?[0]["operation"],
        "decline_knowledge"
    );
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    Ok(())
}

async fn remaining_owner_keeps_ownership(
    fixture: &Fixture,
    bob: &Caller,
    carol: &Caller,
) -> anyhow::Result<()> {
    let dave = person(fixture, "dave").await?;
    member_as(fixture, bob, "dave", SpaceRole::Admin).await?;
    let taker = person(fixture, "erin").await?;
    grants(fixture, &taker, Some("first")).await?;
    let mut pending = proposal(fixture, bob, "One Owner leaves").await?;
    if pending.person_request.details.waits_on.as_ref().unwrap().id != carol.person_id {
        pending = proposal(fixture, bob, "Another Owner leaves").await?;
    }
    assert_eq!(
        pending.person_request.details.waits_on.as_ref().unwrap().id,
        carol.person_id
    );
    let left = fixture
        .state
        .run_write(async |write| remove_person_as(write, carol, &carol.person_id).await)
        .await?;
    assert!(left.left);
    assert_voluntary_departure(fixture, &left.id).await?;
    assert_eq!(role(fixture, bob).await?, Some(SpaceRole::Owner));
    assert_eq!(role(fixture, &dave).await?, Some(SpaceRole::Admin));
    assert_eq!(role(fixture, &taker).await?, None);
    let passed = read_person_request(
        &fixture.state,
        bob,
        SPACE,
        &pending.person_request.details.id,
    )
    .await?;
    assert_eq!(passed.details.waits_on.as_ref().unwrap().id, bob.person_id);
    assert_eq!(
        passed.details.assignments.last().unwrap().cause,
        "person_left"
    );
    Ok(())
}

async fn assert_voluntary_departure(fixture: &Fixture, person: &str) -> anyhow::Result<()> {
    let person = Uuid::parse_str(person)?;
    let departure = |event: &Event| {
        event
            .refs
            .record
            .as_ref()
            .is_some_and(|record| record.id == person)
            && matches!(
                event.kind.as_str(),
                "member.left" | "member.removed" | "person.removed"
            )
    };
    let events = wait_for_events(&fixture.database, 2, departure).await?;
    let moments: Vec<_> = events.iter().filter(|event| departure(event)).collect();
    let [space, tenant] = moments.as_slice() else {
        anyhow::bail!("one space departure and one tenant departure");
    };
    assert_eq!(space.kind, "member.left");
    assert!(space.refs.space_id.is_some() && space.recipients.is_empty());
    assert_eq!(tenant.kind, "person.removed");
    assert_eq!(tenant.recipients, [person]);
    Ok(())
}

async fn member_as(
    fixture: &Fixture,
    owner: &Caller,
    name: &str,
    role: SpaceRole,
) -> anyhow::Result<()> {
    add_space_member(&fixture.state, owner, SPACE, name, SpaceRole::Contributor).await?;
    change_space_member_role(&fixture.state, owner, SPACE, name, role).await?;
    Ok(())
}

async fn assert_last_owner_cannot_leave(fixture: &Fixture, bob: &Caller, carol: &Caller) {
    assert!(matches!(
        change_space_member_role(&fixture.state, bob, SPACE, "carol", SpaceRole::Contributor)
            .await
            .unwrap_err(),
        SpaceMemberError::Access(SpaceAccessError::PermissionRequired)
    ));
    assert!(matches!(
        remove_space_member(
            &fixture.state,
            carol,
            SPACE,
            "carol",
            RemovalConfirmation::Confirmed
        )
        .await
        .unwrap_err(),
        SpaceMemberError::LastOwner
    ));
}

async fn assert_ownerless_waiting(
    fixture: &Fixture,
    (requester, decider, viewer): (&Caller, &Caller, &Caller),
    current: &PersonRequest,
) -> anyhow::Result<()> {
    let page = lorebay_core::list_waiting_requests(
        &fixture.state,
        decider,
        PageOptions::new(None, None, PageSizes::default())?,
        lorebay_core::WaitingRequestFilters::default(),
        Some("UTC"),
    )
    .await?;
    assert_eq!(page.head.as_ref().unwrap().total, 0);
    assert_eq!(page.also_decide_count, Some(1));
    assert!(page.counts.as_ref().unwrap().is_empty());
    assert_eq!(
        page.also_decide
            .as_ref()
            .and_then(|items| items.first())
            .map(|item| &item.id),
        Some(&current.details.id)
    );
    for excluded in [requester, viewer] {
        let page = lorebay_core::list_waiting_requests(
            &fixture.state,
            excluded,
            PageOptions::new(None, None, PageSizes::default())?,
            lorebay_core::WaitingRequestFilters::default(),
            Some("UTC"),
        )
        .await?;
        assert_eq!(page.head.as_ref().unwrap().total, 0);
        assert_eq!(page.also_decide_count, Some(0));
        assert!(page.counts.as_ref().unwrap().is_empty());
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one scenario checks withdrawal transitions and complete batch outcomes"
)]
async fn withdrawal_paths(fixture: &Fixture, decider: &Caller) -> anyhow::Result<()> {
    let sibling = fixture.agent_named(&fixture.person, "Sibling").await;
    let outsider = person(fixture, "outsider").await?;
    for (index, decide_first) in [false, true].into_iter().enumerate() {
        let task = fixture.task("Withdraw batch").await;
        let mut ids = Vec::new();
        let mut parent = String::new();
        for part in 0..3 {
            let submitted = fixture
                .state
                .run_write(async |write| {
                    submit_person_request(
                        write,
                        &fixture.agent,
                        PersonRequestSource::Task(target(&task)),
                        create(&format!("Withdraw {index}-{part}"))?,
                    )
                    .await
                })
                .await?;
            parent = submitted.person_request.details.id;
            ids.extend(submitted.proposal_ids);
        }
        let waiter = read_person_request(&fixture.state, &fixture.person, SPACE, &parent)
            .await?
            .details
            .waits_on
            .unwrap()
            .id;
        let withdraw = async |caller: &Caller, proposal: Option<&str>| {
            fixture
                .state
                .run_write(async |write| {
                    withdraw_person_request(
                        write,
                        caller,
                        PersonRequestTarget::Id(&parent),
                        proposal,
                    )
                    .await
                })
                .await
        };
        for caller in [&fixture.person, decider, &sibling] {
            assert_eq!(
                withdraw(caller, None).await.unwrap_err().code(),
                "access.role_not_allowed"
            );
        }
        assert!(matches!(
            withdraw(&outsider, None).await,
            Err(PersonRequestError::NotFound)
        ));
        assert_eq!(
            withdraw(&fixture.agent, Some("wrong"))
                .await
                .unwrap_err()
                .code(),
            "validation.failed"
        );
        let partial = withdraw(&fixture.agent, Some(&ids[0])).await?;
        assert_eq!(partial.details.status, PersonRequestStatus::Pending);
        assert_eq!(
            partial.details.proposals[1].status,
            PersonRequestStatus::Pending
        );
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
        assert_withdrawn_proposal(fixture, decider, &parent, &ids[0]).await?;
        assert_eq!(
            withdraw(&fixture.agent, Some(&ids[0]))
                .await
                .unwrap_err()
                .code(),
            "validation.failed"
        );
        if decide_first {
            decide(fixture, &browser(decider), &ids[1]).await?;
        } else {
            withdraw(&fixture.agent, Some(&ids[1])).await?;
        }
        let closed = withdraw(&fixture.agent, Some(&ids[2])).await?;
        if decide_first {
            let resolution = closed.details.resolution.as_ref().unwrap();
            assert_eq!(resolution.channel_code.as_deref(), Some("web"));
        }
        assert_eq!(
            closed.details.status,
            if decide_first {
                PersonRequestStatus::Resolved
            } else {
                PersonRequestStatus::Withdrawn
            }
        );
        assert_eq!(fixture.read(&task).await.task.state.as_str(), "working");
        let terminal = if decide_first {
            "request.resolved"
        } else {
            "request.withdrawn"
        };
        assert_request_event_kinds(
            fixture,
            &parent,
            &[
                "knowledge.proposed",
                "request.created",
                "knowledge.proposed",
                "knowledge.proposed",
                "request.revised",
                if decide_first {
                    "knowledge.approved"
                } else {
                    "request.revised"
                },
                terminal,
            ],
            (&fixture.agent, &waiter, false),
        )
        .await?;
        let error = withdraw(&fixture.agent, None).await;
        if decide_first {
            assert_eq!(error.unwrap_err().code(), "request.already_decided");
        } else {
            assert_eq!(
                serde_json::to_value(error?)?,
                serde_json::to_value(&closed)?
            );
        }
        assert_withdrawn_proposal(fixture, decider, &parent, &ids[2]).await?;
        fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    NewKnowledgeEntry::new(
                        format!("Withdraw {index}-0"),
                        None,
                        "Reusable".into(),
                        "Body".into(),
                    )?,
                )
                .await
            })
            .await?;
    }
    Ok(())
}

async fn assert_withdrawn_proposal(
    fixture: &Fixture,
    caller: &Caller,
    parent: &str,
    proposal: &str,
) -> anyhow::Result<()> {
    for action in ["approve", "decline", "revise"] {
        let error = fixture
            .state
            .run_write(async |write| match action {
                "approve" => {
                    approve_person_request(write, caller, SPACE, proposal, ("unread".into(), None))
                        .await
                        .map(|_| ())
                }
                "decline" => reject_person_request(
                    write,
                    caller,
                    SPACE,
                    proposal,
                    rejection("unread".into(), "Too late")?,
                )
                .await
                .map(|_| ()),
                _ => revise_person_request(
                    write,
                    caller,
                    SPACE,
                    parent,
                    PersonRequestRevision {
                        proposal_id: proposal.to_owned(),
                        changes: None,
                    },
                )
                .await
                .map(|_| ()),
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), "request.already_withdrawn");
        assert!(error.to_string().contains("withdrew"));
    }
    Ok(())
}

async fn proposal_contract(fixture: &Fixture) -> anyhow::Result<()> {
    let KnowledgeWriteOutcome::Direct(created) = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                new_entry("Versioned contract")?,
            )
            .await
        })
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    let versioned = |version| {
        VersionedKnowledgeTarget::new(
            KnowledgeTarget::new(None, Some(created.entry.key.clone()))?,
            version,
        )
    };
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                versioned(1)?,
                KnowledgeChanges::new(
                    None,
                    lorebay_core::DisplayNameChange::Keep,
                    Some("Current".into()),
                    None,
                    None,
                )?,
            )
            .await
        })
        .await?;
    stale_proposal_versions(fixture, &created.entry.key).await?;
    proposal_rationales(fixture).await
}

async fn stale_proposal_versions(fixture: &Fixture, key: &str) -> anyhow::Result<()> {
    let versioned = |version| {
        VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(key.to_owned()))?, version)
    };
    for (caller, rationale) in [
        (&fixture.agent, Some("Improve the guide".to_owned())),
        (&fixture.person, None),
    ] {
        for version in [1, 3] {
            for content in [
                PersonRequestContent::Change {
                    target: versioned(version)?,
                    changes: KnowledgeChanges::new(
                        None,
                        lorebay_core::DisplayNameChange::Keep,
                        None,
                        Some("Old".into()),
                        None,
                    )?,
                    rationale: rationale.clone(),
                },
                PersonRequestContent::Delete {
                    target: versioned(version)?,
                    rationale: rationale.clone(),
                },
            ] {
                let error = submit_content(fixture, caller, content).await.unwrap_err();
                assert!(matches!(
                    error,
                    PersonRequestError::Knowledge(lorebay_core::KnowledgeError::VersionChanged {
                        current_version: 2
                    })
                ));
            }
        }
    }
    Ok(())
}

async fn proposal_rationales(fixture: &Fixture) -> anyhow::Result<()> {
    for rationale in [
        None,
        Some(" ".into()),
        Some("\u{200b}".into()),
        Some("two\nlines".into()),
        Some("bad\0text".into()),
        Some("\u{754c}".repeat(201)),
    ] {
        let error = submit_content(
            fixture,
            &fixture.agent,
            PersonRequestContent::Create {
                entry: new_entry("Refused rationale")?,
                rationale,
            },
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error, PersonRequestError::Input(ref error) if error.field() == "rationale")
        );
    }
    let error = submit_content(fixture, &fixture.person, create("Person rationale")?)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Input(lorebay_core::KnowledgeInputError::NotAccepted("rationale"))
    ));
    rationale_batch_precedes_targets(fixture).await?;
    let valid = submit_content(
        fixture,
        &fixture.agent,
        PersonRequestContent::Create {
            entry: new_entry("Valid rationale")?,
            rationale: Some("\u{754c}".repeat(200)),
        },
    )
    .await?;
    let read = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &valid.person_request.details.id,
    )
    .await?;
    assert_eq!(
        read.details.proposals[0].rationale,
        Some("\u{754c}".repeat(200))
    );
    Ok(())
}

async fn rationale_batch_precedes_targets(fixture: &Fixture) -> anyhow::Result<()> {
    let error = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                vec![
                    PersonRequestContent::Delete {
                        target: VersionedKnowledgeTarget::new(
                            KnowledgeTarget::new(None, Some("K-999".into()))?,
                            1,
                        )?,
                        rationale: Some("Remove missing guide".into()),
                    },
                    person_content("Later invalid rationale")?,
                ],
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Input(lorebay_core::KnowledgeInputError::Empty("rationale"))
    ));
    Ok(())
}

async fn submit_content(
    fixture: &Fixture,
    caller: &Caller,
    content: PersonRequestContent,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(write, caller, PersonRequestSource::Space(SPACE), content).await
        })
        .await
}

async fn proposer_only_revision(
    fixture: &Fixture,
    submitted: &SubmittedPersonRequest,
) -> anyhow::Result<()> {
    let peer = fixture.agent_named(&fixture.person, "Sibling editor").await;
    let before = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &submitted.person_request.details.id,
    )
    .await?;
    for caller in [&fixture.person, &peer] {
        let error = fixture
            .state
            .run_write(async |write| {
                revise_person_request(
                    write,
                    caller,
                    SPACE,
                    &before.details.id,
                    PersonRequestRevision {
                        proposal_id: submitted.proposal_ids[0].clone(),
                        changes: None,
                    },
                )
                .await
            })
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            PersonRequestError::Access(SpaceAccessError::PermissionRequired)
        ));
        assert_eq!(
            serde_json::to_value(
                read_person_request(&fixture.state, &fixture.person, SPACE, &before.details.id)
                    .await?
            )?,
            serde_json::to_value(&before)?
        );
    }
    person_proposer_only(fixture).await
}

async fn person_proposer_only(fixture: &Fixture) -> anyhow::Result<()> {
    let personal = proposal(fixture, &fixture.person, "Person-owned proposal").await?;
    let error = fixture
        .state
        .run_write(async |write| {
            revise_person_request(
                write,
                &fixture.agent,
                SPACE,
                &personal.person_request.details.id,
                PersonRequestRevision {
                    proposal_id: personal.proposal_ids[0].clone(),
                    changes: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Access(SpaceAccessError::PermissionRequired)
    ));
    Ok(())
}

#[tokio::test]
async fn decline_records_structured_reason_without_private_words() {
    with_postgres(async |fixture| decline_reason_facts(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| decline_reason_facts(fixture).await.unwrap()).await;
}

async fn decline_reason_facts(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let KnowledgeWriteOutcome::Direct(duplicate) = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Existing")?).await
        })
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    for (index, reason) in [
        None,
        Some(DeclineReason::Duplicate),
        Some(DeclineReason::NotTrue),
        Some(DeclineReason::WrongPlace),
        Some(DeclineReason::NotNeeded),
    ]
    .into_iter()
    .enumerate()
    {
        decline_reason_case(fixture, &duplicate.entry.key, reason, index).await?;
    }
    Ok(())
}

pub(super) fn submitted_hash(submitted: &SubmittedPersonRequest, index: usize) -> String {
    submitted
        .person_request
        .details
        .proposals
        .iter()
        .find(|child| child.id == submitted.proposal_ids[index])
        .unwrap()
        .hash
        .clone()
}

pub(super) fn rejection(
    hash: String,
    text: &str,
) -> Result<PersonRequestRejection, PersonRequestError> {
    PersonRequestRejection::new(hash, None, None, Some(text.into()))
}

async fn decline_reason_case(
    fixture: &Fixture,
    duplicate: &str,
    reason: Option<DeclineReason>,
    index: usize,
) -> anyhow::Result<()> {
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                vec![
                    create(&format!("First {index}"))?,
                    create(&format!("Second {index}"))?,
                ],
            )
            .await
        })
        .await?;
    let parent = &submitted[0].person_request.details;
    let child = &parent.proposals[0];
    let target = (reason == Some(DeclineReason::Duplicate))
        .then(|| KnowledgeTarget::from_reference(duplicate.to_owned()))
        .transpose()?;
    let declined = fixture
        .state
        .run_write(async |write| {
            reject_person_request(
                write,
                &fixture.person,
                SPACE,
                &child.id,
                PersonRequestRejection::new(
                    child.hash.clone(),
                    reason,
                    target,
                    Some("Private explanation".into()),
                )?,
            )
            .await
        })
        .await?;
    assert_eq!(
        declined.request.details.status,
        PersonRequestStatus::Pending
    );
    assert_eq!(declined.request.details.proposals[0].decline_reason, reason);
    assert_decline_event(fixture, &parent.id, reason, index + 1).await
}

async fn assert_decline_event(
    fixture: &Fixture,
    parent: &str,
    reason: Option<DeclineReason>,
    count: usize,
) -> anyhow::Result<()> {
    let events = committed_request_events(fixture, "knowledge.declined", count).await?;
    let event = events
        .iter()
        .find(|event| {
            event.kind == "knowledge.declined"
                && event.metadata.get("request") == Some(&json!(parent))
        })
        .unwrap();
    assert_eq!(
        event.metadata.get("reason"),
        reason.map(|r| json!(r.as_str())).as_ref()
    );
    assert!(event.metadata.get("decision").is_some());
    assert!(!serde_json::to_string(&event.metadata)?.contains("Private explanation"));
    Ok(())
}

#[tokio::test]
async fn contributor_knowledge_writes_open_proposals_and_owner_writes_stay_direct() {
    with_postgres(async |fixture| contributor_vs_owner_knowledge(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| contributor_vs_owner_knowledge(fixture).await.unwrap()).await;
}

async fn contributor_vs_owner_knowledge(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let (restored, deleted) = seed_owner_direct_knowledge(fixture).await?;
    let submitted = submit_contributor_knowledge(fixture, &bob, &restored, &deleted).await?;
    let removal = submitted
        .iter()
        .find(|(_, action)| *action == PersonRequestAction::Delete)
        .map(|(request, _)| request.proposal_ids[0].clone())
        .unwrap();
    for (request, expected_action) in submitted {
        assert_eq!(
            request.person_request.details.waits_on.as_ref().unwrap().id,
            fixture.person.person_id
        );
        let proposal = &request.person_request.details.proposals[0];
        assert!(proposal.rationale.is_none());
        assert_eq!(proposal.action, expected_action);
        assert_request_event_kinds(
            fixture,
            &request.person_request.details.id,
            &["knowledge.proposed", "request.created"],
            (&bob, &fixture.person.person_id, false),
        )
        .await?;
    }
    let current = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(None, Some(restored.key.clone()))?,
    )
    .await?;
    let mut waiting = serde_json::to_value(&restored)?;
    waiting["state"] = json!("change_waiting");
    let mut current_json = serde_json::to_value(current)?;
    if let Some(obj) = current_json.as_object_mut() {
        obj.remove("flags");
        obj.remove("review_date");
        obj.remove("can_mark");
        obj.remove("linked_from");
    }
    assert_eq!(current_json, waiting);
    let current_deleted = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(None, Some(deleted.key.clone()))?,
    )
    .await?;
    assert_eq!(current_deleted.version, Some(2));
    assert_approved_removal(fixture, &bob, &removal).await
}

async fn assert_approved_removal(
    fixture: &Fixture,
    bob: &Caller,
    removal: &str,
) -> anyhow::Result<()> {
    let approved = decide(fixture, &fixture.person, removal).await?;
    assert_request_event_kinds(
        fixture,
        &approved.details.id,
        &[
            "knowledge.proposed",
            "request.created",
            "knowledge.removed",
            "knowledge.approved",
            "request.resolved",
        ],
        (bob, &fixture.person.person_id, false),
    )
    .await?;
    Ok(())
}

async fn seed_owner_direct_knowledge(
    fixture: &Fixture,
) -> anyhow::Result<(lorebay_core::KnowledgeEntry, lorebay_core::KnowledgeEntry)> {
    let created = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
            })
            .await?,
    )?;
    let edited = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                let changes = KnowledgeChanges::new(
                    None,
                    DisplayNameChange::Keep,
                    Some("Edited summary".into()),
                    Some("Edited content".into()),
                    None,
                )?;
                change_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    versioned_target(&created.entry.key, 1)?,
                    changes,
                )
                .await
            })
            .await?,
    )?;
    let restored = seed_move_and_rollback(fixture, &edited.entry.key).await?;
    let deleted = seed_deleted_entry(fixture).await?;
    Ok((restored, deleted))
}

async fn seed_move_and_rollback(
    fixture: &Fixture,
    key: &str,
) -> anyhow::Result<lorebay_core::KnowledgeEntry> {
    let moved = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                move_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    versioned_target(key, 2)?,
                    "Guides/Guide".into(),
                )
                .await
            })
            .await?,
    )?;
    direct_entry(
        fixture
            .state
            .run_write(async |write| {
                roll_back_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    versioned_target(&moved.key, 3)?,
                    1,
                )
                .await
            })
            .await?,
    )
}

async fn seed_deleted_entry(fixture: &Fixture) -> anyhow::Result<lorebay_core::KnowledgeEntry> {
    let retire = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Retire")?).await
            })
            .await?,
    )?;
    let deleted = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                delete_knowledge_entry(
                    write,
                    &fixture.person,
                    SPACE,
                    versioned_target(&retire.entry.key, 1)?,
                )
                .await
            })
            .await?,
    )?;
    assert_eq!(deleted.version, Some(2));
    Ok(deleted)
}

async fn submit_contributor_knowledge(
    fixture: &Fixture,
    bob: &Caller,
    restored: &lorebay_core::KnowledgeEntry,
    deleted: &lorebay_core::KnowledgeEntry,
) -> anyhow::Result<Vec<(SubmittedPersonRequest, PersonRequestAction)>> {
    let state = &fixture.state;
    let create = state
        .run_write(async |write| {
            create_knowledge_entry(write, bob, SPACE, new_entry("Contributor note")?).await
        })
        .await?;
    let edit = state
        .run_write(async |write| {
            let changes = KnowledgeChanges::new(
                None,
                DisplayNameChange::Keep,
                Some("Proposed summary".into()),
                None,
                None,
            )?;
            change_knowledge_entry(
                write,
                bob,
                SPACE,
                versioned_target(&restored.key, 4)?,
                changes,
            )
            .await
        })
        .await?;
    let mut items = vec![
        (proposed_outcome(create)?, PersonRequestAction::Create),
        (proposed_outcome(edit)?, PersonRequestAction::Change),
    ];
    items.extend(submit_contributor_entry_actions(state, bob, restored, deleted).await?);
    Ok(items)
}

async fn submit_contributor_entry_actions(
    state: &lorebay_core::LibraryState,
    bob: &Caller,
    restored: &lorebay_core::KnowledgeEntry,
    deleted: &lorebay_core::KnowledgeEntry,
) -> anyhow::Result<Vec<(SubmittedPersonRequest, PersonRequestAction)>> {
    let moved = state
        .run_write(async |write| {
            move_knowledge_entry(
                write,
                bob,
                SPACE,
                versioned_target(&restored.key, 4)?,
                "Moved/Guide".into(),
            )
            .await
        })
        .await?;
    let live_rollback = state
        .run_write(async |write| {
            roll_back_knowledge_entry(write, bob, SPACE, versioned_target(&restored.key, 4)?, 2)
                .await
        })
        .await?;
    let deleted_entry = state
        .run_write(async |write| {
            delete_knowledge_entry(write, bob, SPACE, versioned_target(&restored.key, 4)?).await
        })
        .await?;
    let deleted_rollback = state
        .run_write(async |write| {
            roll_back_knowledge_entry(write, bob, SPACE, versioned_target(&deleted.key, 2)?, 1)
                .await
        })
        .await?;
    Ok(vec![
        (proposed_outcome(moved)?, PersonRequestAction::Change),
        (
            proposed_outcome(live_rollback)?,
            PersonRequestAction::Change,
        ),
        (
            proposed_outcome(deleted_entry)?,
            PersonRequestAction::Delete,
        ),
        (
            proposed_outcome(deleted_rollback)?,
            PersonRequestAction::Change,
        ),
    ])
}

fn versioned_target(key: &str, version: i64) -> anyhow::Result<VersionedKnowledgeTarget> {
    Ok(VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(key.to_owned()))?,
        version,
    )?)
}

pub(super) fn direct_entry<T>(outcome: KnowledgeWriteOutcome<T>) -> anyhow::Result<T> {
    let KnowledgeWriteOutcome::Direct(value) = outcome else {
        anyhow::bail!("expected owner write to apply directly");
    };
    Ok(value)
}

fn proposed_outcome<T>(
    outcome: KnowledgeWriteOutcome<T>,
) -> anyhow::Result<SubmittedPersonRequest> {
    let KnowledgeWriteOutcome::Proposed(submitted) = outcome else {
        anyhow::bail!("expected contributor write to open a proposal");
    };
    Ok(*submitted)
}

#[tokio::test]
async fn task_arrivals_follow_holding_session_and_move_on_claim_or_write() {
    with_postgres(async |fixture| task_session_arrivals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| task_session_arrivals(fixture).await.unwrap()).await;
}

async fn task_session_arrivals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let charlie = person(fixture, "charlie").await?;
    member(fixture, "charlie", SpaceRole::Admin).await?;
    proposal(fixture, &fixture.person, "Seed").await?;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(TaskSettings {
            claim_lease: Duration::from_secs(10),
            lapse: Duration::from_secs(30),
            quiet: Duration::from_secs(2),
            quiet_early: Duration::from_secs(2),
            ..Default::default()
        }),
        ..Gates::default()
    });
    let sign_in = Uuid::now_v7().to_string();
    let sess_1 = session_caller(fixture, &sign_in, "sess-1");
    let sess_2 = session_caller(fixture, &sign_in, "sess-2");
    for caller in [&sess_1, &sess_2] {
        list_arrivals(&state, caller, None).await?;
    }
    let task_1 = start_session_task(&state, &sess_1, "Session 1 work").await?;
    let task_2 = start_session_task(&state, &sess_2, "Session 2 work").await?;
    let req_1 = submit_task_proposal(&state, &sess_1, &task_1, "Task 1 entry").await?;
    let req_2 = submit_task_proposal(&state, &sess_2, &task_2, "Task 2 entry").await?;
    assert_eq!(req_1.1, bob.person_id);
    assert_eq!(req_2.1, charlie.person_id);
    let (req_1, req_2) = (req_1.0, req_2.0);
    let dave = person(fixture, "dave").await?;
    member(fixture, "dave", SpaceRole::Admin).await?;
    let erin = person(fixture, "erin").await?;
    member(fixture, "erin", SpaceRole::Admin).await?;
    demote_to_viewer(fixture, &["bob", "charlie"]).await?;
    assert_session_arrivals(&state, (&sess_1, &[&req_1]), (&sess_2, &[&req_2])).await?;

    state
        .run_write(async |write| claim_task(write, &sess_2, target(&task_1)).await)
        .await?;
    assert_session_arrivals(&state, (&sess_1, &[]), (&sess_2, &[&req_1, &req_2])).await?;

    let planned = assert_holder_writes_move_session(
        (fixture, &state),
        (&sess_1, &sess_2),
        &task_1,
        (&req_1, &req_2),
    )
    .await?;
    assert_other_holder_arrival(fixture, &state, (&sess_1, &sess_2), &dave).await?;
    assert_lapsed_and_ended_task_arrivals(
        (fixture, &state, &clock),
        (&sess_1, &sess_2),
        (&task_1, &task_2, &planned),
        (&req_1, &req_2, &erin),
    )
    .await
}

async fn assert_holder_writes_move_session(
    (fixture, state): (&Fixture, &LibraryState),
    (sess_1, sess_2): (&Caller, &Caller),
    task_1: &CreatedTask,
    (req_1, req_2): (&str, &str),
) -> anyhow::Result<CreatedTask> {
    let checkpoint = NewCheckpoint {
        spend: None,
        headline: "Moved to sess-1".to_owned().try_into()?,
        body: None,
        steps: None,
        result: None,
    };
    state
        .run_write(async |write| add_checkpoint(write, sess_1, target(task_1), checkpoint).await)
        .await?;
    assert_session_arrivals(state, (sess_1, &[req_1]), (sess_2, &[req_2])).await?;

    let changes = TaskChanges::builder()
        .title(Some("Moved to sess-2".to_owned().try_into()?))
        .state(None)
        .result(None)
        .build();
    state
        .run_write(async |write| change_task(write, sess_2, target(task_1), changes).await)
        .await?;
    assert_session_arrivals(state, (sess_1, &[]), (sess_2, &[req_1, req_2])).await?;

    let planned_title: TaskTitle = "Planned child".to_owned().try_into()?;
    let planned = state
        .run_write(async |write| {
            plan_task(write, sess_1, SPACE, task_1.task_id.expose(), planned_title).await
        })
        .await?;
    assert_session_arrivals(state, (sess_1, &[req_1]), (sess_2, &[req_2])).await?;

    let file = register(state, &fixture.streams, sess_2, task_1).await;
    assert_session_arrivals(state, (sess_1, &[]), (sess_2, &[req_1, req_2])).await?;

    put(fixture, &file, b"result").await;
    complete(state, &fixture.streams, sess_1, target(task_1), &file.id).await?;
    assert_session_arrivals(state, (sess_1, &[req_1]), (sess_2, &[req_2])).await?;

    state
        .run_write(async |write| {
            submit_person_request(
                write,
                sess_2,
                PersonRequestSource::Task(target(task_1)),
                create("Moved via proposal")?,
            )
            .await
        })
        .await?;
    assert_session_arrivals(state, (sess_1, &[]), (sess_2, &[req_1, req_2])).await?;

    ask_task_question(
        state,
        sess_1,
        task_1,
        &fixture.person.person_id,
        "Moved via ask?",
    )
    .await?;
    assert_session_arrivals(state, (sess_1, &[req_1]), (sess_2, &[req_2])).await?;
    Ok(planned)
}

async fn assert_other_holder_arrival(
    fixture: &Fixture,
    state: &LibraryState,
    (sess_1, sess_2): (&Caller, &Caller),
    dave: &Caller,
) -> anyhow::Result<()> {
    let peer = fixture.agent_named(&fixture.agent, "Other holder").await;
    let peer_task = start_session_task(state, &peer, "Peer work").await?;
    let peer_req =
        ask_task_question(state, sess_1, &peer_task, &dave.person_id, "Peer question?").await?;
    demote_to_viewer(fixture, &["dave"]).await?;
    for caller in [sess_1, sess_2] {
        let ids = arrival_request_ids(state, caller).await?;
        assert!(ids.contains(&peer_req), "{ids:?}");
    }
    Ok(())
}

async fn assert_lapsed_and_ended_task_arrivals(
    (fixture, state, clock): (&Fixture, &LibraryState, &StepClock),
    (sess_1, sess_2): (&Caller, &Caller),
    (task_1, task_2, planned): (&CreatedTask, &CreatedTask, &CreatedTask),
    (req_1, req_2, erin): (&str, &str, &Caller),
) -> anyhow::Result<()> {
    end_session_tasks(state, (sess_1, sess_2), (task_1, task_2)).await?;
    for (caller, own, sibling) in [(sess_1, req_1, req_2), (sess_2, req_2, req_1)] {
        let ids = arrival_request_ids(state, caller).await?;
        assert!(ids.contains(own), "{ids:?}");
        assert!(!ids.contains(sibling), "{ids:?}");
    }

    state
        .run_write(async |write| claim_task(write, sess_1, target(planned)).await)
        .await?;
    let lapsed_req =
        ask_task_question(state, sess_1, planned, &erin.person_id, "Lapsed question?").await?;
    demote_to_viewer(fixture, &["erin"]).await?;
    assert!(
        arrival_request_ids(state, sess_1)
            .await?
            .contains(&lapsed_req)
    );
    assert!(
        !arrival_request_ids(state, sess_2)
            .await?
            .contains(&lapsed_req)
    );

    clock.advance(41);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await?
    {
        after = Some(next);
    }
    assert!(
        arrival_request_ids(state, sess_1)
            .await?
            .contains(&lapsed_req)
    );
    assert!(
        !arrival_request_ids(state, sess_2)
            .await?
            .contains(&lapsed_req)
    );

    state
        .run_write(async |write| claim_task(write, sess_2, target(planned)).await)
        .await?;
    assert!(
        !arrival_request_ids(state, sess_1)
            .await?
            .contains(&lapsed_req)
    );
    assert!(
        arrival_request_ids(state, sess_2)
            .await?
            .contains(&lapsed_req)
    );
    Ok(())
}

async fn end_session_tasks(
    state: &LibraryState,
    (sess_1, sess_2): (&Caller, &Caller),
    (task_1, task_2): (&CreatedTask, &CreatedTask),
) -> anyhow::Result<()> {
    let done = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Done".to_owned()))
                .build(),
        )?),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    let canceled = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words: "Ended elsewhere".to_owned().try_into()?,
            of: None,
        },
        side_effects: None,
        confirm: false,
    };
    state
        .run_write(async |write| finish_task(write, sess_1, target(task_1), done).await)
        .await?;
    state
        .run_write(async |write| cancel_task(write, sess_2, target(task_2), canceled).await)
        .await?;
    Ok(())
}

fn session_caller(fixture: &Fixture, sign_in_id: &str, session_key: &str) -> Caller {
    Caller {
        agent_sign_in_id: Some(sign_in_id.to_owned()),
        agent_session_key: Some(session_key.to_owned()),
        ..fixture.agent.clone()
    }
}

async fn start_session_task(
    state: &LibraryState,
    caller: &Caller,
    title: &str,
) -> anyhow::Result<CreatedTask> {
    let title: TaskTitle = title.to_owned().try_into()?;
    Ok(state
        .run_write(async |write| create_task(write, caller, SPACE, title).await)
        .await?)
}

async fn submit_task_proposal(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    name: &str,
) -> anyhow::Result<(String, String)> {
    let submitted = state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                PersonRequestSource::Task(target(task)),
                create(name)?,
            )
            .await
        })
        .await?;
    let waiter = submitted
        .person_request
        .details
        .waits_on
        .as_ref()
        .map(|person| person.id.clone())
        .unwrap_or_default();
    Ok((submitted.person_request.details.id, waiter))
}

async fn ask_task_question(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    to: &str,
    question: &str,
) -> anyhow::Result<String> {
    let asked = state
        .run_write(async |write| {
            ask_question(
                write,
                caller,
                SPACE,
                serde_json::from_value(json!({
                    "to": to,
                    "task_id": task.task_id,
                    "question": question,
                    "wait": false
                }))
                .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await?;
    Ok(asked.request.details.id)
}

async fn demote_to_viewer(fixture: &Fixture, people: &[&str]) -> anyhow::Result<()> {
    for name in people {
        change_space_member_role(
            &fixture.state,
            &fixture.person,
            SPACE,
            name,
            SpaceRole::Viewer,
        )
        .await?;
    }
    Ok(())
}

async fn arrival_request_ids(
    state: &LibraryState,
    caller: &Caller,
) -> anyhow::Result<BTreeSet<String>> {
    Ok(list_arrivals(state, caller, None)
        .await?
        .items
        .into_iter()
        .filter_map(|arrival| arrival.request_id)
        .collect())
}

async fn assert_session_arrivals(
    state: &LibraryState,
    (sess_1, expected_1): (&Caller, &[&str]),
    (sess_2, expected_2): (&Caller, &[&str]),
) -> anyhow::Result<()> {
    assert_eq!(
        arrival_request_ids(state, sess_1).await?,
        expected_1.iter().map(|id| (*id).to_owned()).collect()
    );
    assert_eq!(
        arrival_request_ids(state, sess_2).await?,
        expected_2.iter().map(|id| (*id).to_owned()).collect()
    );
    Ok(())
}

#[tokio::test]
async fn list_arrivals_serializes_with_ordinary_delivery_on_session_ack() {
    with_postgres(async |fixture| {
        assert_ack_serialization(fixture, true).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_ack_serialization(fixture, false).await.unwrap();
    })
    .await;
}

async fn assert_ack_serialization(fixture: &Fixture, observe_lock: bool) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let sess = session_caller(fixture, &Uuid::now_v7().to_string(), "sess-lock");
    let task = start_session_task(&fixture.state, &sess, "Lock ack task").await?;
    let q1 = ask_task_question(&fixture.state, &sess, &task, &bob.person_id, "First?").await?;
    let q2 = ask_task_question(&fixture.state, &sess, &task, &bob.person_id, "Second?").await?;
    assert!(
        list_arrivals(&fixture.state, &sess, None)
            .await?
            .items
            .is_empty()
    );
    let _ = answer(&fixture.state, &bob, &q1, "One").await?;
    let _ = answer(&fixture.state, &bob, &q2, "Two").await?;
    let seen = list_arrivals(&fixture.state, &sess, None).await?;
    assert_eq!(seen.items.len(), 2);

    if observe_lock {
        let pause = Pause::default();
        let gated = fixture.state_with(Gates {
            before_commit: Some(pause.gate()),
            ..Gates::default()
        });
        let first_id = seen.items[0].id.clone();
        let delivery = tokio::spawn({
            let sess = sess.clone();
            async move { deliver_ordinary_arrivals(&gated, &sess).await }
        });
        pause.reached().await;
        let reader = tokio::spawn({
            let state = fixture.state.clone();
            let sess = sess.clone();
            async move { list_arrivals(&state, &sess, Some(&first_id)).await }
        });
        wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
            queries[0].contains("agent_arrival_ack")
        })
        .await?;
        pause.release();
        let delivered = delivery.await??;
        let after = reader.await??;
        assert_eq!(delivered.items.len(), 2);
        assert!(after.items.is_empty(), "{after:?}");
    } else {
        let delivered = deliver_ordinary_arrivals(&fixture.state, &sess).await?;
        let after = list_arrivals(&fixture.state, &sess, Some(&seen.items[0].id)).await?;
        assert_eq!(delivered.items.len(), 2);
        assert!(after.items.is_empty(), "{after:?}");
    }
    Ok(())
}

#[tokio::test]
async fn arrival_counter_orders_concurrent_producers_by_commit() {
    with_postgres(async |fixture| {
        assert_counter_commit_order(fixture, true).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_counter_commit_order(fixture, false).await.unwrap();
    })
    .await;
}

async fn assert_counter_commit_order(fixture: &Fixture, observe_lock: bool) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(TaskSettings {
            claim_lease: Duration::from_secs(10),
            lapse: Duration::from_secs(30),
            quiet: Duration::from_secs(2),
            quiet_early: Duration::from_secs(2),
            ..Default::default()
        }),
        ..Gates::default()
    });
    let (charlie, sess_b, task_1, q1, q2) = seed_counter_tasks(fixture, &state, &clock).await?;

    if observe_lock {
        race_counter_writers(fixture, &state, clock, (&charlie, &sess_b, &task_1, &q2)).await?;
    } else {
        state
            .run_write(async |write| claim_task(write, &sess_b, target(&task_1)).await)
            .await?;
        answer(&state, &charlie, &q2, "Second answer").await?;
    }

    let ordered = list_arrivals(&state, &sess_b, None).await?;
    let ids: Vec<_> = ordered
        .items
        .iter()
        .filter_map(|item| item.request_id.as_deref())
        .collect();
    assert_eq!(ids, vec![q1.as_str(), q2.as_str()]);
    Ok(())
}

#[tokio::test]
async fn plan_task_does_not_hold_arrival_counter_while_waiting_on_space() {
    with_postgres(async |fixture| {
        assert_plan_task_lock_order(fixture).await.unwrap();
    })
    .await;
}

async fn assert_plan_task_lock_order(fixture: &Fixture) -> anyhow::Result<()> {
    let (space_a_id, other_space_id, bob, sess_b, parent, q_parent, q_other) =
        seed_plan_task_lock_race(fixture).await?;
    let space_uuid = Uuid::parse_str(&space_a_id)?;
    let held = fixture.database.begin().await?;
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space"))
            .and_where(Expr::col(Alias::new("id")).eq(space_uuid))
            .lock_exclusive(),
    )
    .await?;

    let child_title: TaskTitle = "Child under lock".to_owned().try_into()?;
    let planner = tokio::spawn({
        let state = fixture.state.clone();
        let sess_b = sess_b.clone();
        let parent_id = parent.task_id.expose().to_owned();
        async move {
            state
                .run_write(async |write| {
                    plan_task(write, &sess_b, SPACE, &parent_id, child_title).await
                })
                .await
        }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("next_task_number")
    })
    .await?;

    timeout(Duration::from_secs(5), async {
        let input = serde_json::from_value(json!({"text": "Unblocked"}))?;
        fixture
            .state
            .run_write(async |write| {
                lorebay_core::answer_request(write, &bob, &other_space_id, &q_other, input).await
            })
            .await?;
        Ok::<_, anyhow::Error>(())
    })
    .await??;

    held.rollback().await?;
    planner.await??;

    let arrived = list_arrivals(&fixture.state, &sess_b, None).await?;
    assert_eq!(arrived.items.len(), 1, "{arrived:?}");
    assert_eq!(
        arrived.items[0].request_id.as_deref(),
        Some(q_parent.as_str())
    );
    Ok(())
}

type PlanTaskRaceSeed = (String, String, Caller, Caller, CreatedTask, String, String);

async fn seed_plan_task_lock_race(fixture: &Fixture) -> anyhow::Result<PlanTaskRaceSeed> {
    fixture.space().await;
    let space_a = read_space(&fixture.state, &fixture.person, SPACE).await?;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let other_space = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other space".into(), None)?,
    )
    .await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        &other_space.id,
        "bob",
        SpaceRole::Admin,
    )
    .await?;

    let sign_in = Uuid::now_v7().to_string();
    let sess_a = session_caller(fixture, &sign_in, "sess-lock-a");
    let sess_b = session_caller(fixture, &sign_in, "sess-lock-b");
    for sess in [&sess_a, &sess_b] {
        assert!(
            list_arrivals(&fixture.state, sess, None)
                .await?
                .items
                .is_empty()
        );
    }
    let parent = start_session_task(&fixture.state, &sess_a, "Locked parent").await?;
    let q_parent =
        ask_task_question(&fixture.state, &sess_a, &parent, &bob.person_id, "Parent?").await?;
    let _ = answer(&fixture.state, &bob, &q_parent, "Parent answered").await?;

    let other_agent = Caller {
        account_id: None,
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Other agent".into(),
        }),
        ..fixture.person.clone()
    };
    fixture.join_agent(&other_agent, &other_space.id).await;
    let q_other = ask_question_in_space(
        &fixture.state,
        &other_agent,
        &other_space.id,
        &bob.person_id,
    )
    .await?;
    Ok((
        space_a.id,
        other_space.id,
        bob,
        sess_b,
        parent,
        q_parent,
        q_other,
    ))
}

async fn ask_question_in_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    to: &str,
) -> anyhow::Result<String> {
    let input = serde_json::from_value(json!({"to": to, "question": "Other?", "wait": false}))?;
    Ok(state
        .run_write(async |write| ask_question(write, caller, space, input).await)
        .await?
        .request
        .details
        .id)
}

async fn race_counter_writers(
    fixture: &Fixture,
    state: &LibraryState,
    clock: Arc<StepClock>,
    (charlie, sess_b, task_1, q2): (&Caller, &Caller, &CreatedTask, &str),
) -> anyhow::Result<()> {
    let pause = Pause::default();
    let gated = fixture.state_with(Gates {
        clock: Some(clock),
        before_commit: Some(pause.gate()),
        ..Gates::default()
    });
    let first = tokio::spawn({
        let sess_b = sess_b.clone();
        let claimed_target = task_1.clone();
        async move {
            gated
                .run_write(async |write| claim_task(write, &sess_b, target(&claimed_target)).await)
                .await
        }
    });
    pause.reached().await;
    let second = tokio::spawn({
        let state = state.clone();
        let charlie = charlie.clone();
        let q2 = q2.to_owned();
        async move { answer(&state, &charlie, &q2, "Second answer").await }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("agent_arrival_counter")
    })
    .await?;
    let mid_read = list_arrivals(state, sess_b, None).await?;
    assert!(mid_read.items.is_empty(), "{mid_read:?}");
    pause.release();
    first.await??;
    second.await??;
    Ok(())
}

async fn seed_counter_tasks(
    fixture: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
) -> anyhow::Result<(Caller, Caller, CreatedTask, String, String)> {
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let charlie = person(fixture, "charlie").await?;
    member(fixture, "charlie", SpaceRole::Admin).await?;
    let sign_in = Uuid::now_v7().to_string();
    let sess_a = session_caller(fixture, &sign_in, "sess-seq-a");
    let sess_b = session_caller(fixture, &sign_in, "sess-seq-b");
    let seed_task = start_session_task(state, &sess_a, "Counter parent").await?;
    let planned_title: TaskTitle = "Counter task 1".to_owned().try_into()?;
    let task_1 = state
        .run_write(async |write| {
            plan_task(
                write,
                &sess_a,
                SPACE,
                seed_task.task_id.expose(),
                planned_title,
            )
            .await
        })
        .await?;
    state
        .run_write(async |write| claim_task(write, &sess_a, target(&task_1)).await)
        .await?;
    let q1 = ask_task_question(state, &sess_a, &task_1, &bob.person_id, "First?").await?;
    for sess in [&sess_a, &sess_b] {
        assert!(list_arrivals(state, sess, None).await?.items.is_empty());
    }
    answer(state, &bob, &q1, "First answer").await?;
    clock.advance(41);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await?
    {
        after = Some(next);
    }
    let task_2 = start_session_task(state, &sess_b, "Counter task 2").await?;
    let q2 = ask_task_question(state, &sess_b, &task_2, &charlie.person_id, "Second?").await?;
    Ok((charlie, sess_b, task_1, q1, q2))
}

async fn answer(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
    body: &str,
) -> anyhow::Result<lorebay_core::DecidedRequest> {
    let input = serde_json::from_value(json!({"text": body}))?;
    Ok(state
        .run_write(async |write| {
            lorebay_core::answer_request(write, caller, SPACE, request_id, input).await
        })
        .await?)
}

#[tokio::test]
async fn rule_knowledge_does_not_deadlock_with_task_submission_on_postgres() {
    with_postgres(async |fixture| {
        assert_rule_knowledge_submission_lock_order(fixture)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn rule_knowledge_does_not_deadlock_with_task_lock_and_arrival_counter_on_postgres() {
    with_postgres(async |fixture| {
        assert_rule_knowledge_task_lock_order(fixture, RuleKnowledgeTaskLockTarget::ArrivalCounter)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn rule_knowledge_does_not_deadlock_with_task_delete_cascade_on_postgres() {
    with_postgres(async |fixture| {
        assert_rule_knowledge_task_lock_order(fixture, RuleKnowledgeTaskLockTarget::ParentFromTask)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn cancel_task_does_not_deadlock_with_blocked_task_lock_and_arrival_counter_on_postgres() {
    with_postgres(async |fixture| assert_cancel_blocker_lock_order(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn claim_task_move_does_not_deadlock_with_request_settlement_on_postgres() {
    with_postgres(async |fixture| {
        assert_claim_task_move_settlement_lock_order(fixture)
            .await
            .unwrap();
    })
    .await;
}

enum RuleKnowledgeTaskLockTarget {
    ArrivalCounter,
    ParentFromTask,
}

async fn assert_rule_knowledge_task_lock_order(
    fixture: &Fixture,
    second: RuleKnowledgeTaskLockTarget,
) -> anyhow::Result<()> {
    let (_sess_a, task, key, parent_uuid) = seed_rule_submission_lock_race(fixture).await?;
    let task_random_uuid =
        decode_task_id(task.task_id.expose()).ok_or_else(|| anyhow::anyhow!("invalid task id"))?;
    let tenant_uuid = Uuid::parse_str(&fixture.person.tenant_id)?;

    let held = fixture.database.begin().await?;
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space_task"))
            .and_where(Expr::col(Alias::new("random_id")).eq(task_random_uuid))
            .lock_exclusive(),
    )
    .await?;

    let marking = tokio::spawn({
        let state = fixture.state.clone();
        let owner = fixture.person.clone();
        let key = key.clone();
        async move {
            state
                .run_write(async |write| {
                    rule_knowledge(write, &owner, SPACE, versioned_target(&key, 1)?, true).await
                })
                .await
        }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("space_task") || queries[0].contains("agent_arrival")
    })
    .await?;

    take_rule_knowledge_second_lock(&held, second, tenant_uuid, parent_uuid).await?;
    held.rollback().await?;
    let mark_outcome = timeout(Duration::from_secs(5), marking).await???;
    assert!(matches!(mark_outcome, KnowledgeWriteOutcome::Direct(_)));
    Ok(())
}

async fn take_rule_knowledge_second_lock(
    held: &sea_orm::DatabaseTransaction,
    second: RuleKnowledgeTaskLockTarget,
    tenant_uuid: Uuid,
    parent_uuid: Uuid,
) -> anyhow::Result<()> {
    match second {
        RuleKnowledgeTaskLockTarget::ArrivalCounter => {
            held.query_one(
                Query::select()
                    .column(Asterisk)
                    .from(Alias::new("agent_arrival_counter"))
                    .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_uuid))
                    .lock_exclusive(),
            )
            .await?;
        }
        RuleKnowledgeTaskLockTarget::ParentFromTask => {
            held.execute(
                Query::update()
                    .table(Alias::new("space_person_request"))
                    .value(Alias::new("from_task_id"), Option::<Uuid>::None)
                    .and_where(Expr::col(Alias::new("id")).eq(parent_uuid)),
            )
            .await?;
        }
    }
    Ok(())
}

async fn assert_cancel_blocker_lock_order(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let agent = session_caller(fixture, &Uuid::now_v7().to_string(), "sess-cancel");
    let blocker = start_session_task(&fixture.state, &agent, "Books").await?;
    let parent = start_session_task(&fixture.state, &agent, "Parent").await?;
    let child = NewTask::builder()
        .title(TaskTitle::try_from("Suppliers".to_owned())?)
        .blocked_by(vec![blocker.task_id.expose().to_owned()])
        .build();
    let blocked = fixture
        .state
        .run_write(async |write| {
            plan_task(write, &agent, SPACE, parent.task_id.expose(), child).await
        })
        .await?;
    let blocked_uuid = decode_task_id(blocked.task_id.expose())
        .ok_or_else(|| anyhow::anyhow!("invalid task id"))?;
    let tenant_uuid = Uuid::parse_str(&fixture.person.tenant_id)?;
    list_arrivals(&fixture.state, &agent, None).await?;
    let held = fixture.database.begin().await?;
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space_task"))
            .and_where(Expr::col(Alias::new("random_id")).eq(blocked_uuid))
            .lock_exclusive(),
    )
    .await?;

    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: "Already closed".to_owned().try_into()?,
            of: None,
        })
        .build();
    let canceling = fixture
        .state
        .run_write(async |write| cancel_task(write, &agent, target(&blocker), input.clone()).await);
    timeout(Duration::from_secs(5), canceling).await??;

    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("agent_arrival_counter"))
            .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_uuid))
            .lock_exclusive(),
    )
    .await?;
    held.rollback().await?;
    let arrived = list_arrivals(&fixture.state, &agent, None).await?;
    assert_eq!(arrived.items.len(), 1);
    assert_eq!(arrived.items[0].kind, "upstream_canceled");
    Ok(())
}

async fn assert_claim_task_move_settlement_lock_order(fixture: &Fixture) -> anyhow::Result<()> {
    let (sess_a, task, key, parent_uuid) = seed_rule_submission_lock_race(fixture).await?;
    fixture
        .state
        .run_write(async |write| {
            rule_knowledge(
                write,
                &fixture.person,
                SPACE,
                versioned_target(&key, 1)?,
                true,
            )
            .await
        })
        .await?;
    let tenant_uuid = Uuid::parse_str(&fixture.person.tenant_id)?;
    let sess_b = Caller {
        agent_session_key: Some("sess-rule-b".into()),
        ..sess_a
    };

    list_arrivals(&fixture.state, &sess_b, None).await?;
    let held = fixture.database.begin().await?;
    held.execute(
        Query::update()
            .table(Alias::new("space_person_request"))
            .value(Alias::new("open_task_id"), Option::<Uuid>::None)
            .and_where(Expr::col(Alias::new("id")).eq(parent_uuid)),
    )
    .await?;

    let claiming = tokio::spawn({
        let state = fixture.state.clone();
        let claimed_target = task.clone();
        let sess_b = sess_b.clone();
        async move {
            state
                .run_write(async |write| claim_task(write, &sess_b, target(&claimed_target)).await)
                .await
        }
    });
    let claimed = timeout(Duration::from_secs(5), claiming).await???;

    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("agent_arrival_counter"))
            .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_uuid))
            .lock_exclusive(),
    )
    .await?;

    held.rollback().await?;
    assert_eq!(claimed.task.task_id.expose(), task.task_id.expose());
    let arrived = list_arrivals(&fixture.state, &sess_b, None).await?;
    assert_eq!(arrived.items.len(), 1);
    assert_eq!(arrived.items[0].request_id, Some(parent_uuid.to_string()));
    Ok(())
}

#[tokio::test]
async fn delete_task_clears_pending_arrivals_from_same_transaction() {
    with_postgres(async |fixture| {
        assert_delete_task_clears_same_tx_pending_arrivals(fixture)
            .await
            .unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_delete_task_clears_same_tx_pending_arrivals(fixture)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_delete_task_clears_same_tx_pending_arrivals(
    fixture: &Fixture,
) -> anyhow::Result<()> {
    assert_cancel_then_delete_discards_arrival(fixture).await?;
    assert_answer_then_delete_clears_task_id(fixture).await
}

async fn assert_cancel_then_delete_discards_arrival(fixture: &Fixture) -> anyhow::Result<()> {
    let timers = TaskSettings {
        claim_lease: Duration::ZERO,
        ..Default::default()
    };
    let state = fixture.state_with(Gates {
        task_timers: Some(timers),
        ..Default::default()
    });
    let cancel_input = CancelTaskInput {
        reason: TaskCancelReason::Person("No longer needed".to_owned().try_into()?),
        side_effects: None,
        confirm: true,
    };
    let cancel_tx = fixture.database.begin().await?;
    state
        .run_write_in_transaction(&cancel_tx, async |write| {
            let space = create_space_as_owner_in(
                write,
                &fixture.person,
                NewSpace::new("Cancel delete space".into(), None)?,
            )
            .await?;
            admit_agent(write, &fixture.agent, &space.slug).await?;
            let canceled_task = create_task(
                write,
                &fixture.agent,
                &space.slug,
                TaskTitle::try_from("Canceled then deleted".to_owned())?,
            )
            .await?;
            cancel_task(write, &fixture.person, target(&canceled_task), cancel_input).await?;
            delete_task(write, &fixture.person, target(&canceled_task)).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    cancel_tx.commit().await?;
    assert!(
        list_arrivals(&state, &fixture.agent, None)
            .await?
            .items
            .is_empty()
    );
    Ok(())
}

async fn assert_answer_then_delete_clears_task_id(fixture: &Fixture) -> anyhow::Result<()> {
    let sess_a = session_caller(fixture, &Uuid::now_v7().to_string(), "sess-answer-delete");
    let empty = list_arrivals(&fixture.state, &sess_a, None).await?;
    assert!(empty.items.is_empty(), "{empty:?}");
    let answer_tx = fixture.database.begin().await?;
    let request_id = fixture
        .state
        .run_write_in_transaction(&answer_tx, async |write| {
            answer_then_delete_in_tx(write, &fixture.person, &sess_a).await
        })
        .await?;
    answer_tx.commit().await?;
    let answers = list_arrivals(&fixture.state, &sess_a, None).await?;
    assert_eq!(answers.items.len(), 1, "{answers:?}");
    assert_eq!(answers.items[0].kind, "answer");
    assert_eq!(
        answers.items[0].request_id.as_deref(),
        Some(request_id.value.as_str())
    );
    assert_eq!(answers.items[0].task_id, None);
    Ok(())
}

async fn answer_then_delete_in_tx(
    write: &mut lorebay_core::Write<'_>,
    owner: &Caller,
    sess_a: &Caller,
) -> anyhow::Result<String> {
    let space = create_space_as_owner_in(
        write,
        owner,
        NewSpace::new("Answer delete space".into(), None)?,
    )
    .await?;
    admit_agent(write, sess_a, &space.slug).await?;
    let req_task = create_task(
        write,
        sess_a,
        &space.slug,
        TaskTitle::try_from("Answered then deleted".to_owned())?,
    )
    .await?;
    let question = serde_json::from_value(json!({
        "to": owner.person_id,
        "task_id": req_task.task_id,
        "question": "Clear task id on delete?",
        "wait": false
    }))?;
    let asked = ask_question(write, sess_a, &space.slug, question).await?;
    let answer = serde_json::from_value(json!({"text": "Yes"}))?;
    lorebay_core::answer_request(write, owner, &space.slug, &asked.request.details.id, answer)
        .await?;
    delete_task(write, owner, target(&req_task)).await?;
    Ok(asked.request.details.id)
}

async fn assert_rule_knowledge_submission_lock_order(fixture: &Fixture) -> anyhow::Result<()> {
    let (sess_a, task, key, parent_uuid) = seed_rule_submission_lock_race(fixture).await?;

    let held = fixture.database.begin().await?;
    held.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("space_person_request"))
            .and_where(Expr::col(Alias::new("id")).eq(parent_uuid))
            .lock_exclusive(),
    )
    .await?;

    let marking = tokio::spawn({
        let state = fixture.state.clone();
        let owner = fixture.person.clone();
        let key = key.clone();
        async move {
            state
                .run_write(async |write| {
                    rule_knowledge(write, &owner, SPACE, versioned_target(&key, 1)?, true).await
                })
                .await
        }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("space_person_request")
    })
    .await?;

    let submitting = tokio::spawn({
        let state = fixture.state.clone();
        async move { submit_concurrent_rule_change(&state, &sess_a, &task, &key).await }
    });
    wait_for_database_lock_waiters(&fixture.database, 2, |queries| {
        queries
            .iter()
            .any(|query| query.contains("space_person_request"))
            && queries
                .iter()
                .any(|query| query.contains("space_knowledge") || query.contains("member"))
    })
    .await?;

    held.rollback().await?;
    let mark_outcome = timeout(Duration::from_secs(5), marking).await???;
    assert!(matches!(mark_outcome, KnowledgeWriteOutcome::Direct(_)));
    let submit_outcome = timeout(Duration::from_secs(5), submitting).await??;
    assert_eq!(
        submit_outcome.unwrap_err().code(),
        "knowledge.version_changed"
    );
    Ok(())
}

async fn submit_concurrent_rule_change(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    key: &str,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    state
        .run_write(async |write| {
            submit_person_request(
                write,
                caller,
                PersonRequestSource::Task(target(task)),
                PersonRequestContent::Change {
                    target: versioned_target(key, 1)?,
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some("Concurrent proposal".into()),
                        None,
                        None,
                    )?,
                    rationale: Some("Concurrent proposal".into()),
                },
            )
            .await
        })
        .await
}

async fn seed_rule_submission_lock_race(
    fixture: &Fixture,
) -> anyhow::Result<(Caller, CreatedTask, String, Uuid)> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let entry = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                NewKnowledgeEntry::new("RuleEntry".into(), None, "Summary".into(), "Body".into())?,
            )
            .await
        })
        .await?;
    let KnowledgeWriteOutcome::Direct(entry) = entry else {
        anyhow::bail!("expected owner knowledge creation to apply directly");
    };
    let sess_a = session_caller(fixture, &Uuid::now_v7().to_string(), "sess-rule-a");
    let task = start_session_task(&fixture.state, &sess_a, "Rule conflict task").await?;
    let parent_uuid =
        seed_bob_pending_proposal(fixture, &sess_a, &task, &entry.entry.key, &bob).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    Ok((sess_a, task, entry.entry.key, parent_uuid))
}

async fn seed_bob_pending_proposal(
    fixture: &Fixture,
    sess_a: &Caller,
    task: &CreatedTask,
    key: &str,
    bob: &Caller,
) -> anyhow::Result<Uuid> {
    for attempt in ["Seed proposal", "Task proposal"] {
        let submitted = fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    sess_a,
                    PersonRequestSource::Task(target(task)),
                    PersonRequestContent::Change {
                        target: versioned_target(key, 1)?,
                        changes: KnowledgeChanges::new(
                            None,
                            DisplayNameChange::Keep,
                            Some(attempt.into()),
                            None,
                            None,
                        )?,
                        rationale: Some(attempt.into()),
                    },
                )
                .await
            })
            .await?;
        let waits_on = submitted
            .person_request
            .details
            .waits_on
            .as_ref()
            .map(|person| person.id.as_str());
        if waits_on == Some(bob.person_id.as_str()) {
            return Ok(Uuid::parse_str(&submitted.person_request.details.id)?);
        }
        let id = submitted.person_request.details.id;
        fixture
            .state
            .run_write(async |write| {
                withdraw_person_request(
                    write,
                    sess_a,
                    PersonRequestTarget::Space {
                        space: SPACE,
                        request: &id,
                    },
                    None,
                )
                .await
            })
            .await?;
    }
    anyhow::bail!("expected bob waiter")
}

#[tokio::test]
async fn claim_task_does_not_move_row_acknowledged_while_waiting() {
    with_postgres(async |fixture| {
        mover_waits_for_reader(fixture).await.unwrap();
    })
    .await;
}

async fn mover_waits_for_reader(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let sign_in = Uuid::now_v7().to_string();
    let a = session_caller(fixture, &sign_in, "mover-a");
    let b = session_caller(fixture, &sign_in, "mover-b");
    for caller in [&a, &b] {
        list_arrivals(&fixture.state, caller, None).await?;
    }
    let task = start_session_task(&fixture.state, &a, "Reader race").await?;
    let question = ask_task_question(&fixture.state, &a, &task, &bob.person_id, "Proceed?").await?;
    answer(&fixture.state, &bob, &question, "Yes").await?;
    let arrivals = list_arrivals(&fixture.state, &a, None).await?;
    let id = Uuid::parse_str(&arrivals.items[0].id)?;
    let reader = fixture.database.begin().await?;
    reader
        .query_one(
            Query::select()
                .column(Asterisk)
                .from(Alias::new("agent_arrival"))
                .and_where(Expr::col(Alias::new("id")).eq(id))
                .lock_exclusive(),
        )
        .await?;
    let moving = tokio::spawn({
        let state = fixture.state.clone();
        let caller = b.clone();
        async move {
            state
                .run_write(async |write| claim_task(write, &caller, target(&task)).await)
                .await
        }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("agent_arrival")
    })
    .await?;
    reader
        .execute(
            Query::update()
                .table(Alias::new("agent_arrival"))
                .value(Alias::new("acknowledged"), true)
                .and_where(Expr::col(Alias::new("id")).eq(id)),
        )
        .await?;
    reader.commit().await?;
    moving.await??;
    let delivered = deliver_ordinary_arrivals(&fixture.state, &b).await?;
    assert!(delivered.items.is_empty());
    let listed = list_arrivals(&fixture.state, &b, None).await?;
    assert!(listed.items.is_empty());
    Ok(())
}

#[tokio::test]
async fn ordinary_arrivals_preserve_session_row_committed_between_scope_reads() {
    with_postgres(async |fixture| {
        interleave_arrival_scope_reads(fixture).await.unwrap();
    })
    .await;
}

async fn interleave_arrival_scope_reads(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let sess = session_caller(fixture, &Uuid::now_v7().to_string(), "bounded");
    let task = start_session_task(&fixture.state, &sess, "Bounded read").await?;
    let q1 = ask_task_question(&fixture.state, &sess, &task, &bob.person_id, "First?").await?;
    let q2 = ask_task_question(&fixture.state, &sess, &task, &bob.person_id, "Second?").await?;
    let proposed = proposal(fixture, &sess, "Concurrent answer").await?;
    list_arrivals(&fixture.state, &sess, None).await?;
    answer(&fixture.state, &bob, &q1, "One").await?;
    let first = list_arrivals(&fixture.state, &sess, None).await?;
    let id = Uuid::parse_str(&first.items[0].id)?;
    let blocker = fixture.database.begin().await?;
    blocker
        .query_one(
            Query::select()
                .column(Asterisk)
                .from(Alias::new("agent_arrival"))
                .and_where(Expr::col(Alias::new("id")).eq(id))
                .lock_exclusive(),
        )
        .await?;
    let reading = tokio::spawn({
        let state = fixture.state.clone();
        let sess = sess.clone();
        async move { deliver_ordinary_arrivals(&state, &sess).await }
    });
    wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries[0].contains("agent_arrival") && !queries[0].contains("agent_arrival_ack")
    })
    .await?;
    answer(&fixture.state, &bob, &q2, "Two").await?;
    decide(
        fixture,
        &fixture.person,
        &proposed.person_request.details.proposals[0].id,
    )
    .await?;
    blocker.commit().await?;
    let delivered = reading.await??;
    let next = list_arrivals(&fixture.state, &sess, None).await?;
    assert!(
        next.items
            .iter()
            .any(|item| item.request_id.as_deref() == Some(q2.as_str())),
        "{next:?}"
    );
    assert_eq!(delivered.items.len(), 1);
    assert_eq!(next.items.len(), 2);
    Ok(())
}

#[tokio::test]
async fn delete_task_clears_request_task_links_and_keeps_pending_requests_decidable() {
    with_postgres(async |fixture| {
        assert_delete_task_clears_request_task_links(fixture)
            .await
            .unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_delete_task_clears_request_task_links(fixture)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_delete_task_clears_request_task_links(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Waiting task").await;
    let resolved_q = ask_task_question(
        &fixture.state,
        &fixture.agent,
        &task,
        &fixture.person.person_id,
        "Done?",
    )
    .await?;
    answer(&fixture.state, &fixture.person, &resolved_q, "Yes").await?;
    let (prop_req_id, _) =
        submit_task_proposal(&fixture.state, &fixture.agent, &task, "Task cleared entry").await?;
    let (same_request, _) =
        submit_task_proposal(&fixture.state, &fixture.agent, &task, "Another entry").await?;
    assert_eq!(same_request, prop_req_id);
    let pending_q = fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                serde_json::from_value(json!({
                    "to": fixture.person.person_id,
                    "task_id": task.task_id,
                    "question": "Still open?",
                    "wait": true
                }))
                .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await?
        .request
        .details
        .id;
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await?;
    assert_eq!(
        read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap_err()
            .code(),
        "task.not_found"
    );
    assert_cleared_task_requests_and_decide(fixture, &prop_req_id, &pending_q, &resolved_q).await
}

async fn assert_cleared_task_requests_and_decide(
    fixture: &Fixture,
    prop_req_id: &str,
    pending_q: &str,
    resolved_q: &str,
) -> anyhow::Result<()> {
    for (id, expected) in [
        (prop_req_id, PersonRequestStatus::Pending),
        (pending_q, PersonRequestStatus::Pending),
        (resolved_q, PersonRequestStatus::Resolved),
    ] {
        let req = read_person_request(&fixture.state, &fixture.person, SPACE, id).await?;
        assert_eq!(req.details.status, expected);
        assert!(req.details.task.is_none());
        assert_eq!(req.details.source_task_deleted, id != prop_req_id);
        assert!(req.details.target.is_none());
    }
    let answered = answer(&fixture.state, &fixture.person, pending_q, "Answered").await?;
    assert_eq!(
        answered.request.details.status,
        PersonRequestStatus::Resolved
    );
    let withdrawn = fixture
        .state
        .run_write(async |write| {
            withdraw_person_request(
                write,
                &fixture.agent,
                lorebay_core::PersonRequestTarget::Id(prop_req_id),
                None,
            )
            .await
        })
        .await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    Ok(())
}

#[tokio::test]
async fn archived_space_refuses_knowledge_rule_changes() {
    with_postgres(async |fixture| archived_rule_writes(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archived_rule_writes(fixture).await.unwrap()).await;
}

async fn archived_rule_writes(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{PersonRequestFilters, archive_space, list_person_requests};
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let entry = direct_entry(
        fixture
            .state
            .run_write(async |write| {
                create_knowledge_entry(write, &fixture.person, SPACE, new_entry("guide.md")?).await
            })
            .await?,
    )?;
    let state = &fixture.state;
    archive_space(state, &fixture.person, SPACE, true).await?;
    let before = list_person_requests(
        state,
        &fixture.person,
        SPACE,
        page(),
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    for caller in [&fixture.person, &bob] {
        for rule in [true, false] {
            let err = state
                .run_write(async |write| {
                    rule_knowledge(
                        write,
                        caller,
                        SPACE,
                        versioned_target(&entry.entry.key, 1)?,
                        rule,
                    )
                    .await
                })
                .await
                .unwrap_err();
            assert_eq!(err.code(), "space.archived");
        }
    }
    let after = list_person_requests(
        state,
        &fixture.person,
        SPACE,
        page(),
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    let entry = read_knowledge_entry(
        state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(None, Some(entry.entry.key))?,
    )
    .await?;
    assert_eq!(entry.version, Some(1));
    assert_eq!(before.items.len(), after.items.len());
    Ok(())
}
