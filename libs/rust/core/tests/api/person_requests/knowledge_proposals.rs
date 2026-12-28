use lorebay_core::{
    ActorChannel, ApprovalEdit, ApprovePersonRequestOutcome, Caller, CallerError, CreatedTask,
    DecisionBound, DisplayNameChange, Event, KnowledgeChanges, KnowledgeEntryState,
    KnowledgeFilters, KnowledgeInputError, KnowledgeProposalFilters, KnowledgeTarget,
    KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry, PageOptions, PersonRequestContent,
    PersonRequestError, PersonRequestFilters, PersonRequestRevision, PersonRequestSource,
    PersonRequestStatus, ProposalEditState, SpaceRole, SubmittedPersonRequest, TaskSettings,
    TaskTitle, TenantKind, VersionedKnowledgeTarget, approve_person_request,
    approve_person_request_with_edit, change_knowledge_entry, change_lapsed_claims, claim_task,
    create_knowledge_entry, delete_knowledge_entry, delete_tenant, list_knowledge,
    list_knowledge_proposals, list_knowledge_versions, list_person_requests, plan_task,
    read_knowledge_entry, read_person_request, revise_person_request, submit_person_request,
    submit_person_requests,
};
use lorebay_http::PageSizes;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbBackend, ExprTrait, Statement};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{
    Fixture, Gates, SPACE, TENANT_ID, browser, change_space_member_role, new_task, page, target,
    wait_for_events, with_postgres, with_sqlite,
};
use super::super::knowledge::create as create_entry;
use super::super::task_claims::StepClock;
use super::relays::decline;
use super::writes::{create, decide, direct_entry, member, new_entry, person, proposal};

/// An owner's entry with a Contributor's change to its summary waiting.
async fn waiting_change(fixture: &Fixture) -> anyhow::Result<(Caller, String)> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let created = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
        })
        .await?;
    let key = direct_entry(created)?.entry.key;
    let proposed = change_summary(fixture, &bob, &key, 1, "Bob's summary").await?;
    anyhow::ensure!(matches!(proposed, KnowledgeWriteOutcome::Proposed(_)));
    Ok((bob, key))
}

pub(super) async fn change_summary(
    fixture: &Fixture,
    caller: &Caller,
    key: &str,
    version: i64,
    summary: &str,
) -> anyhow::Result<KnowledgeWriteOutcome<lorebay_core::KnowledgeEntryWrite>> {
    let target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(key.to_owned()))?, version)?;
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some(summary.to_owned()),
        None,
        None,
    )?;
    Ok(fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(write, caller, SPACE, target, changes).await
        })
        .await?)
}

#[tokio::test]
async fn get_knowledge_says_change_waiting_while_proposal_is_open() {
    with_postgres(async |fixture| assert_change_waiting(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_change_waiting(fixture).await.unwrap()).await;
}

async fn assert_change_waiting(fixture: &Fixture) -> anyhow::Result<()> {
    let (_, key) = waiting_change(fixture).await?;
    let target = KnowledgeTarget::new(None, Some(key))?;
    let entry = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target).await?;
    assert_eq!(entry.state, KnowledgeEntryState::ChangeWaiting);
    Ok(())
}

#[tokio::test]
async fn list_knowledge_proposals_omits_link_when_entry_read_is_refused() {
    with_postgres(async |fixture| assert_entry_link_access(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_entry_link_access(fixture).await.unwrap()).await;
}

async fn assert_entry_link_access(fixture: &Fixture) -> anyhow::Result<()> {
    let (_, key) = waiting_change(fixture).await?;
    let entry = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(None, Some(key))?,
    )
    .await?;
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: entry.id.clone(),
            agent_only: false,
        })),
        ..Gates::default()
    });
    let link = async |state: &LibraryState| -> anyhow::Result<Option<String>> {
        let page = list_knowledge_proposals(
            state,
            &fixture.person,
            SPACE,
            page(),
            KnowledgeProposalFilters::default(),
        )
        .await?;
        Ok(page.page.items[0].proposals[0].entry.short_link.clone())
    };
    assert!(entry.short_link.is_some());
    assert_eq!(link(&fixture.state).await?, entry.short_link);
    assert_eq!(link(&denied).await?, None);
    let listed = async |state: &LibraryState| -> anyhow::Result<Option<String>> {
        let found = list_person_requests(
            state,
            &fixture.person,
            SPACE,
            page(),
            PersonRequestFilters::new(None, None)?,
        )
        .await?;
        Ok(found.items[0]
            .target
            .as_ref()
            .and_then(|t| t.short_link.clone()))
    };
    assert_eq!(listed(&fixture.state).await?, entry.short_link);
    assert_eq!(listed(&denied).await?, None);
    Ok(())
}

#[tokio::test]
async fn list_knowledge_versions_keeps_channel_per_batch_proposal() {
    with_postgres(async |f| assert_batch_channels(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_batch_channels(f).await.unwrap()).await;
}

async fn assert_batch_channels(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = new_task(&fixture.state, &fixture.agent, "Batch").await;
    let batch = vec![create("First")?, create("Second")?];
    let submitted = fixture
        .state
        .run_write(async |w| {
            submit_person_requests(
                w,
                &fixture.agent,
                PersonRequestSource::Task(target(&task)),
                batch,
            )
            .await
        })
        .await?;
    let first = &submitted[0].person_request.details.proposals[0];
    let second = &submitted[0].person_request.details.proposals[1];
    let web = browser(&fixture.person);
    let mut cli = fixture.person.clone();
    cli.channel = Some(ActorChannel::Cli);
    for (actor, prop) in [(&web, first), (&cli, second)] {
        fixture
            .state
            .run_write(async |w| {
                approve_person_request(w, actor, SPACE, &prop.id, (prop.hash.clone(), None)).await
            })
            .await?;
    }
    for (prop, expected) in [(first, "web"), (second, "cli_sign_in")] {
        let versions = list_knowledge_versions(
            &fixture.state,
            &fixture.person,
            SPACE,
            KnowledgeTarget::new(None, prop.target.key.clone())?,
            page(),
        )
        .await?;
        assert_eq!(
            versions.items[0].provenance.channel_code.as_deref(),
            Some(expected)
        );
    }
    Ok(())
}

#[tokio::test]
async fn get_knowledge_names_writer_and_approver_when_person_approves_agent_change() {
    with_postgres(async |fixture| assert_writer_and_approver(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_writer_and_approver(fixture).await.unwrap()).await;
}

async fn assert_writer_and_approver(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let submitted = proposal(fixture, &fixture.agent, "Guide").await?;
    decide(fixture, &browser(&bob), &submitted.proposal_ids[0]).await?;
    let mut provenance = provenance_of(fixture, "Guide").await?;
    provenance["at"].take();
    let agent = fixture.agent.agent.as_ref().unwrap();
    assert_eq!(
        provenance,
        json!({
            "written_by": {
                "person": {"id": fixture.person.person_id, "name": "alice"},
                "agent": {"id": agent.id, "name": agent.name},
            },
            "approved_by": {"id": bob.person_id, "name": "bob"},
            "at": null,
            "channel": "on the web",
            "channel_code": "web",
            "channel_values": {},
            "mark": null,
        })
    );
    Ok(())
}

async fn provenance_of(fixture: &Fixture, path: &str) -> anyhow::Result<serde_json::Value> {
    let target = KnowledgeTarget::new(Some(path.to_owned()), None)?;
    let entry = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target).await?;
    Ok(serde_json::to_value(entry)?["provenance"].take())
}

#[tokio::test]
async fn get_knowledge_names_second_agent_after_reclaim_opens_new_request() {
    with_postgres(async |fixture| assert_second_agent_named(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_second_agent_named(fixture).await.unwrap()).await;
}

async fn assert_second_agent_named(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let second = fixture.agent_named(&fixture.person, "Lark").await;
    let contents = (create("First")?, create("Second")?);
    let (_, added) = two_agents_propose(fixture, &second, contents).await?;
    decide(fixture, &fixture.person, &added.proposal_ids[0]).await?;
    let provenance = provenance_of(fixture, "Second").await?;
    assert_eq!(provenance["written_by"]["agent"]["name"], "Lark");
    Ok(())
}

/// The fixture's agent and `second` in turn, each while it holds the task, open separate requests.
async fn two_agents_propose(
    fixture: &Fixture,
    second: &Caller,
    (first, added): (PersonRequestContent, PersonRequestContent),
) -> anyhow::Result<(SubmittedPersonRequest, SubmittedPersonRequest)> {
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
    let task = planned_task(&state, &fixture.agent).await?;
    claim(&state, &fixture.agent, &task).await?;
    let submit = async |caller: &Caller, content| -> anyhow::Result<SubmittedPersonRequest> {
        let mut submitted = state
            .run_write(async |write| {
                let source = PersonRequestSource::Task(target(&task));
                submit_person_requests(write, caller, source, vec![content]).await
            })
            .await?;
        Ok(submitted.remove(0))
    };
    let first = submit(&fixture.agent, first).await?;
    lapse_claims(&state, &clock).await?;
    claim(&state, second, &task).await?;
    let added = submit(second, added).await?;
    assert_ne!(
        added.person_request.details.id, first.person_request.details.id,
        "a new claim opens its own batch so the former holder cannot withdraw it"
    );
    Ok((first, added))
}

#[tokio::test]
async fn get_knowledge_names_approved_changes_writer_when_other_persons_was_declined() {
    with_postgres(async |fixture| assert_approved_writer(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_approved_writer(fixture).await.unwrap()).await;
}

async fn assert_approved_writer(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let lark = fixture.agent_named(&bob, "Lark").await;
    let created = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, new_entry("Guide")?).await
        })
        .await?;
    let key = direct_entry(created)?.entry.key;
    let contents = (
        summary_change(&key, "Alice's")?,
        summary_change(&key, "Bob's")?,
    );
    let (first, added) = two_agents_propose(fixture, &lark, contents).await?;
    let request = &first.person_request.details.id;
    decline(&fixture.state, &fixture.person, SPACE, request).await;
    decide(fixture, &fixture.person, &added.proposal_ids[0]).await?;
    let mut provenance = provenance_of(fixture, "Guide").await?;
    assert_eq!(
        (provenance["written_by"].take(), provenance["mark"].take()),
        (
            json!({
                "person": {"id": bob.person_id, "name": "bob"},
                "agent": {"id": lark.agent.as_ref().unwrap().id, "name": "Lark"},
            }),
            json!(null),
        )
    );
    Ok(())
}

pub(super) fn summary_change(key: &str, summary: &str) -> anyhow::Result<PersonRequestContent> {
    let target = KnowledgeTarget::new(None, Some(key.to_owned()))?;
    Ok(PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(target, 1)?,
        changes: KnowledgeChanges::new(
            None,
            DisplayNameChange::Keep,
            Some(summary.to_owned()),
            None,
            None,
        )?,
        rationale: Some("Improve the guide".to_owned()),
    })
}

/// A planned task returns to the pool when its claim lapses; a started one fails.
async fn planned_task(state: &LibraryState, agent: &Caller) -> anyhow::Result<CreatedTask> {
    let parent = new_task(state, agent, "Write the handbook").await;
    let title: TaskTitle = "Write the guides".to_owned().try_into()?;
    Ok(state
        .run_write(async |write| {
            plan_task(write, agent, SPACE, parent.task_id.expose(), title).await
        })
        .await?)
}

async fn claim(state: &LibraryState, agent: &Caller, task: &CreatedTask) -> anyhow::Result<()> {
    state
        .run_write(async |write| claim_task(write, agent, target(task)).await)
        .await?;
    Ok(())
}

async fn lapse_claims(state: &LibraryState, clock: &StepClock) -> anyhow::Result<()> {
    // Past the claim lease and the grace after it.
    clock.advance(41);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |write| change_lapsed_claims(write, after).await)
        .await?
    {
        after = Some(next);
    }
    Ok(())
}

#[tokio::test]
async fn change_knowledge_entry_tells_proposer_when_proposal_no_longer_applies() {
    with_postgres(async |fixture| assert_proposer_told_once(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_proposer_told_once(fixture).await.unwrap()).await;
}

async fn assert_proposer_told_once(fixture: &Fixture) -> anyhow::Result<()> {
    let (bob, key) = waiting_change(fixture).await?;
    change_summary(fixture, &fixture.person, &key, 1, "Landed first").await?;
    change_summary(fixture, &fixture.person, &key, 2, "Landed second").await?;
    let edited = |event: &Event| event.kind == "knowledge.edited";
    let events = wait_for_events(&fixture.database, 2, edited).await?;
    let told: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "knowledge.out_of_date")
        .map(|event| {
            let record = event.refs.record.as_ref();
            (
                event.recipients.clone(),
                record.and_then(|record| record.key.clone()),
            )
        })
        .collect();
    assert_eq!(told, [(vec![Uuid::parse_str(&bob.person_id)?], Some(key))]);
    Ok(())
}

#[tokio::test]
async fn remove_knowledge_entry_tells_writers_of_pending_changes_once_per_request() {
    with_postgres(async |fixture| assert_removal_notices(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_removal_notices(fixture).await.unwrap()).await;
}

async fn assert_removal_notices(fixture: &Fixture) -> anyhow::Result<()> {
    let (bob, key) = waiting_change(fixture).await?;
    let owner = &fixture.person;
    let KnowledgeWriteOutcome::Proposed(decided) =
        change_summary(fixture, &bob, &key, 1, "Decided").await?
    else {
        anyhow::bail!("expected a Contributor's proposed change");
    };
    let decided = &decided.person_request.details.id;
    decline(&fixture.state, owner, SPACE, decided).await;
    let task = fixture.task("Improve the guide").await;
    let changes = vec![
        summary_change(&key, "First")?,
        summary_change(&key, "Second")?,
    ];
    let batch = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(&task)),
                changes,
            )
            .await
        })
        .await?;
    let remover = person(fixture, "chris").await?;
    member(fixture, "chris", SpaceRole::Admin).await?;
    let removal = VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(key)?, 1)?;
    fixture
        .state
        .run_write(async |write| delete_knowledge_entry(write, &remover, SPACE, removal).await)
        .await?;

    let events = wait_for_events(&fixture.database, 1, |e| e.kind == "knowledge.removed").await?;
    let mut notices: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "knowledge.proposal_ended")
        .collect();
    notices.sort_by_key(|event| event.metadata.contains_key("agent"));
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0].recipients, [Uuid::parse_str(&bob.person_id)?]);
    assert_eq!(notices[1].recipients, [Uuid::parse_str(&owner.person_id)?]);
    assert_ne!(notices[0].metadata["proposal_request"], json!(decided));
    assert_eq!(
        notices[1].metadata["proposal_request"],
        json!(batch[0].person_request.details.id)
    );
    assert!(
        notices
            .iter()
            .all(|event| event.actor.as_ref().unwrap().person_id.to_string() == remover.person_id)
    );
    Ok(())
}

#[tokio::test]
async fn delete_knowledge_entry_keeps_web_channel_when_last_change_goes_stale() {
    with_postgres(async |fixture| assert_stale_close_channel(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_stale_close_channel(fixture).await.unwrap()).await;
}

async fn assert_stale_close_channel(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Improve both guides").await;
    let mut entries = Vec::new();
    for name in ["First guide", "Second guide"] {
        entries
            .push(create_entry(&fixture.state, &fixture.person, name, "Summary", "Content").await?);
    }
    let changes = entries
        .iter()
        .map(|entry| summary_change(&entry.key, "Revised summary"))
        .collect::<Result<Vec<_>, _>>()?;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(&task)),
                changes,
            )
            .await
        })
        .await?;
    let batch = &submitted[0].person_request.details;
    let first = batch
        .proposals
        .iter()
        .find(|child| child.target.id == entries[0].id)
        .unwrap();
    decide(fixture, &browser(&fixture.person), &first.id).await?;
    let entry = &entries[1];
    let removal = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone()))?,
        entry.version.unwrap(),
    )?;
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, removal).await
        })
        .await?;
    let closed = read_person_request(&fixture.state, &fixture.person, SPACE, &batch.id)
        .await?
        .details;
    assert_eq!(closed.status, PersonRequestStatus::Resolved);
    let stale = closed
        .proposals
        .iter()
        .find(|child| child.target.id == entry.id)
        .unwrap();
    assert_eq!(stale.status, PersonRequestStatus::Stale);
    assert_eq!(
        closed.resolution.unwrap().channel_code.as_deref(),
        Some("web")
    );
    Ok(())
}

#[tokio::test]
async fn change_knowledge_entry_tells_nobody_when_write_changes_nothing() {
    with_postgres(async |fixture| assert_nobody_told(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_nobody_told(fixture).await.unwrap()).await;
}

async fn assert_nobody_told(fixture: &Fixture) -> anyhow::Result<()> {
    let (bob, key) = waiting_change(fixture).await?;
    let target = KnowledgeTarget::new(None, Some(key))?;
    let target = VersionedKnowledgeTarget::new(target, 1)?;
    let removal = target.clone();
    fixture
        .state
        .run_write(async |write| delete_knowledge_entry(write, &bob, SPACE, removal).await)
        .await?;
    // Clearing a name that was never set changes nothing.
    let same = KnowledgeChanges::new(None, DisplayNameChange::Clear, None, None, None)?;
    fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(write, &fixture.person, SPACE, target, same).await
        })
        .await?;
    let edited = |event: &Event| event.kind == "knowledge.edited";
    let events = wait_for_events(&fixture.database, 1, edited).await?;
    assert!(
        events
            .iter()
            .all(|event| event.kind != "knowledge.out_of_date")
    );
    Ok(())
}

#[tokio::test]
async fn list_person_requests_matches_keyword_in_every_field_without_accents() {
    with_postgres(async |fixture| assert_accented_fields_match(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_accented_fields_match(fixture).await.unwrap()).await;
}

/// A change to each of five entries, each request with one accented word in one searched field.
async fn assert_accented_fields_match(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let path = KnowledgeChanges::new(
        Some("Jos\u{00E9}".to_owned()),
        DisplayNameChange::Keep,
        None,
        None,
        None,
    )?;
    propose_change(fixture, ("A-1", None), path).await?;
    let name = DisplayNameChange::Set("\u{00C9}".to_owned());
    let name = KnowledgeChanges::new(None, name, None, None, None)?;
    propose_change(fixture, ("A-2", None), name).await?;
    propose_change(
        fixture,
        ("A-3", None),
        summary_only("\u{0141}\u{00F3}d\u{017A}")?,
    )
    .await?;
    propose_change(fixture, ("Krak\u{00F3}w", None), content_only()?).await?;
    propose_change(fixture, ("A-5", Some("Z\u{00FC}rich")), content_only()?).await?;
    for (keyword, expected) in [
        ("jose", vec!["R-1"]),
        // "é" folds to "e", so it also finds José.
        ("\u{00E9}", vec!["R-1", "R-2"]),
        ("lodz", vec!["R-3"]),
        ("krakow", vec!["R-4"]),
        ("zurich", vec!["R-5"]),
    ] {
        assert_requests_found(fixture, keyword, &expected).await?;
    }
    Ok(())
}

#[tokio::test]
async fn list_person_requests_matches_keyword_characters_literally() {
    with_postgres(async |fixture| assert_request_characters(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_request_characters(fixture).await.unwrap()).await;
}

async fn assert_request_characters(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for (entry, summary) in [
        ("A-1", "Plan \u{4E2D}\u{6587}\u{62A5}\u{544A} a%_b\\"),
        ("A-2", "Memo \u{65E5}\u{672C}\u{8A9E}\u{30E1}\u{30E2} axxb/"),
        ("A-3", "Note \u{D55C}\u{AD6D}\u{C5B4}"),
    ] {
        propose_change(fixture, (entry, None), summary_only(summary)?).await?;
    }
    for (keyword, expected) in [
        ("\u{6587}", "R-1"),
        ("\u{6587}\u{62A5}", "R-1"),
        ("\u{672C}", "R-2"),
        ("\u{672C}\u{8A9E}", "R-2"),
        ("\u{AD6D}", "R-3"),
        ("\u{AD6D}\u{C5B4}", "R-3"),
        ("a%_b\\", "R-1"),
        ("%", "R-1"),
        ("_", "R-1"),
        ("\\", "R-1"),
    ] {
        assert_requests_found(fixture, keyword, &[expected]).await?;
    }
    // A zero-width space folds to nothing and a lone acute accent to a space.
    for keyword in ["\u{200B}", "\u{00B4}"] {
        assert_requests_found(fixture, keyword, &[]).await?;
    }
    Ok(())
}

#[tokio::test]
async fn list_person_requests_matches_keyword_in_revised_text_only() {
    with_postgres(async |fixture| assert_revised_text_matches(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_revised_text_matches(fixture).await.unwrap()).await;
}

async fn assert_revised_text_matches(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let changes = |name: &str, summary: &str| {
        let name = DisplayNameChange::Set(name.to_owned());
        KnowledgeChanges::new(None, name, Some(summary.to_owned()), None, None)
    };
    let first = changes("\u{00D6}land", "\u{00C5}ngstr\u{00F6}m")?;
    let submitted = propose_change(fixture, ("A-1", None), first).await?;
    let revision = PersonRequestRevision {
        proposal_id: submitted.proposal_ids[0].clone(),
        changes: Some(changes("\u{017B}ubr", "Dvo\u{0159}\u{00E1}k")?),
    };
    let request = &submitted.person_request.details.id;
    fixture
        .state
        .run_write(async |write| {
            revise_person_request(write, &fixture.person, SPACE, request, revision).await
        })
        .await?;
    for keyword in ["zubr", "dvorak"] {
        assert_requests_found(fixture, keyword, &["R-1"]).await?;
    }
    for keyword in ["oland", "angstrom"] {
        assert_requests_found(fixture, keyword, &[]).await?;
    }
    Ok(())
}

/// Creates an entry, then asks for `changes` to it.
async fn propose_change(
    fixture: &Fixture,
    (path, display_name): (&str, Option<&str>),
    changes: KnowledgeChanges,
) -> anyhow::Result<SubmittedPersonRequest> {
    let entry = NewKnowledgeEntry::new(
        path.to_owned(),
        display_name.map(str::to_owned),
        "Summary".to_owned(),
        "Content".to_owned(),
    )?;
    let created = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await?;
    let key = direct_entry(created)?.entry.key;
    let content = PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(key))?, 1)?,
        changes,
        rationale: None,
    };
    Ok(fixture
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_request(write, &fixture.person, source, content).await
        })
        .await?)
}

fn summary_only(summary: &str) -> Result<KnowledgeChanges, KnowledgeInputError> {
    let summary = Some(summary.to_owned());
    KnowledgeChanges::new(None, DisplayNameChange::Keep, summary, None, None)
}

fn content_only() -> Result<KnowledgeChanges, KnowledgeInputError> {
    let content = Some("Changed".to_owned());
    KnowledgeChanges::new(None, DisplayNameChange::Keep, None, content, None)
}

pub(super) async fn assert_requests_found(
    fixture: &Fixture,
    keyword: &str,
    expected: &[&str],
) -> anyhow::Result<()> {
    let listed = list_person_requests(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(None, Some(keyword.to_owned()))?,
    )
    .await?;
    let keys: BTreeSet<String> = listed
        .items
        .into_iter()
        .filter_map(|item| item.key)
        .collect();
    let expected: BTreeSet<String> = expected.iter().map(|key| (*key).to_owned()).collect();
    assert_eq!(keys, expected, "{keyword:?}");
    Ok(())
}

async fn assert_refuses_erased_tenant(fixture: &Fixture) {
    fixture.space().await;
    fixture
        .state
        .run_write(async |write| {
            delete_tenant(write, None, TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await
        .unwrap();
    let error = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        KnowledgeProposalFilters::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "not_found.generic");
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot toggle SQLite PRAGMA or drop a named Postgres CHECK constraint"
)]
async fn write_oversized_proposal_content(fixture: &Fixture, proposal_id: Uuid, content: String) {
    let update = Query::update()
        .table(Alias::new("space_knowledge_proposal"))
        .value(Alias::new("new_content"), Expr::val(content))
        .and_where(Expr::col(Alias::new("id")).eq(proposal_id))
        .to_owned();
    let backend = fixture.database.get_database_backend();
    if backend == DbBackend::Sqlite {
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "PRAGMA ignore_check_constraints = ON;",
            ))
            .await
            .unwrap();
        fixture.database.execute(&update).await.unwrap();
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "PRAGMA ignore_check_constraints = OFF;",
            ))
            .await
            .unwrap();
    } else {
        fixture
            .database
            .execute_raw(Statement::from_string(
                backend,
                "ALTER TABLE space_knowledge_proposal DROP CONSTRAINT space_knowledge_proposal_new_content_check;",
            ))
            .await
            .unwrap();
        fixture.database.execute(&update).await.unwrap();
    }
}

async fn assert_too_large_budgets(fixture: &Fixture) {
    fixture.space().await;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Large".to_owned(),
                        None,
                        "Summary".to_owned(),
                        "Initial".to_owned(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal_id = Uuid::parse_str(&submitted.proposal_ids[0]).unwrap();
    write_oversized_proposal_content(fixture, proposal_id, "a".repeat(100_001)).await;
    let page = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        KnowledgeProposalFilters::default(),
    )
    .await
    .unwrap();
    let review = serde_json::to_value(&page.page.items[0].proposals[0]).unwrap();
    assert_eq!(
        review["change"]["entry"]["body"],
        json!({"too_large": {"size": 100_001, "budget": 50_000}})
    );
    assert_eq!(
        review["change"]["difference"],
        json!({"too_large": {"size": 100_001, "budget": 100_000}})
    );
    assert_eq!(review["viewed"], false);
    assert_eq!(
        page.page.items[0].viewed_count.as_deref(),
        Some("0 of 1 viewed")
    );
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_erased_tenant_sqlite() {
    with_sqlite(async |fixture, _| assert_refuses_erased_tenant(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_erased_tenant_postgres() {
    with_postgres(async |fixture| assert_refuses_erased_tenant(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_enforces_too_large_budgets_sqlite() {
    with_sqlite(async |fixture, _| assert_too_large_budgets(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_enforces_too_large_budgets_postgres() {
    with_postgres(async |fixture| assert_too_large_budgets(fixture).await).await;
}

#[tokio::test]
async fn approved_proposal_publishes_under_the_title_the_person_saw_sqlite() {
    with_sqlite(async |fixture, _| assert_approved_proposal_title(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn approved_proposal_publishes_under_the_title_the_person_saw_postgres() {
    with_postgres(async |fixture| assert_approved_proposal_title(fixture).await.unwrap()).await;
}

async fn submit_vat_proposal(fixture: &Fixture) -> anyhow::Result<String> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let entry = NewKnowledgeEntry::new(
        "prices-include-vat".to_owned(),
        None,
        "Tax note".to_owned(),
        "# Prices include VAT\nAll prices include tax.".to_owned(),
    )?;
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &bob,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    Ok(submitted.proposal_ids[0].clone())
}

async fn assert_approved_proposal_title(fixture: &Fixture) -> anyhow::Result<()> {
    let proposal_id = submit_vat_proposal(fixture).await?;
    let listed = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        KnowledgeProposalFilters::default(),
    )
    .await?;
    let review = &listed.page.items[0].proposals[0];
    assert_eq!(review.title, "Prices include VAT");
    let DecisionBound::Proposal { hash, .. } = &review.decisions[0].bound else {
        return Err(anyhow::anyhow!("expected proposal hash bound"));
    };
    let request = read_person_request(&fixture.state, &fixture.person, SPACE, "R-1").await?;
    let proposal = &request.details.proposals[0];
    assert_eq!(proposal.proposed_title, "Prices include VAT");
    assert_eq!(proposal.new_name, None);
    let expected_payload = r##"{"body":"# Prices include VAT\nAll prices include tax.","name":"Prices include VAT","name_explicit":false,"path":"prices-include-vat","rule":false,"summary":"Tax note"}"##;
    assert_eq!(hash, &lorebay_types::sha256_hex(expected_payload));
    assert_eq!(&proposal.hash, hash);
    let approved = fixture
        .state
        .run_write(async |write| {
            lorebay_core::approve_person_request(
                write,
                &fixture.person,
                SPACE,
                &proposal_id,
                (hash.clone(), None),
            )
            .await
        })
        .await?;
    assert!(matches!(
        approved,
        lorebay_core::ApprovePersonRequestOutcome::Done { .. }
    ));
    let path_target = KnowledgeTarget::new(Some("prices-include-vat".to_owned()), None)?;
    let published =
        read_knowledge_entry(&fixture.state, &fixture.person, SPACE, path_target).await?;
    assert_eq!(published.name, "Prices include VAT");
    let filters = KnowledgeFilters::new(None, None)?;
    let entries = list_knowledge(&fixture.state, &fixture.person, SPACE, page(), filters).await?;
    assert_eq!(entries.items[0].name, "Prices include VAT");
    Ok(())
}

#[tokio::test]
async fn approve_knowledge_puts_edited_text_in_force_when_decider_edits() {
    with_postgres(async |fixture| {
        assert_edited_approval(fixture).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_edited_approval(fixture).await.unwrap();
    })
    .await;
}

async fn assert_edited_approval(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let submitted = proposal(fixture, &fixture.agent, "Guide").await?;
    let prop_id = &submitted.proposal_ids[0];
    let req_id = &submitted.person_request.details.id;
    let req = read_person_request(&fixture.state, &bob, SPACE, req_id).await?;
    let hash = req.details.proposals[0].hash.clone();
    let edit = ApprovalEdit::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Edited body".to_owned()),
    )?;
    let outcome = fixture
        .state
        .run_write(async |w| {
            approve_person_request_with_edit(
                w,
                &browser(&bob),
                SPACE,
                prop_id,
                (hash, None, Some(edit)),
            )
            .await
        })
        .await?;
    let ApprovePersonRequestOutcome::Done { applied, .. } = outcome else {
        return Err(anyhow::anyhow!("expected Done"));
    };
    let applied = applied.unwrap();
    assert!(applied.edited);
    assert_eq!(
        applied.edited_by.as_ref().map(|p| p.id.as_str()),
        Some(bob.person_id.as_str())
    );
    let entry = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(Some("Guide".to_owned()), None)?,
    )
    .await?;
    assert_eq!(entry.content.as_deref(), Some("Edited body"));
    let prov = entry.provenance.unwrap();
    assert_eq!(prov.written_by.unwrap().person.id, fixture.person.person_id);
    assert_eq!(prov.approved_by.unwrap().id, bob.person_id);
    assert_eq!(prov.edited_by.unwrap().id, bob.person_id);
    let events = wait_for_events(&fixture.database, 1, |e| e.kind == "knowledge.approved").await?;
    let approved_event = events
        .iter()
        .find(|e| e.kind == "knowledge.approved")
        .unwrap();
    assert_eq!(approved_event.metadata["edited"], json!(true));
    Ok(())
}

#[tokio::test]
async fn approve_knowledge_refuses_edit_when_agent_relays() {
    with_postgres(async |fixture| {
        assert_agent_edit_refused(fixture).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_agent_edit_refused(fixture).await.unwrap();
    })
    .await;
}

async fn assert_agent_edit_refused(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let submitted = proposal(fixture, &fixture.agent, "Guide").await?;
    let prop_id = &submitted.proposal_ids[0];
    let req_id = &submitted.person_request.details.id;
    let req = read_person_request(&fixture.state, &bob, SPACE, req_id).await?;
    let hash = req.details.proposals[0].hash.clone();
    let edit = ApprovalEdit::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Agent edit".to_owned()),
    )?;
    let error = fixture
        .state
        .run_write(async |w| {
            approve_person_request_with_edit(
                w,
                &fixture.agent,
                SPACE,
                prop_id,
                (hash, Some("Approve".to_owned()), Some(edit)),
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Caller(CallerError::PersonRequired)
    ));
    Ok(())
}

#[tokio::test]
async fn approve_knowledge_refuses_edit_when_proposal_is_outdated() {
    with_postgres(async |fixture| {
        assert_outdated_edit_refused(fixture).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_outdated_edit_refused(fixture).await.unwrap();
    })
    .await;
}

async fn submit_change_proposal(
    state: &LibraryState,
    caller: &Caller,
    path: &str,
    content: &str,
    (rule, rationale): (Option<bool>, &str),
) -> anyhow::Result<SubmittedPersonRequest> {
    Ok(state
        .run_write(async |w| {
            submit_person_request(
                w,
                caller,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::new(Some(path.to_owned()), None).unwrap(),
                        1,
                    )
                    .unwrap(),
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        None,
                        Some(content.to_owned()),
                        rule,
                    )
                    .unwrap(),
                    rationale: Some(rationale.to_owned()),
                },
            )
            .await
        })
        .await?)
}

async fn assert_outdated_edit_refused(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let entry = create_entry(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Original",
    )
    .await?;
    let submitted = submit_change_proposal(
        &fixture.state,
        &fixture.agent,
        &entry.path,
        "Proposed update",
        (None, "Update guide"),
    )
    .await?;
    let prop_id = &submitted.proposal_ids[0];
    let req_id = &submitted.person_request.details.id;
    let req = read_person_request(&fixture.state, &bob, SPACE, req_id).await?;
    let hash = req.details.proposals[0].hash.clone();
    advance_entry_body(
        &fixture.state,
        &fixture.person,
        &entry.path,
        "Newer version",
    )
    .await?;
    let edit = ApprovalEdit::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Stale edit".to_owned()),
    )?;
    let error = fixture
        .state
        .run_write(async |w| {
            approve_person_request_with_edit(
                w,
                &browser(&bob),
                SPACE,
                prop_id,
                (hash, None, Some(edit)),
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(error, PersonRequestError::Outdated { .. }));
    Ok(())
}

async fn advance_entry_body(
    state: &LibraryState,
    caller: &Caller,
    path: &str,
    content: &str,
) -> anyhow::Result<()> {
    state
        .run_write(async |w| {
            change_knowledge_entry(
                w,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::new(Some(path.to_owned()), None).unwrap(),
                    1,
                )
                .unwrap(),
                KnowledgeChanges::new(
                    None,
                    DisplayNameChange::Keep,
                    None,
                    Some(content.to_owned()),
                    None,
                )
                .unwrap(),
            )
            .await
        })
        .await?;
    Ok(())
}

#[tokio::test]
async fn held_edit_is_gone_when_its_holder_loses_admin() {
    with_postgres(async |fixture| {
        assert_held_edit_cleared_on_demotion(fixture).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_held_edit_cleared_on_demotion(fixture).await.unwrap();
    })
    .await;
}

async fn assert_held_edit_cleared_on_demotion(fixture: &Fixture) -> anyhow::Result<()> {
    let mut gates = Gates::default();
    gates.decision_pages.step_up = true;
    let state = fixture.state_with(gates);
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Admin).await?;
    let rule = create_entry(
        &state,
        &fixture.person,
        "RuleGuide",
        "Summary",
        "Original rule",
    )
    .await?;
    let submitted = submit_change_proposal(
        &state,
        &fixture.agent,
        &rule.path,
        "Proposed rule",
        (Some(true), "Promote to rule"),
    )
    .await?;
    let prop_id = &submitted.proposal_ids[0];
    let req_id = &submitted.person_request.details.id;
    let proposed_hash = hold_rule_edit(&state, &bob, req_id, prop_id, "Bob held rule").await?;
    change_space_member_role(
        &state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    change_space_member_role(&state, &fixture.person, SPACE, "bob", SpaceRole::Admin).await?;
    let after = read_person_request(&state, &bob, SPACE, req_id).await?;
    assert_eq!(
        after.details.proposals[0].edited,
        ProposalEditState::Unchanged
    );
    assert_eq!(after.details.proposals[0].hash, proposed_hash);
    Ok(())
}

async fn hold_rule_edit(
    state: &LibraryState,
    editor: &Caller,
    req_id: &str,
    prop_id: &str,
    content: &str,
) -> anyhow::Result<String> {
    let before = read_person_request(state, editor, SPACE, req_id).await?;
    let proposed_hash = before.details.proposals[0].hash.clone();
    let edit = ApprovalEdit::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some(content.to_owned()),
    )?;
    let outcome = state
        .run_write(async |w| {
            approve_person_request_with_edit(
                w,
                &browser(editor),
                SPACE,
                prop_id,
                (proposed_hash.clone(), None, Some(edit)),
            )
            .await
        })
        .await?;
    assert!(matches!(outcome, ApprovePersonRequestOutcome::Waiting(_)));
    let held = read_person_request(state, editor, SPACE, req_id).await?;
    assert_eq!(held.details.proposals[0].edited, ProposalEditState::Edited);
    Ok(proposed_hash)
}
