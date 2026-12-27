use std::sync::Arc;

use chrono::{Duration, Utc};
use lorebay_core::{
    Caller, DisplayNameChange, KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeFlagCode,
    KnowledgeHealth, KnowledgeHealthFilters, KnowledgeMarkBatchResult, KnowledgeMarkOutcome,
    KnowledgeMarkTarget, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry,
    SpaceRole, VersionedKnowledgeTarget, change_knowledge_entry, create_knowledge_entry,
    delete_knowledge_entry, mark_knowledge_up_to_date, move_knowledge_entry, read_knowledge_entry,
    read_knowledge_entry_by_id, read_knowledge_health, read_knowledge_mark_run,
    set_knowledge_review_date,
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
    let target = seed_entry(&fixture.state, &fixture.person, "guides/base", "Base").await;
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
    let child_id = seed_entry(&fixture.state, &fixture.person, "guides/by-id", "A").await;
    let child_short = seed_entry(&fixture.state, &fixture.person, "guides/by-short", "B").await;
    let child_page = seed_entry(&fixture.state, &fixture.person, "guides/by-page", "C").await;
    let child_orphan = seed_entry(&fixture.state, &fixture.person, "guides/alone", "D").await;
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
    let child = seed_entry(&fixture.state, &fixture.person, "guides/nested", "Child").await;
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
    assert_denied_source_and_target(fixture, &source.id, &child.id).await;
}

async fn assert_denied_source_and_target(fixture: &Fixture, source_id: &str, child_id: &str) {
    let denied_source = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: source_id.to_owned(),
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
    assert!(matches!(
        read_knowledge_entry(
            &denied_source,
            &fixture.person,
            SPACE,
            KnowledgeTarget::new(None, Some(source_id.to_owned())).unwrap(),
        )
        .await,
        Err(KnowledgeError::NotFound)
    ));
    assert!(matches!(
        read_knowledge_entry_by_id(&denied_source, &fixture.person, source_id).await,
        Err(KnowledgeError::Caller(_))
    ));
    let denied_target = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: child_id.to_owned(),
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

async fn set_date(
    fixture: &Fixture,
    caller: &lorebay_core::Caller,
    entry_id: &str,
    on: Option<chrono::NaiveDate>,
) -> Result<KnowledgeEntry, KnowledgeError> {
    fixture
        .state
        .run_write(async |write| {
            set_knowledge_review_date(
                write,
                caller,
                SPACE,
                KnowledgeTarget::new(None, Some(entry_id.to_owned())).unwrap(),
                on,
            )
            .await
        })
        .await
}

async fn mark_entry(
    fixture: &Fixture,
    caller: &lorebay_core::Caller,
    targets: Vec<(&str, i64)>,
) -> Result<KnowledgeMarkBatchResult, KnowledgeError> {
    let items = targets
        .into_iter()
        .map(|(id, version)| {
            KnowledgeMarkTarget::new(
                KnowledgeTarget::new(None, Some(id.to_owned())).unwrap(),
                version,
            )
        })
        .collect();
    fixture
        .state
        .run_write(async |write| mark_knowledge_up_to_date(write, caller, SPACE, items).await)
        .await
}

async fn review_date_count(fixture: &Fixture) -> u64 {
    health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await
    .counts
    .review_date_passed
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
    assert!(matches!(
        set_date(fixture, &bob, &first.id, Some(yesterday)).await,
        Err(KnowledgeError::Access(_))
    ));
    set_date(fixture, &fixture.person, &first.id, Some(yesterday))
        .await
        .unwrap();
    set_date(fixture, &fixture.person, &second.id, Some(today))
        .await
        .unwrap();
    assert_eq!(review_date_count(fixture).await, 1);
    let marked = mark_entry(fixture, &fixture.person, vec![(&first.id, 1)])
        .await
        .unwrap();
    assert_eq!(
        marked.entries[0].cleared,
        vec![KnowledgeFlagCode::ReviewDatePassed]
    );
    assert_eq!(review_date_count(fixture).await, 0);
    // Clearing and reassigning the same overdue date must raise the flag again immediately.
    set_date(fixture, &fixture.person, &first.id, None)
        .await
        .unwrap();
    set_date(fixture, &fixture.person, &first.id, Some(yesterday))
        .await
        .unwrap();
    assert_eq!(review_date_count(fixture).await, 1);
    edit_entry(&fixture.state, &fixture.person, &first, "Changed").await;
    assert_eq!(review_date_count(fixture).await, 0);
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
    assert!(matches!(
        mark_entry(fixture, &viewer, vec![(&entry.id, 1)]).await,
        Err(KnowledgeError::Access(_))
    ));
    assert!(matches!(
        mark_entry(fixture, &fixture.agent, vec![(&entry.id, 1)]).await,
        Err(KnowledgeError::Caller(_))
    ));
    // Owner's own mark records own_party and does not clear changed_since_marked_up_to_date.
    let own = mark_entry(fixture, &fixture.person, vec![(&entry.id, 1)])
        .await
        .unwrap();
    assert!(own.entries[0].cleared.is_empty());
    assert!(
        own.entries[0]
            .entry
            .provenance
            .as_ref()
            .and_then(|p| p.marked_up_to_date.as_ref())
            .is_some()
    );
    assert_eq!(changed_count(fixture).await, Some(1));
    assert_partly_done_replay(fixture, &bob, &entry).await;
}

async fn changed_count(fixture: &Fixture) -> Option<u64> {
    health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await
    .counts
    .changed_since_marked_up_to_date
}

async fn assert_partly_done_replay(
    fixture: &Fixture,
    bob: &lorebay_core::Caller,
    entry: &KnowledgeEntry,
) {
    // Missing first entry still marks the second entry and replays the exact refusal.
    let missing_id = uuid::Uuid::now_v7().to_string();
    let batch = mark_entry(fixture, bob, vec![(&missing_id, 1), (&entry.id, 1)])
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
    // Edit to v2, then replay: must show current v2 and never leak v1.
    edit_entry(&fixture.state, &fixture.person, entry, "Updated").await;
    let replay = read_knowledge_mark_run(&fixture.state, bob, SPACE, batch.run_id)
        .await
        .unwrap();
    assert_eq!(replay.outcome, KnowledgeMarkOutcome::PartlyDone);
    assert_eq!(replay.entries[0].entry.version, Some(2));
    assert_eq!(replay.entries[0].cleared, batch.entries[0].cleared);
    assert_eq!(replay.refused[0].code, batch.refused[0].code);
    // Replaying through another person or wrong space must fail as not found.
    assert!(matches!(
        read_knowledge_mark_run(&fixture.state, &fixture.person, SPACE, batch.run_id).await,
        Err(KnowledgeError::NotFound)
    ));
    assert_eq!(changed_count(fixture).await, Some(1));
}

#[tokio::test]
async fn links_follow_moves_skip_images_and_code_and_dedupe_broken_paths() {
    with_sqlite(async |fixture, _| assert_link_edge_cases(fixture).await).await;
    with_postgres(assert_link_edge_cases).await;
}

async fn assert_link_edge_cases(fixture: &Fixture) {
    fixture.space().await;
    let moved_target = seed_entry(&fixture.state, &fixture.person, "guides/old-name", "A").await;
    let img_target = seed_entry(&fixture.state, &fixture.person, "guides/img-only", "B").await;
    let short_url = img_target.short_link.clone().unwrap();
    let unhyphenated = moved_target.id.replace('-', "");
    fixture
        .state
        .run_write(async |write| {
            move_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::new(None, Some(moved_target.id.clone())).unwrap(),
                    1,
                )
                .unwrap(),
                "guides/new-name".to_owned(),
            )
            .await
        })
        .await
        .unwrap();
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "overview",
        &format!(
            "[old](entry:guides/old-name) ![img]({short_url}) ``{short_url}`` [dup1](entry:guides/missing) [dup2](entry:Guides/Missing) [bad](entry:{unhyphenated})"
        ),
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    let src_item = report
        .page
        .items
        .iter()
        .find(|item| item.id == source.id)
        .unwrap();
    let broken_count = src_item
        .flags
        .iter()
        .find(|f| f.flag == KnowledgeFlagCode::BrokenLink)
        .and_then(|f| f.count)
        .unwrap();
    assert_eq!(broken_count, 2);
    assert_flag_state(&report, &moved_target.id, false);
    assert_flag_state(&report, &img_target.id, true);
}

fn assert_flag_state(report: &KnowledgeHealth, entry_id: &str, expect_orphaned: bool) {
    let item = report
        .page
        .items
        .iter()
        .find(|item| item.id == entry_id)
        .unwrap();
    assert_eq!(
        has_flag(&item.flags, KnowledgeFlagCode::Orphaned),
        expect_orphaned
    );
}

#[tokio::test]
async fn proposal_blocks_moved_path_fallback_and_history_prefers_current_parent() {
    with_sqlite(async |fixture, _| assert_proposal_and_history_precedence(fixture).await).await;
    with_postgres(assert_proposal_and_history_precedence).await;
}

async fn move_entry(fixture: &Fixture, entry: &KnowledgeEntry, to: &str) {
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
        entry.version.unwrap(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            move_knowledge_entry(write, &fixture.person, SPACE, target, to.to_owned()).await
        })
        .await
        .unwrap();
}

async fn assert_proposal_and_history_precedence(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let discounts = seed_entry(&fixture.state, &fixture.person, "orders/discounts", "D").await;
    move_entry(fixture, &discounts, "guides/discounts").await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "overview",
        "[Discounts](entry:orders/discounts)",
    )
    .await;
    let input = NewKnowledgeEntry::new(
        "orders/discounts".to_owned(),
        None,
        "New".to_owned(),
        "Draft".to_owned(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &bob, SPACE, input).await)
        .await
        .unwrap();
    let moved_hist = seed_entry(&fixture.state, &fixture.person, "Guide/history", "H").await;
    move_entry(fixture, &moved_hist, "Archive/guide").await;
    let parent = seed_entry(&fixture.state, &fixture.person, "Guide", "G").await;
    let hist_url = format!(
        "{}/{}/{}/knowledge/Guide/history",
        fixture.state.settings().web_base.trim_end_matches('/'),
        fixture.person.tenant_id,
        SPACE
    );
    seed_entry(&fixture.state, &fixture.person, "hist-ref", &hist_url).await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_flag_state(&report, &discounts.id, true);
    assert_flag_state(&report, &moved_hist.id, true);
    assert_flag_state(&report, &parent.id, false);
    let src_item = report
        .page
        .items
        .iter()
        .find(|i| i.id == source.id)
        .unwrap();
    assert!(has_flag(&src_item.flags, KnowledgeFlagCode::BrokenLink));
}

#[tokio::test]
async fn uuid_case_and_emphasis_in_bare_page_url_stay_accurate() {
    with_sqlite(async |fixture, _| assert_uuid_case_and_emphasis(fixture).await).await;
    with_postgres(assert_uuid_case_and_emphasis).await;
}

async fn assert_uuid_case_and_emphasis(fixture: &Fixture) {
    fixture.space().await;
    let target = seed_entry(&fixture.state, &fixture.person, "guides/uuid-target", "T").await;
    let draft = seed_entry(&fixture.state, &fixture.person, "guides/_draft_", "D").await;
    let draft_url = format!(
        "{}/{}/{}/knowledge/guides/_draft_",
        fixture.state.settings().web_base.trim_end_matches('/'),
        fixture.person.tenant_id,
        SPACE
    );
    let upper = target.id.to_uppercase();
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "links",
        &format!(
            "[upper](entry:{upper}) [lower](entry:{}) See {draft_url} now.",
            target.id
        ),
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    let src_item = report
        .page
        .items
        .iter()
        .find(|i| i.id == source.id)
        .unwrap();
    let broken_count = src_item
        .flags
        .iter()
        .find(|f| f.flag == KnowledgeFlagCode::BrokenLink)
        .and_then(|f| f.count)
        .unwrap();
    assert_eq!(broken_count, 1);
    assert_flag_state(&report, &target.id, false);
    assert_flag_state(&report, &draft.id, false);
}

#[tokio::test]
async fn removed_parent_occupied_history_key_case_and_bold_image() {
    with_sqlite(async |fixture, _| assert_removed_parent_and_link_order(fixture).await).await;
    with_postgres(assert_removed_parent_and_link_order).await;
}

async fn assert_removed_parent_and_link_order(fixture: &Fixture) {
    fixture.space().await;
    let base = format!(
        "{}/{}/{}/knowledge",
        fixture.state.settings().web_base.trim_end_matches('/'),
        fixture.person.tenant_id,
        SPACE
    );
    let moved_hist = seed_entry(&fixture.state, &fixture.person, "guides/par/history", "H").await;
    move_entry(fixture, &moved_hist, "archive/par-hist").await;
    let parent = seed_entry(&fixture.state, &fixture.person, "guides/par", "P").await;
    let del_target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(parent.id.clone())).unwrap(),
        parent.version.unwrap(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, del_target).await
        })
        .await
        .unwrap();
    assert_key_folder_emphasis_and_bold_image(fixture, &base, &moved_hist.id).await;
}

async fn assert_key_folder_emphasis_and_bold_image(
    fixture: &Fixture,
    base: &str,
    moved_hist_id: &str,
) {
    let key_target = seed_entry(&fixture.state, &fixture.person, "guides/key-target", "K").await;
    let setup = seed_entry(&fixture.state, &fixture.person, "guides/_draft_/setup", "S").await;
    let bold_img = seed_entry(&fixture.state, &fixture.person, "guides/img-bold", "I").await;
    let lower_key = key_target.key.to_lowercase();
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "checker",
        &format!(
            "[bad](entry:{lower_key}) [good](entry:{}) See {base}/guides/_draft_/setup **![s]({base}/guides/img-bold)** {base}/guides/par/history",
            key_target.key
        ),
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    let src = report
        .page
        .items
        .iter()
        .find(|i| i.id == source.id)
        .unwrap();
    let broken_count = src
        .flags
        .iter()
        .find(|f| f.flag == KnowledgeFlagCode::BrokenLink)
        .and_then(|f| f.count)
        .unwrap();
    assert_eq!(broken_count, 2);
    assert_flag_state(&report, moved_hist_id, true);
    assert_flag_state(&report, &key_target.id, false);
    assert_flag_state(&report, &setup.id, false);
    assert_flag_state(&report, &bold_img.id, true);
}

#[tokio::test]
async fn bold_short_link_and_reference_definition_title_stay_accurate() {
    with_sqlite(async |fixture, _| assert_bold_short_and_ref_def(fixture).await).await;
    with_postgres(assert_bold_short_and_ref_def).await;
}

async fn assert_bold_short_and_ref_def(fixture: &Fixture) {
    fixture.space().await;
    let target = seed_entry(&fixture.state, &fixture.person, "guides/bold-target", "T").await;
    let short_url = target.short_link.clone().unwrap();
    let bold_source = seed_entry(
        &fixture.state,
        &fixture.person,
        "bold-link",
        &format!("**{short_url}**"),
    )
    .await;
    let ref_source = seed_entry(
        &fixture.state,
        &fixture.person,
        "ref-def",
        &format!("![diagram][fig]\n\n[fig]: /diagram.png \"Run `open {short_url}`\""),
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_flag_state(&report, &target.id, false);
    for id in [&bold_source.id, &ref_source.id] {
        let item = report.page.items.iter().find(|i| i.id == *id).unwrap();
        assert!(!has_flag(&item.flags, KnowledgeFlagCode::BrokenLink));
    }
}
