use std::sync::Arc;

use chrono::{Duration, Utc};
use lorebay_core::{
    Caller, DisplayNameChange, KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeFlagCode,
    KnowledgeHealth, KnowledgeHealthFilters, KnowledgeMarkOutcome, KnowledgeMarkTarget,
    KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry, SpaceRole,
    VersionedKnowledgeTarget, change_knowledge_entry, create_knowledge_entry,
    delete_knowledge_entry, mark_knowledge_up_to_date, read_knowledge_entry, read_knowledge_health,
    read_knowledge_mark_run, set_knowledge_review_date,
};

use super::declined_duplicates::RefuseReadTarget;
use super::helpers::{Fixture, Gates, SPACE, page, with_postgres, with_sqlite};
use super::person_requests::relays::decline;
use super::person_requests::writes::{member, person};

async fn seed_entry(
    state: &LibraryState,
    caller: &Caller,
    path: &str,
    content: &str,
) -> KnowledgeEntry {
    let input = NewKnowledgeEntry::new(
        path.to_owned(),
        None,
        "Summary".to_owned(),
        content.to_owned(),
    )
    .unwrap();
    let outcome = state
        .run_write(async |write| create_knowledge_entry(write, caller, SPACE, input).await)
        .await
        .unwrap();
    match outcome {
        KnowledgeWriteOutcome::Direct(written) => written.entry,
        KnowledgeWriteOutcome::Proposed(_) => panic!("expected direct create"),
    }
}

async fn edit_entry(
    state: &LibraryState,
    caller: &Caller,
    entry: &KnowledgeEntry,
    content: &str,
) -> KnowledgeEntry {
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
        entry.version.unwrap(),
    )
    .unwrap();
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some(content.to_owned()),
        None,
    )
    .unwrap();
    let outcome = state
        .run_write(async |write| {
            change_knowledge_entry(write, caller, SPACE, target, changes).await
        })
        .await
        .unwrap();
    match outcome {
        KnowledgeWriteOutcome::Direct(written) => written.entry,
        KnowledgeWriteOutcome::Proposed(_) => panic!("expected direct edit"),
    }
}

async fn health(
    state: &LibraryState,
    caller: &Caller,
    filters: KnowledgeHealthFilters,
) -> KnowledgeHealth {
    read_knowledge_health(state, caller, SPACE, filters, page())
        .await
        .unwrap()
}

fn has_flag(entry_flags: &[lorebay_core::KnowledgeFlag], code: KnowledgeFlagCode) -> bool {
    entry_flags.iter().any(|flag| flag.flag == code)
}

#[tokio::test]
async fn change_waiting_flag_raises_and_clears_on_decline() {
    with_sqlite(async |fixture, _| assert_change_waiting(fixture).await).await;
    with_postgres(assert_change_waiting).await;
}

async fn assert_change_waiting(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let entry = seed_entry(&fixture.state, &fixture.person, "guide", "Initial").await;
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
        1,
    )
    .unwrap();
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Updated".to_owned()),
        None,
    )
    .unwrap();
    let proposed = fixture
        .state
        .run_write(async |write| change_knowledge_entry(write, &bob, SPACE, target, changes).await)
        .await
        .unwrap();
    let KnowledgeWriteOutcome::Proposed(submitted) = proposed else {
        panic!("expected proposal");
    };
    let request_id = submitted.person_request.details.id;
    let before = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(before.counts.change_waiting, 1);
    assert_eq!(before.waits.total, 1);
    let read = read_knowledge_entry(
        &fixture.state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
    )
    .await
    .unwrap();
    assert!(has_flag(
        read.flags.as_deref().unwrap(),
        KnowledgeFlagCode::ChangeWaiting
    ));
    decline(&fixture.state, &fixture.person, SPACE, &request_id).await;
    let after = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(after.counts.change_waiting, 0);
    assert_eq!(after.waits.total, 0);
}

#[tokio::test]
async fn broken_link_flag_counts_and_updates_with_edits_and_removals() {
    with_sqlite(async |fixture, _| assert_broken_link(fixture).await).await;
    with_postgres(assert_broken_link).await;
}

async fn assert_broken_link(fixture: &Fixture) {
    fixture.space().await;
    let target = seed_entry(&fixture.state, &fixture.person, "pricing/base", "Base").await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "overview",
        "See [a](entry:missing/one) and [b](entry:missing/two).",
    )
    .await;
    let first = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(first.counts.broken_link, 1);
    let item = first
        .page
        .items
        .iter()
        .find(|item| item.id == source.id)
        .unwrap();
    assert_eq!(item.flags[0].flag, KnowledgeFlagCode::BrokenLink);
    assert_eq!(item.flags[0].count, Some(2));
    let fixed = edit_entry(
        &fixture.state,
        &fixture.person,
        &source,
        &format!("See [base](entry:{}).", target.id),
    )
    .await;
    let second = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(second.counts.broken_link, 0);
    let delete_target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(target.id.clone())).unwrap(),
        target.version.unwrap(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, delete_target).await
        })
        .await
        .unwrap();
    let third = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(third.counts.broken_link, 1);
    assert_eq!(fixed.version, Some(2));
}

#[tokio::test]
async fn orphaned_flag_clears_for_entry_short_and_page_links() {
    with_sqlite(async |fixture, _| assert_orphaned(fixture).await).await;
    with_postgres(assert_orphaned).await;
}

async fn assert_orphaned(fixture: &Fixture) {
    fixture.space().await;
    let child_id = seed_entry(&fixture.state, &fixture.person, "pricing/by-id", "A").await;
    let child_short = seed_entry(&fixture.state, &fixture.person, "pricing/by-short", "B").await;
    let child_page = seed_entry(&fixture.state, &fixture.person, "pricing/by-page", "C").await;
    let child_orphan = seed_entry(&fixture.state, &fixture.person, "pricing/alone", "D").await;
    let top = seed_entry(&fixture.state, &fixture.person, "top", "Top").await;
    let short_url = child_short.short_link.clone().unwrap();
    let page_url = format!(
        "{}/{}/{}/knowledge/{}",
        fixture.state.settings().web_base.trim_end_matches('/'),
        fixture.person.tenant_id,
        SPACE,
        child_page.path
    );
    seed_entry(
        &fixture.state,
        &fixture.person,
        "index",
        &format!(
            "[id](entry:{}) [short]({}) [page]({})",
            child_id.id, short_url, page_url
        ),
    )
    .await;
    let result = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(result.counts.orphaned, Some(1));
    let orphaned_ids: Vec<&str> = result
        .page
        .items
        .iter()
        .filter(|item| has_flag(&item.flags, KnowledgeFlagCode::Orphaned))
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(orphaned_ids, vec![child_orphan.id.as_str()]);
    assert!(
        !result
            .page
            .items
            .iter()
            .find(|item| item.id == top.id)
            .is_some_and(|item| has_flag(&item.flags, KnowledgeFlagCode::Orphaned))
    );
}

#[tokio::test]
async fn viewer_and_host_policy_hide_drift_and_inaccessible_activity() {
    with_sqlite(async |fixture, _| assert_visibility(fixture).await).await;
    with_postgres(assert_visibility).await;
}

async fn assert_visibility(fixture: &Fixture) {
    fixture.space().await;
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let child = seed_entry(&fixture.state, &fixture.person, "pricing/nested", "Child").await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "index",
        &format!("See [c](entry:{}).", child.id),
    )
    .await;
    let viewer_health = health(&fixture.state, &viewer, KnowledgeHealthFilters::default()).await;
    assert_eq!(viewer_health.counts.changed_since_marked_up_to_date, None);
    assert_eq!(viewer_health.counts.orphaned, None);
    assert_eq!(viewer_health.flagged, 0);
    let viewer_orphaned = health(
        &fixture.state,
        &viewer,
        KnowledgeHealthFilters::new(Some("orphaned".to_owned()), None).unwrap(),
    )
    .await;
    assert!(viewer_orphaned.page.items.is_empty());
    let denied_source = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: source.id.clone(),
            agent_only: false,
        })),
        ..Gates::default()
    });
    let after_source_hidden = health(
        &denied_source,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(after_source_hidden.entries, 1);
    assert_eq!(after_source_hidden.counts.orphaned, Some(1));
    let denied_target = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: child.id.clone(),
            agent_only: false,
        })),
        ..Gates::default()
    });
    let after_target_hidden = health(
        &denied_target,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(after_target_hidden.entries, 1);
    assert_eq!(after_target_hidden.counts.broken_link, 1);
}

#[tokio::test]
async fn health_refuses_agent_and_invalid_filters() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let refused = read_knowledge_health(
            &fixture.state,
            &fixture.agent,
            SPACE,
            KnowledgeHealthFilters::default(),
            page(),
        )
        .await;
        assert!(matches!(refused, Err(KnowledgeError::Caller(_))));
        assert!(matches!(
            KnowledgeHealthFilters::new(Some("nope".to_owned()), None),
            Err(KnowledgeError::InvalidHealthFlag)
        ));
        assert!(matches!(
            KnowledgeHealthFilters::new(None, Some("bad/../path".to_owned())),
            Err(KnowledgeError::InvalidHealthFolder)
        ));
    })
    .await;
}

#[tokio::test]
async fn review_date_passed_raises_clears_and_re_raises_on_reassign() {
    with_sqlite(async |fixture, _| assert_review_date(fixture).await).await;
    with_postgres(assert_review_date).await;
}

async fn assert_review_date(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let yesterday = (Utc::now() - Duration::days(1)).date_naive();
    let today = Utc::now().date_naive();
    let first = seed_entry(&fixture.state, &fixture.person, "shipping", "Rules").await;
    let second = seed_entry(&fixture.state, &fixture.person, "returns", "Rules").await;
    let contributor_refused = fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                &bob,
                SPACE,
                KnowledgeTarget::new(None, Some(first.id.clone())).unwrap(),
                Some(yesterday),
            )
            .await
        })
        .await;
    assert!(matches!(
        contributor_refused,
        Err(KnowledgeError::Access(_))
    ));
    fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                &fixture.person,
                SPACE,
                KnowledgeTarget::new(None, Some(first.id.clone())).unwrap(),
                Some(yesterday),
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                &fixture.person,
                SPACE,
                KnowledgeTarget::new(None, Some(second.id.clone())).unwrap(),
                Some(today),
            )
            .await
        })
        .await
        .unwrap();
    let raised = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(raised.counts.review_date_passed, 1);
    let marked = fixture
        .state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                &fixture.person,
                SPACE,
                vec![KnowledgeMarkTarget {
                    target: KnowledgeTarget::new(None, Some(first.id.clone())).unwrap(),
                    version: 1,
                }],
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        marked.entries[0].cleared,
        vec![KnowledgeFlagCode::ReviewDatePassed]
    );
    let cleared = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(cleared.counts.review_date_passed, 0);
    // Clearing and reassigning the same overdue date must raise the flag again immediately.
    fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                &fixture.person,
                SPACE,
                KnowledgeTarget::new(None, Some(first.id.clone())).unwrap(),
                None,
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                &fixture.person,
                SPACE,
                KnowledgeTarget::new(None, Some(first.id.clone())).unwrap(),
                Some(yesterday),
            )
            .await
        })
        .await
        .unwrap();
    let re_raised = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(re_raised.counts.review_date_passed, 1);
    edit_entry(&fixture.state, &fixture.person, &first, "Changed").await;
    let after_edit = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(after_edit.counts.review_date_passed, 0);
}

#[tokio::test]
async fn mark_up_to_date_enforces_party_rules_and_partly_done_replay() {
    with_sqlite(async |fixture, _| assert_mark_rules(fixture).await).await;
    with_postgres(assert_mark_rules).await;
}

async fn assert_mark_rules(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let entry = seed_entry(&fixture.state, &fixture.person, "guide", "Initial").await;
    let viewer_refused = fixture
        .state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                &viewer,
                SPACE,
                vec![KnowledgeMarkTarget {
                    target: KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
                    version: 1,
                }],
            )
            .await
        })
        .await;
    assert!(matches!(viewer_refused, Err(KnowledgeError::Access(_))));
    let agent_refused = fixture
        .state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                &fixture.agent,
                SPACE,
                vec![KnowledgeMarkTarget {
                    target: KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
                    version: 1,
                }],
            )
            .await
        })
        .await;
    assert!(matches!(agent_refused, Err(KnowledgeError::Caller(_))));
    // Owner's own mark records own_party and does not clear changed_since_marked_up_to_date.
    let own = fixture
        .state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                &fixture.person,
                SPACE,
                vec![KnowledgeMarkTarget {
                    target: KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
                    version: 1,
                }],
            )
            .await
        })
        .await
        .unwrap();
    assert!(own.entries[0].cleared.is_empty());
    assert_eq!(
        health(
            &fixture.state,
            &fixture.person,
            KnowledgeHealthFilters::default(),
        )
        .await
        .counts
        .changed_since_marked_up_to_date,
        Some(1)
    );
    // Missing first entry still marks the second entry and replays the exact refusal.
    let missing_id = uuid::Uuid::now_v7().to_string();
    let batch = fixture
        .state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                &bob,
                SPACE,
                vec![
                    KnowledgeMarkTarget {
                        target: KnowledgeTarget::new(None, Some(missing_id)).unwrap(),
                        version: 1,
                    },
                    KnowledgeMarkTarget {
                        target: KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
                        version: 1,
                    },
                ],
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(batch.outcome, KnowledgeMarkOutcome::PartlyDone);
    assert_eq!(batch.entries.len(), 1);
    assert_eq!(
        batch.entries[0].cleared,
        vec![KnowledgeFlagCode::ChangedSinceMarkedUpToDate]
    );
    assert_eq!(batch.refused.len(), 1);
    assert_eq!(batch.refused[0].index, 0);
    let replay = read_knowledge_mark_run(&fixture.state, &bob, SPACE, batch.run_id)
        .await
        .unwrap();
    assert_eq!(replay.outcome, KnowledgeMarkOutcome::PartlyDone);
    assert_eq!(replay.entries[0].cleared, batch.entries[0].cleared);
    assert_eq!(replay.refused[0].code, batch.refused[0].code);
    assert_eq!(
        health(
            &fixture.state,
            &fixture.person,
            KnowledgeHealthFilters::default(),
        )
        .await
        .counts
        .changed_since_marked_up_to_date,
        Some(0)
    );
}
