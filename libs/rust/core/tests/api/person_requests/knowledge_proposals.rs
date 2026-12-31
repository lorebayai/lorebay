use lorebay_core::{
    ApprovalEdit, ApprovePersonRequestOutcome, Caller, CallerError, CreatedTask, DecisionBound,
    DisplayNameChange, KnowledgeChanges, KnowledgeEntryState, KnowledgeFilters, KnowledgeFlagCode,
    KnowledgeProposalFilters, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState,
    NewKnowledgeEntry, PageOptions, PersonRequestContent, PersonRequestError, PersonRequestFilters,
    PersonRequestRevision, PersonRequestSource, PersonRequestStatus, ProposalEditState, SpaceRole,
    SubmittedPersonRequest, TenantKind, VersionedKnowledgeTarget, approve_person_request_with_edit,
    change_knowledge_entry, create_knowledge_entry, delete_knowledge_entry, delete_tenant,
    list_arrivals, list_knowledge, list_knowledge_proposals, list_person_requests,
    list_waiting_requests, read_knowledge_entry, read_knowledge_health, read_person_request,
    record_proposal_views_if_needed, revise_person_request, submit_person_request,
    submit_person_requests, view_knowledge,
};
use lorebay_http::PageSizes;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbBackend, ExprTrait, Statement};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use uuid::Uuid;

use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{
    Fixture, Gates, SPACE, TENANT_ID, browser, change_space_member_role, page, target,
    wait_for_events, with_postgres, with_sqlite,
};
use super::super::knowledge::create as create_entry;
use super::relays::decline;
use super::writes::{direct_entry, member, new_entry, person, proposal};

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
    list_arrivals(&fixture.state, &fixture.agent, None).await?;
    let remover = person(fixture, "chris").await?;
    member(fixture, "chris", SpaceRole::Admin).await?;
    let removal = VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(key.clone())?, 1)?;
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
    assert_removed_request_reason(fixture, &batch[0].person_request.details.id, &key).await?;
    assert_removal_arrival(fixture, &batch[0].person_request.details.id, &key, true).await?;
    assert_sponsor_removal_arrival(fixture, &task).await?;
    Ok(())
}

async fn assert_removal_arrival(
    fixture: &Fixture,
    request_id: &str,
    entry_key: &str,
    multi_proposal: bool,
) -> anyhow::Result<()> {
    let items = list_arrivals(&fixture.state, &fixture.agent, None)
        .await?
        .items;
    let arrival = items
        .iter()
        .find(|item| item.kind == "answer" && item.request_id.as_deref() == Some(request_id))
        .ok_or_else(|| anyhow::anyhow!("expected stale-removal arrival for proposing agent"))?;
    let words = arrival.words.as_deref().unwrap_or_default();
    assert!(words.contains(entry_key), "{words}");
    assert!(words.contains("removed"), "{words}");
    assert_eq!(
        words.starts_with("Proposal for entry "),
        multi_proposal,
        "{words}"
    );
    Ok(())
}

async fn assert_sponsor_removal_arrival(
    fixture: &Fixture,
    task: &CreatedTask,
) -> anyhow::Result<()> {
    let first = create_entry(&fixture.state, &fixture.person, "Keep", "S", "Body").await?;
    let second = create_entry(&fixture.state, &fixture.person, "Drop", "S", "Body").await?;
    let batch = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(task)),
                vec![
                    summary_change(&first.key, "Keep edit")?,
                    summary_change(&second.key, "Drop edit")?,
                ],
            )
            .await
        })
        .await?;
    let removal =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(second.key.clone())?, 1)?;
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, removal).await
        })
        .await?;
    assert_removal_arrival(
        fixture,
        &batch[0].person_request.details.id,
        &second.key,
        true,
    )
    .await?;
    assert_both_stale_arrivals(fixture, &batch[0].person_request.details.id, &first.key).await
}

async fn assert_both_stale_arrivals(
    fixture: &Fixture,
    request_id: &str,
    keep_key: &str,
) -> anyhow::Result<()> {
    let removal =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(keep_key.to_owned())?, 1)?;
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, removal).await
        })
        .await?;
    let items = list_arrivals(&fixture.state, &fixture.agent, None)
        .await?
        .items;
    let arrivals: Vec<_> = items
        .iter()
        .filter(|item| item.kind == "answer" && item.request_id.as_deref() == Some(request_id))
        .collect();
    assert_eq!(arrivals.len(), 2);
    for arrival in arrivals {
        assert!(
            arrival
                .words
                .as_deref()
                .unwrap_or_default()
                .starts_with("Proposal for entry "),
            "{:?}",
            arrival.words
        );
    }
    let closed = read_person_request(&fixture.state, &fixture.person, SPACE, request_id).await?;
    assert_eq!(closed.details.status, PersonRequestStatus::Stale);
    Ok(())
}

async fn assert_removed_request_reason(
    fixture: &Fixture,
    request_id: &str,
    entry_key: &str,
) -> anyhow::Result<()> {
    let stale = read_person_request(&fixture.state, &fixture.person, SPACE, request_id).await?;
    assert_eq!(stale.details.status, PersonRequestStatus::Stale);
    assert_eq!(
        stale.details.reason_code.as_deref(),
        Some("request_stale.entry_removed")
    );
    assert_eq!(
        stale.details.reason.as_deref(),
        Some(format!("{entry_key} was removed").as_str())
    );
    Ok(())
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

async fn assert_oversized_proposal_read_whole(fixture: &Fixture) {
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
    let oversized = "a".repeat(100_001);
    write_oversized_proposal_content(fixture, proposal_id, oversized.clone()).await;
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
    assert_eq!(review["change"]["entry"]["body"], oversized);
    let diff = review["change"]["difference"].as_array().unwrap();
    assert!(
        diff.last()
            .and_then(|line| line.as_str())
            .is_some_and(|line| line.contains(&oversized)),
        "expected whole oversized diff line"
    );
    assert_eq!(review["viewed"], false);
    assert_eq!(
        page.page.items[0].viewed_count.as_deref(),
        Some("0 of 1 viewed")
    );
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_erased_tenant() {
    with_sqlite(async |fixture, _| assert_refuses_erased_tenant(fixture).await).await;
    with_postgres(async |fixture| assert_refuses_erased_tenant(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_proposals_reads_oversized_proposal_whole() {
    with_sqlite(async |fixture, _| assert_oversized_proposal_read_whole(fixture).await).await;
    with_postgres(async |fixture| assert_oversized_proposal_read_whole(fixture).await).await;
}

#[tokio::test]
async fn approved_proposal_publishes_under_the_title_the_person_saw() {
    with_sqlite(async |fixture, _| assert_approved_proposal_title(fixture).await.unwrap()).await;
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
async fn redone_proposal_replaces_outdated_one_and_hides_dead_waiting_flag() {
    with_postgres(async |fixture| assert_redone_replaces_outdated(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_redone_replaces_outdated(fixture).await.unwrap()).await;
}

async fn assert_redone_replaces_outdated(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let viewer = person(fixture, "viewer").await?;
    member(fixture, "viewer", SpaceRole::Viewer).await?;
    let entry = create_entry(&fixture.state, &fixture.person, "Guide", "Original", "Body").await?;
    let task = fixture.task("Update guide").await;
    let first = submit_task_summary(fixture, &task, (&entry.key, 1), "Agent first").await?;
    let request_id = first.person_request.details.id;
    let first_proposal_id = first.proposal_ids[0].clone();
    edit_entry_summary(fixture, &entry.key, 1, "Person edit").await?;
    assert!(!has_change_waiting(fixture, &entry.key).await?);
    assert_outdated_in_health_and_proposals(fixture, &viewer, false).await?;

    let second = submit_task_summary(fixture, &task, (&entry.key, 2), "Agent redo").await?;
    assert_eq!(second.person_request.details.id, request_id);
    assert_eq!(second.proposal_ids, [first_proposal_id]);
    let proposals = &second.person_request.details.proposals;
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].revision, 2);
    assert_eq!(proposals[0].new_summary.as_deref(), Some("Agent redo"));
    assert_eq!(proposals[0].outdated, Some(false));
    assert!(has_change_waiting(fixture, &entry.key).await?);
    assert_outdated_in_health_and_proposals(fixture, &viewer, true).await?;
    Ok(())
}

async fn assert_outdated_in_health_and_proposals(
    fixture: &Fixture,
    viewer: &Caller,
    approvable: bool,
) -> anyhow::Result<()> {
    let expected = u64::from(approvable);
    let waiting = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        page(),
        lorebay_core::WaitingRequestFilters::default(),
        None,
    )
    .await?;
    assert_eq!(waiting.items.len(), usize::from(approvable));
    let health = read_knowledge_health(
        &fixture.state,
        &fixture.person,
        SPACE,
        lorebay_core::KnowledgeHealthFilters::default(),
        page(),
    )
    .await?;
    assert_eq!(health.counts.change_waiting, expected);
    assert_eq!(health.waits.total, expected);
    let listed = list_knowledge_proposals(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        KnowledgeProposalFilters::default(),
    )
    .await?;
    assert_eq!(listed.waits.total, expected);
    let review = &listed.page.items[0].proposals[0];
    assert_eq!(review.out_of_date, !approvable);
    assert_eq!(
        review
            .decisions
            .iter()
            .any(|decision| decision.operation == "approve_knowledge"),
        approvable
    );
    let viewer_listed = list_knowledge_proposals(
        &fixture.state,
        viewer,
        SPACE,
        page(),
        KnowledgeProposalFilters::default(),
    )
    .await?;
    assert_eq!(viewer_listed.other_people, expected);
    Ok(())
}

async fn submit_task_summary(
    fixture: &Fixture,
    task: &CreatedTask,
    (key, version): (&str, i64),
    summary: &str,
) -> anyhow::Result<SubmittedPersonRequest> {
    let mut submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(task)),
                vec![PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::from_reference(key.to_owned())?,
                        version,
                    )?,
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some(summary.into()),
                        None,
                        None,
                    )?,
                    rationale: Some(summary.into()),
                }],
            )
            .await
        })
        .await?;
    Ok(submitted.remove(0))
}

async fn edit_entry_summary(
    fixture: &Fixture,
    key: &str,
    version: i64,
    summary: &str,
) -> anyhow::Result<()> {
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some(summary.into()),
        None,
        None,
    )?;
    let edit_target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(key.to_owned())?, version)?;
    fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(write, &fixture.person, SPACE, edit_target, changes).await
        })
        .await?;
    Ok(())
}

async fn has_change_waiting(fixture: &Fixture, key: &str) -> anyhow::Result<bool> {
    let entry = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::from_reference(key.to_owned())?,
    )
    .await?;
    Ok(entry
        .flags
        .unwrap_or_default()
        .iter()
        .any(|flag| flag.flag == KnowledgeFlagCode::ChangeWaiting))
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
    assert_approval_edit_refuses_long_body(fixture, &bob, (prop_id, &hash)).await?;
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

#[tokio::test]
async fn summary_with_diff_marks_keeps_its_review_row() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let entry = create_entry(&fixture.state, &fixture.person, "Guide", "Summary", "Body")
            .await
            .unwrap();
        fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.agent,
                    PersonRequestSource::Space(SPACE),
                    summary_change(&entry.key, "Use {+x+} syntax").unwrap(),
                )
                .await
            })
            .await
            .unwrap();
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
        assert_eq!(review["change"]["text_changed"], false);
        assert_eq!(
            review["change"]["difference"],
            serde_json::json!([r"Summary: Use \{+x\+} syntax"])
        );
    })
    .await;
}

async fn assert_approval_edit_refuses_long_body(
    fixture: &Fixture,
    bob: &Caller,
    (proposal_id, hash): (&str, &str),
) -> anyhow::Result<()> {
    let state = fixture.state_with(Gates {
        texts: Some(lorebay_core::TextSettings {
            knowledge_entry: 20,
            ..Default::default()
        }),
        ..Default::default()
    });
    let edit = ApprovalEdit::new(None, DisplayNameChange::Keep, None, Some("x".repeat(21)))?;
    let error = state
        .run_write(async |write| {
            approve_person_request_with_edit(
                write,
                &browser(bob),
                SPACE,
                proposal_id,
                (hash.to_owned(), None, Some(edit)),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.invalid_body");
    let message = error.to_string();
    assert!(
        message.contains("21") && message.contains("20"),
        "{message}"
    );
    Ok(())
}

#[tokio::test]
async fn record_proposal_views_skips_stale_hash_when_revised() {
    with_postgres(async |fixture| {
        assert_record_views_skips_stale_hash(fixture).await.unwrap();
    })
    .await;
    with_sqlite(async |fixture, _| {
        assert_record_views_skips_stale_hash(fixture).await.unwrap();
    })
    .await;
}

async fn assert_record_views_skips_stale_hash(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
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
        "Revision one",
        (None, "First"),
    )
    .await?;
    let req_id = &submitted.person_request.details.id;
    let prop_id = &submitted.proposal_ids[0];
    let mut stale_read =
        read_person_request(&fixture.state, &fixture.person, SPACE, req_id).await?;
    fixture
        .state
        .run_write(async |write| {
            revise_person_request(
                write,
                &fixture.agent,
                SPACE,
                req_id,
                PersonRequestRevision {
                    goal: None,
                    proposal_id: prop_id.clone(),
                    changes: Some(KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        None,
                        Some("Revision two".to_owned()),
                        None,
                    )?),
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let latest_read = read_person_request(&fixture.state, &fixture.person, SPACE, req_id).await?;
    let latest_hash = latest_read.details.proposals[0].hash.clone();
    fixture
        .state
        .run_write(async |write| {
            view_knowledge(write, &fixture.person, SPACE, prop_id, latest_hash).await
        })
        .await?;

    record_proposal_views_if_needed(&fixture.state, &fixture.person, &mut stale_read).await?;

    assert_eq!(stale_read.details.proposals[0].viewed, Some(false));
    let current = read_person_request(&fixture.state, &fixture.person, SPACE, req_id).await?;
    assert_eq!(current.details.proposals[0].viewed, Some(true));
    Ok(())
}
