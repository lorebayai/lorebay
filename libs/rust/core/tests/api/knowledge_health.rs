use crate::helpers;
use std::sync::Arc;

use chrono::{Duration, Utc};
use lorebay_core::{
    Caller, DisplayNameChange, FoundLink, KnowledgeChanges, KnowledgeEntry, KnowledgeError,
    KnowledgeFlagCode, KnowledgeHealth, KnowledgeHealthFilters, KnowledgeMarkBatchResult,
    KnowledgeMarkOutcome, KnowledgeMarkTarget, KnowledgeTarget, KnowledgeWriteOutcome,
    LibraryState, LinkKind, LinkReadError, NewKnowledgeEntry, SpaceRole, VersionedKnowledgeTarget,
    add_pin, change_knowledge_entry, create_knowledge_entry, delete_knowledge_entry,
    mark_knowledge_up_to_date, move_knowledge_entry, read_browser_link, read_knowledge_entry,
    read_knowledge_entry_by_id, read_knowledge_health, read_knowledge_mark_run,
    read_knowledge_reads, record_knowledge_reads, resolve_short_link, set_knowledge_review_date,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};

use super::declined_duplicates::RefuseReadTarget;
use super::helpers::{Fixture, Gates, SPACE, mk_space, page, with_postgres, with_sqlite};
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
    assert_eq!(viewer_health.counts.unused, None);
    assert_eq!(viewer_health.flagged, 0);
    let viewer_orphaned = health(
        &fixture.state,
        &viewer,
        KnowledgeHealthFilters::new(Some("orphaned".to_owned()), None).unwrap(),
    )
    .await;
    assert!(viewer_orphaned.page.items.is_empty());
    let viewer_unused = health(
        &fixture.state,
        &viewer,
        KnowledgeHealthFilters::new(Some("unused".to_owned()), None).unwrap(),
    )
    .await;
    assert!(viewer_unused.page.items.is_empty());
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
async fn move_omits_redirect_notice_for_withheld_source() {
    with_sqlite(async |fixture, _| assert_move_visibility(fixture).await).await;
    with_postgres(assert_move_visibility).await;
}

async fn seed_excluded_move_sources(fixture: &Fixture, target: &str) {
    let contributor = person(fixture, "writer").await.unwrap();
    member(fixture, "writer", SpaceRole::Contributor)
        .await
        .unwrap();
    let content = format!("[Guide](entry:{target})");
    let input = NewKnowledgeEntry::new(
        "proposed".to_owned(),
        None,
        "Draft".to_owned(),
        content.clone(),
    )
    .unwrap();
    let proposal = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &contributor, SPACE, input).await)
        .await
        .unwrap();
    assert!(matches!(proposal, KnowledgeWriteOutcome::Proposed(_)));
    let other = mk_space(&fixture.state, &fixture.person, "other").await;
    let input = NewKnowledgeEntry::new("index".to_owned(), None, "Other index".to_owned(), content)
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, &other, input).await
        })
        .await
        .unwrap();
}

async fn assert_move_visibility(fixture: &Fixture) {
    fixture.space().await;
    let target = seed_entry(
        &fixture.state,
        &fixture.person,
        "guide",
        "[Self](entry:guide)",
    )
    .await;
    seed_excluded_move_sources(fixture, &target.id).await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "index",
        "[Guide](entry:guide)",
    )
    .await;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: source.id,
            agent_only: false,
        })),
        ..Gates::default()
    });
    let moved = state
        .run_write(async |write| {
            move_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(target.id)?, 1)?,
                "docs/guide".to_owned(),
            )
            .await
        })
        .await
        .unwrap();
    let KnowledgeWriteOutcome::Direct(entry) = moved else {
        panic!("expected direct move")
    };
    assert!(entry.effect.is_none());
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
        .run_write(async |write| mark_knowledge_up_to_date(write, caller, SPACE, items, None).await)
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
    assert_eq!(batch.refused[0].code, "not_found.generic");
    // Edit to v2, then replay: must show current v2 and never leak v1.
    edit_entry(&fixture.state, &fixture.person, entry, "Updated").await;
    let replay = read_knowledge_mark_run(&fixture.state, bob, SPACE, batch.run_id)
        .await
        .unwrap();
    assert_eq!(replay.outcome, KnowledgeMarkOutcome::PartlyDone);
    assert_eq!(replay.entries[0].entry.version, Some(2));
    assert_eq!(replay.entries[0].cleared, batch.entries[0].cleared);
    assert_eq!(replay.refused[0].code, "not_found.generic");
    assert_eq!(replay.refused[0].entry_id, None);
    // Replaying through another person or wrong space must fail as not found.
    assert!(matches!(
        read_knowledge_mark_run(&fixture.state, &fixture.person, SPACE, batch.run_id).await,
        Err(KnowledgeError::NotFound)
    ));
    assert_eq!(changed_count(fixture).await, Some(1));
}

#[tokio::test]
async fn broken_link_dedupes_mixed_case_non_key_segments() {
    with_sqlite(async |fixture, _| assert_broken_case_dedupe(fixture).await).await;
    with_postgres(assert_broken_case_dedupe).await;
}

async fn assert_broken_case_dedupe(fixture: &Fixture) {
    fixture.space().await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "notes",
        "See [one](entry:guides/Release-1), [two](entry:guides/release-1), [three](entry:guides/K-1), and [four](entry:guides/k-1).",
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    let item = report
        .page
        .items
        .iter()
        .find(|item| item.id == source.id)
        .unwrap();
    assert_eq!(item.flags[0].flag, KnowledgeFlagCode::BrokenLink);
    assert_eq!(item.flags[0].count, Some(2));
}

#[tokio::test]
async fn broken_link_stops_at_unavailable_historical_match() {
    with_sqlite(async |fixture, _| assert_unavailable_history_stops(fixture).await).await;
    with_postgres(assert_unavailable_history_stops).await;
}

async fn move_and_delete(fixture: &Fixture, entry: &KnowledgeEntry, to: &str) {
    let move_target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
        entry.version.unwrap(),
    )
    .unwrap();
    let moved = match fixture
        .state
        .run_write(async |write| {
            move_knowledge_entry(write, &fixture.person, SPACE, move_target, to.to_owned()).await
        })
        .await
        .unwrap()
    {
        KnowledgeWriteOutcome::Direct(written) => written,
        KnowledgeWriteOutcome::Proposed(_) => panic!("expected direct move"),
    };
    let delete_target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(moved.id.clone())).unwrap(),
        moved.version.unwrap(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, delete_target).await
        })
        .await
        .unwrap();
}

async fn assert_unavailable_history_stops(fixture: &Fixture) {
    fixture.space().await;
    let removed = seed_entry(&fixture.state, &fixture.person, "Guide?r=1", "Old").await;
    move_and_delete(fixture, &removed, "OldGuide").await;
    let _fallback = seed_entry(&fixture.state, &fixture.person, "Guide", "Fallback").await;
    let source = seed_entry(
        &fixture.state,
        &fixture.person,
        "Index",
        "See [old](entry:Guide?r=1).",
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    let item = report
        .page
        .items
        .iter()
        .find(|item| item.id == source.id)
        .unwrap();
    assert_eq!(item.flags[0].flag, KnowledgeFlagCode::BrokenLink);
    assert_eq!(item.flags[0].count, Some(1));
    let read = read_knowledge_entry_by_id(&fixture.state, &fixture.person, &source.id)
        .await
        .unwrap();
    assert!(has_flag(
        read.flags.as_deref().unwrap(),
        KnowledgeFlagCode::BrokenLink
    ));
}

async fn backdate_entry_created_at(fixture: &Fixture, entry_id: &str, days_ago: i64) {
    let at = (Utc::now() - Duration::days(days_ago)).fixed_offset();
    let stmt = Query::update()
        .table(Alias::new("space_knowledge"))
        .value(Alias::new("created_at"), at)
        .and_where(Expr::col(Alias::new("id")).eq(uuid::Uuid::parse_str(entry_id).unwrap()))
        .to_owned();
    fixture.database.execute(&stmt).await.unwrap();
}

async fn backdate_read_day(fixture: &Fixture, entry_id: &str, days_ago: i64) {
    let day = (Utc::now() - Duration::days(days_ago)).date_naive();
    let stmt = Query::update()
        .table(Alias::new("space_knowledge_read"))
        .value(Alias::new("day"), day)
        .and_where(
            Expr::col(Alias::new("knowledge_id")).eq(uuid::Uuid::parse_str(entry_id).unwrap()),
        )
        .to_owned();
    fixture.database.execute(&stmt).await.unwrap();
}

#[tokio::test]
async fn unused_flag_respects_90_day_cutoff_and_clears_on_read() {
    with_sqlite(async |fixture, _| assert_unused_boundaries(fixture).await).await;
    with_postgres(assert_unused_boundaries).await;
}

async fn seed_read_days_ago(fixture: &Fixture, space_id: uuid::Uuid, entry_id: &str, days: i64) {
    let id = uuid::Uuid::parse_str(entry_id).unwrap();
    record_knowledge_reads(&fixture.state, &fixture.person, space_id, &[id]).await;
    backdate_read_day(fixture, entry_id, days).await;
}

async fn assert_unused_boundaries(fixture: &Fixture) {
    fixture.space().await;
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let boundary_young = seed_entry(&fixture.state, &fixture.person, "young", "A").await;
    let boundary_old = seed_entry(&fixture.state, &fixture.person, "old", "B").await;
    let read_stale = seed_entry(&fixture.state, &fixture.person, "stale-read", "C").await;
    let read_recent = seed_entry(&fixture.state, &fixture.person, "recent-read", "D").await;
    let space_id = uuid::Uuid::parse_str(boundary_old.space.as_ref().unwrap().id.as_str()).unwrap();
    backdate_entry_created_at(fixture, &boundary_young.id, 89).await;
    backdate_entry_created_at(fixture, &boundary_old.id, 90).await;
    backdate_entry_created_at(fixture, &read_stale.id, 120).await;
    backdate_entry_created_at(fixture, &read_recent.id, 120).await;
    seed_read_days_ago(fixture, space_id, &read_stale.id, 91).await;
    seed_read_days_ago(fixture, space_id, &read_recent.id, 90).await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::new(Some("unused".to_owned()), None).unwrap(),
    )
    .await;
    assert_eq!(report.counts.unused, Some(2));
    let mut ids: Vec<&str> = report.page.items.iter().map(|i| i.id.as_str()).collect();
    ids.sort_unstable();
    let mut expected = vec![boundary_old.id.as_str(), read_stale.id.as_str()];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    record_knowledge_reads(
        &fixture.state,
        &fixture.person,
        space_id,
        &[uuid::Uuid::parse_str(&boundary_old.id).unwrap()],
    )
    .await;
    let after = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(after.counts.unused, Some(1));
    assert_eq!(
        health(&fixture.state, &viewer, KnowledgeHealthFilters::default())
            .await
            .counts
            .unused,
        None
    );
    let single = read_knowledge_entry_by_id(&fixture.state, &fixture.person, &read_stale.id)
        .await
        .unwrap();
    assert!(!has_flag(
        single.flags.as_deref().unwrap(),
        KnowledgeFlagCode::Unused
    ));
}

#[tokio::test]
async fn read_knowledge_reads_gives_agent_reads_per_day_matching_entry_reads() {
    with_sqlite(async |fixture, _| assert_daily_reads(fixture).await).await;
    with_postgres(assert_daily_reads).await;
}

async fn assert_daily_reads(fixture: &Fixture) {
    fixture.space().await;
    let a = seed_entry(&fixture.state, &fixture.person, "z-popular", "A").await;
    let b = seed_entry(&fixture.state, &fixture.person, "a-quiet", "B").await;
    let space_id = uuid::Uuid::parse_str(&a.space.as_ref().unwrap().id).unwrap();
    let a_id = uuid::Uuid::parse_str(&a.id).unwrap();
    let b_id = uuid::Uuid::parse_str(&b.id).unwrap();
    let days = fixture
        .state
        .settings()
        .core
        .knowledge_agent_reads_days
        .get();
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &[a_id]).await;
    backdate_read_day(fixture, &a.id, 3).await;
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &[b_id]).await;
    backdate_read_day(fixture, &b.id, i64::from(days) + 1).await;
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &[a_id, b_id]).await;
    record_knowledge_reads(&fixture.state, &fixture.person, space_id, &[a_id]).await;
    let reads = read_knowledge_reads(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    assert_eq!(reads.days, days);
    assert_eq!(
        reads.first_day,
        reads.last_day - Duration::days(i64::from(days) - 1)
    );
    assert_eq!(reads.entries.len(), 2);
    let first = &reads.entries[0];
    assert_eq!(
        (&first.id, &first.key, &first.path),
        (&a.id, &a.key, &a.path)
    );
    assert_eq!(
        first
            .daily
            .iter()
            .map(|day| (day.day, day.reads))
            .collect::<Vec<_>>(),
        vec![(reads.last_day - Duration::days(3), 1), (reads.last_day, 1)],
    );
    let second = &reads.entries[1];
    assert_eq!(
        (&second.id, &second.key, &second.path),
        (&b.id, &b.key, &b.path)
    );
    assert_eq!(second.daily.len(), 1);
    assert_eq!(
        (second.daily[0].day, second.daily[0].reads),
        (reads.last_day, 1)
    );
    let single = read_knowledge_entry_by_id(&fixture.state, &fixture.person, &a.id)
        .await
        .unwrap();
    assert_eq!(
        first.daily.iter().map(|day| day.reads).sum::<u64>(),
        single.agent_reads.unwrap().reads
    );
}

#[tokio::test]
async fn read_knowledge_reads_leaves_out_removed_and_withheld_entries() {
    with_sqlite(async |fixture, _| assert_readable_daily_reads(fixture).await).await;
    with_postgres(assert_readable_daily_reads).await;
}

async fn assert_readable_daily_reads(fixture: &Fixture) {
    fixture.space().await;
    let removed = seed_entry(&fixture.state, &fixture.person, "removed", "A").await;
    let hidden = seed_entry(&fixture.state, &fixture.person, "hidden", "B").await;
    let kept = seed_entry(&fixture.state, &fixture.person, "kept", "C").await;
    let space_id = uuid::Uuid::parse_str(&kept.space.as_ref().unwrap().id).unwrap();
    let ids = [&removed, &hidden, &kept].map(|entry| uuid::Uuid::parse_str(&entry.id).unwrap());
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &ids).await;
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(removed.id.clone())).unwrap(),
        removed.version.unwrap(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();
    let before = read_knowledge_reads(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    assert_eq!(before.entries.len(), 2);
    assert!(!before.entries.iter().any(|entry| entry.id == removed.id));
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: hidden.id,
            agent_only: false,
        })),
        ..Gates::default()
    });
    let after = read_knowledge_reads(&state, &fixture.person, SPACE)
        .await
        .unwrap();
    assert_eq!(after.entries.len(), 1);
    assert_eq!(after.entries[0].id, kept.id);
    let previous = before
        .entries
        .iter()
        .find(|entry| entry.id == kept.id)
        .unwrap();
    assert_eq!(
        serde_json::to_value(&after.entries[0].daily).unwrap(),
        serde_json::to_value(&previous.daily).unwrap()
    );
}

#[tokio::test]
async fn agent_reads_dedupe_and_rank_health_items() {
    with_sqlite(async |fixture, _| assert_agent_reads_ranking(fixture).await).await;
    with_postgres(assert_agent_reads_ranking).await;
}

async fn assert_agent_reads_ranking(fixture: &Fixture) {
    fixture.space().await;
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let first = seed_entry(&fixture.state, &fixture.person, "first", "A").await;
    let second = seed_entry(&fixture.state, &fixture.person, "second", "B").await;
    let (quiet, popular) = if first.id < second.id {
        (first, second)
    } else {
        (second, first)
    };
    let space_id = uuid::Uuid::parse_str(popular.space.as_ref().unwrap().id.as_str()).unwrap();
    let pop_id = uuid::Uuid::parse_str(&popular.id).unwrap();
    // Repeated reads by the same agent on the same day count once.
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &[pop_id, pop_id]).await;
    record_knowledge_reads(&fixture.state, &fixture.agent, space_id, &[pop_id]).await;
    // A person read does not count toward agent_reads.
    record_knowledge_reads(
        &fixture.state,
        &bob,
        space_id,
        &[uuid::Uuid::parse_str(&quiet.id).unwrap()],
    )
    .await;
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::default(),
    )
    .await;
    assert_eq!(report.page.items[0].id, popular.id);
    assert_eq!(report.page.items[0].agent_reads.reads, 1);
    assert_eq!(report.page.items[0].agent_reads.tasks, 0);
    assert_eq!(report.page.items[0].agent_reads.days, 14);
    assert_eq!(report.page.items[1].id, quiet.id);
    assert_eq!(report.page.items[1].agent_reads.reads, 0);
    let single = read_knowledge_entry_by_id(&fixture.state, &fixture.person, &popular.id)
        .await
        .unwrap();
    assert_eq!(single.agent_reads.unwrap().reads, 1);
    let agent_read = read_knowledge_entry_by_id(&fixture.state, &fixture.agent, &popular.id)
        .await
        .unwrap();
    assert!(agent_read.agent_reads.is_none());
}

#[tokio::test]
async fn relayed_mark_clears_flags_and_not_me_restores_them() {
    with_sqlite(async |fixture, _| assert_relayed_mark_and_not_me(fixture).await).await;
    with_postgres(assert_relayed_mark_and_not_me).await;
}

async fn not_me_mark_call(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
    mark_selector: &str,
    confirm: bool,
) -> Result<lorebay_core::KnowledgeTakenBack, lorebay_core::PersonRequestError> {
    let target = KnowledgeTarget::new(None, Some(entry_id.to_owned())).unwrap();
    let input = lorebay_core::NotMeKnowledgeInput {
        version: None,
        mark: Some(mark_selector.to_owned()),
        confirm,
        quote: None,
        preview: None,
    };
    state
        .run_write(async |write| {
            lorebay_core::not_me_knowledge(write, caller, SPACE, target, input).await
        })
        .await
}

async fn assert_relayed_mark_and_not_me(fixture: &Fixture) {
    fixture.space().await;
    let (state, agent) = super::person_requests::relays::relay_state(fixture, Gates::default());
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let entry = seed_entry(&state, &fixture.person, "shipping", "Rules").await;
    let yesterday = (Utc::now() - Duration::days(1)).date_naive();
    let target = KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap();
    state
        .run_write(async |write| {
            set_knowledge_review_date(write, &fixture.person, SPACE, target, Some(yesterday)).await
        })
        .await
        .unwrap();
    let items = vec![KnowledgeMarkTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.clone())).unwrap(),
        1,
    )];
    let quote = Some("Please mark shipping up to date.".to_owned());
    let marked = state
        .run_write(async |write| {
            mark_knowledge_up_to_date(write, &agent, SPACE, items, quote).await
        })
        .await
        .unwrap();
    assert_eq!(
        marked.entries[0].cleared,
        vec![KnowledgeFlagCode::ReviewDatePassed]
    );
    let summary = marked.entries[0]
        .entry
        .provenance
        .as_ref()
        .and_then(|p| p.marked_up_to_date.as_ref());
    assert!(summary.and_then(|m| m.relayed_by.as_ref()).is_some());
    assert_mark_not_me_flow(&state, (&fixture.person, &agent, &bob), &entry.id).await;
}

async fn assert_mark_not_me_flow(
    state: &LibraryState,
    (owner, agent, bob): (&Caller, &Caller, &Caller),
    entry_id: &str,
) {
    let read_person = read_knowledge_entry_by_id(state, owner, entry_id)
        .await
        .unwrap();
    let selector = read_person
        .provenance
        .as_ref()
        .and_then(|p| p.marked_up_to_date.as_ref())
        .and_then(|m| m.not_me.as_ref())
        .and_then(|n| n.mark.clone())
        .unwrap();
    let read_agent = read_knowledge_entry_by_id(state, agent, entry_id)
        .await
        .unwrap();
    assert!(
        read_agent
            .provenance
            .as_ref()
            .and_then(|p| p.marked_up_to_date.as_ref())
            .and_then(|m| m.not_me.as_ref())
            .is_none()
    );
    let overdue = async || {
        health(state, owner, KnowledgeHealthFilters::default())
            .await
            .counts
            .review_date_passed
    };
    assert_eq!(overdue().await, 0);
    assert!(matches!(
        not_me_mark_call(state, bob, entry_id, &selector, true).await,
        Err(lorebay_core::PersonRequestError::NotFound)
    ));
    assert!(matches!(
        not_me_mark_call(state, owner, entry_id, &selector, false).await,
        Err(lorebay_core::PersonRequestError::ConfirmRequired { .. })
    ));
    assert_eq!(overdue().await, 0);
    let taken_back = not_me_mark_call(state, owner, entry_id, &selector, true)
        .await
        .unwrap();
    assert!(taken_back.request.is_none());
    assert_eq!(overdue().await, 1);
}

#[tokio::test]
async fn archived_space_read_records_no_read_row() {
    with_sqlite(async |fixture, _| assert_archived_space_no_read(fixture).await).await;
    with_postgres(assert_archived_space_no_read).await;
}

async fn assert_archived_space_no_read(fixture: &Fixture) {
    fixture.space().await;
    let entry = seed_entry(&fixture.state, &fixture.person, "old", "Body").await;
    let space_id = uuid::Uuid::parse_str(entry.space.as_ref().unwrap().id.as_str()).unwrap();
    let entry_id = uuid::Uuid::parse_str(&entry.id).unwrap();
    backdate_entry_created_at(fixture, &entry.id, 95).await;
    helpers::archive_space_confirmed(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    record_knowledge_reads(&fixture.state, &fixture.person, space_id, &[entry_id]).await;
    lorebay_core::restore_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    let report = health(
        &fixture.state,
        &fixture.person,
        KnowledgeHealthFilters::new(Some("unused".to_owned()), None).unwrap(),
    )
    .await;
    assert_eq!(report.counts.unused, Some(1));
}

#[tokio::test]
async fn knowledge_health_refuses_member_agent() {
    with_postgres(assert_member_agent_refused).await;
    with_sqlite(async |fixture, _| assert_member_agent_refused(fixture).await).await;
}

async fn assert_member_agent_refused(fixture: &Fixture) {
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
        read_knowledge_reads(&fixture.state, &fixture.agent, SPACE).await,
        Err(KnowledgeError::Caller(_))
    ));
}

#[tokio::test]
async fn removed_entry_refusals_report_removed_to_readable_person() {
    with_sqlite(async |fixture, _| assert_removed_entry_refusals(fixture).await).await;
    with_postgres(assert_removed_entry_refusals).await;
}

async fn assert_removed_entry_refusals(fixture: &Fixture) {
    fixture.space().await;
    let entry = seed_entry(&fixture.state, &fixture.person, "Removed guide", "Body").await;
    let token = entry
        .short_link
        .as_ref()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let (id, key) = (&entry.id, &entry.key);
    let v1 =
        VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(id.clone())).unwrap(), 1)
            .unwrap();
    let v2 =
        VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(id.clone())).unwrap(), 2)
            .unwrap();
    fixture
        .state
        .run_write(async |write| delete_knowledge_entry(write, &fixture.person, SPACE, v1).await)
        .await
        .unwrap();
    let edit_err = edit_removed(&fixture.state, &fixture.person, &v2).await;
    let del_err = fixture
        .state
        .run_write(async |w| delete_knowledge_entry(w, &fixture.person, SPACE, v2.clone()).await)
        .await
        .unwrap_err();
    let mark_err = mark_entry(fixture, &fixture.person, vec![(id, 2)])
        .await
        .unwrap_err();
    let pin_err = pin_removed(&fixture.state, &fixture.person, key).await;
    let agent_err = mark_entry(fixture, &fixture.agent, vec![(id, 2)])
        .await
        .unwrap_err();
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: id.clone(),
            agent_only: false,
        })),
        ..Gates::default()
    });
    assert_eq!(
        [edit_err.code(), del_err.code(), mark_err.code(), &pin_err],
        ["knowledge.entry_removed"; 4]
    );
    assert_eq!(agent_err.code(), "knowledge.not_found");
    assert_eq!(
        edit_removed(&denied, &fixture.person, &v2).await.code(),
        "knowledge.not_found"
    );
    assert_eq!(
        pin_removed(&denied, &fixture.person, key).await,
        "not_found.generic"
    );
    assert_removed_entry_links(fixture, &entry, &denied, token).await;
}

async fn assert_removed_entry_links(
    fixture: &Fixture,
    entry: &KnowledgeEntry,
    denied: &LibraryState,
    token: &str,
) {
    let found = FoundLink::Knowledge {
        tenant_id: fixture.person.tenant_id.clone(),
        space_id: entry.space.as_ref().unwrap().id.clone(),
        id: entry.id.clone(),
    };
    for (state, caller, readable) in [
        (&fixture.state, &fixture.person, true),
        (&fixture.state, &fixture.agent, false),
        (denied, &fixture.person, false),
    ] {
        for result in [
            resolve_short_link(state, caller, "k", token, None).await,
            read_browser_link(state, caller, (&found, token), LinkKind::Knowledge, None).await,
        ] {
            if readable {
                let linked = result.unwrap();
                assert_eq!(linked["kind"], "knowledge");
                assert_eq!(linked["id"], entry.id);
                let notice = linked["notice"].as_str().unwrap();
                assert!(notice.starts_with("Removed by "), "{notice}");
                assert!(notice.contains("alice"), "{notice}");
            } else {
                assert!(matches!(result, Err(LinkReadError::NotFound)), "{result:?}");
            }
        }
    }
}

async fn pin_removed(state: &LibraryState, caller: &Caller, key: &str) -> String {
    state
        .run_write(async |w| add_pin(w, caller, SPACE, (key, None), None).await)
        .await
        .unwrap_err()
        .problem()
        .unwrap()
        .code
        .code
        .to_owned()
}

async fn edit_removed(
    state: &LibraryState,
    caller: &Caller,
    target: &VersionedKnowledgeTarget,
) -> KnowledgeError {
    state
        .run_write(async |write| {
            let changes = KnowledgeChanges::new(
                None,
                DisplayNameChange::Keep,
                None,
                Some("New".into()),
                None,
            )?;
            change_knowledge_entry(write, caller, SPACE, target.clone(), changes).await
        })
        .await
        .unwrap_err()
}
