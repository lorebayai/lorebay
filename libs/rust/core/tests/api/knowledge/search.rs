use std::sync::Arc;

use lorebay_core::{
    Caller, DisplayNameChange, KNOWLEDGE_SEARCH_SURFACE, KnowledgeChanges, KnowledgeEntry,
    KnowledgeError, KnowledgeFilters, KnowledgeTarget, LibraryState, Page, PageOptions,
    VersionedKnowledgeTarget, change_knowledge_entry, delete_knowledge_entry, move_knowledge_entry,
    roll_back_knowledge_entry, search_knowledge,
};

use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{Fixture, Gates, SPACE, page, with_postgres, with_sqlite};
use super::super::isolation::other_tenant;
use super::create;

#[tokio::test]
async fn search_knowledge_ranks_name_and_summary_matches_above_body_matches() {
    with_postgres(assert_ranked_pages).await;
    with_sqlite(async |fixture, _| assert_ranked_pages(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_leaves_out_entries_the_caller_may_not_read() {
    with_postgres(assert_unreadable_left_out).await;
    with_sqlite(async |fixture, _| assert_unreadable_left_out(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_entry_from_whole_question() {
    with_postgres(assert_whole_question).await;
    with_sqlite(async |fixture, _| assert_whole_question(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_matches_word_forms_through_shared_start() {
    with_postgres(assert_shared_start).await;
    with_sqlite(async |fixture, _| assert_shared_start(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_keeps_cursor_stable_after_move_and_insert() {
    with_postgres(assert_cursor_stable_after_move_and_insert).await;
    with_sqlite(async |fixture, _| assert_cursor_stable_after_move_and_insert(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_excludes_entry_removed_on_first_page_after_restore() {
    with_postgres(assert_restored_entry_excluded).await;
    with_sqlite(async |fixture, _| assert_restored_entry_excluded(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_nothing_for_another_organization() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let entry = seed(fixture, "a/refunds", "Refund steps", "Steps").await;
        let space = entry.space.unwrap().id;
        let stranger = other_tenant(fixture).await;
        let state = released(fixture, None);
        let filters = KnowledgeFilters::search("refund".to_owned(), None).unwrap();
        let found = search_knowledge(&state, &stranger, &space, page(), filters).await;
        assert!(matches!(found, Err(KnowledgeError::Access(_))), "{found:?}");
        assert!(pages(&state, &stranger, "refund", None).await.is_empty());
    })
    .await;
}

async fn assert_ranked_pages(fixture: &Fixture) {
    fixture.space().await;
    for (name, summary, content) in [
        ("a/body", "Notes", "Ask before a refund of the invoice."),
        ("b/summary", "Invoice refund steps", "Steps"),
        ("c/split", "Refund steps", "Keep it.\nAttach the invoice."),
        ("d/refund", "Notes", "Nothing else"),
    ] {
        seed(fixture, name, summary, content).await;
    }
    let state = released(fixture, None);
    let found = pages(&state, &fixture.person, "Invoice  REFUND", None).await;
    let expected = [
        ("b/summary", None),
        ("c/split", Some("Attach the invoice.")),
        ("a/body", Some("Ask before a refund of the invoice.")),
        ("d/refund", None),
    ];
    let expected = expected.map(|(path, text)| (path.to_owned(), text.map(str::to_owned)));
    assert_eq!(found, expected);
    let in_folder = pages(&state, &fixture.person, "invoice", Some("c")).await;
    assert_eq!(in_folder, expected[1..2]);
}

async fn assert_whole_question(fixture: &Fixture) {
    fixture.space().await;
    for (name, summary, content) in [
        ("a/filler-1", "When is the review", "Body"),
        ("b/filler-2", "When is the sync", "Body"),
        ("c/filler-3", "When is the call", "Body"),
        (
            "d/fridge",
            "Kitchen notes",
            "The fridge is cleared every Friday.",
        ),
    ] {
        seed(fixture, name, summary, content).await;
    }
    let state = released(fixture, None);
    let found = pages(&state, &fixture.person, "When is the fridge cleared?", None).await;
    assert_eq!(found.len(), 4);
    assert_eq!(found[0].0, "d/fridge");
    assert_eq!(
        found[0].1.as_deref(),
        Some("The fridge is cleared every Friday.")
    );
    let mut paths: Vec<_> = found.iter().map(|(path, _)| path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        ["a/filler-1", "b/filler-2", "c/filler-3", "d/fridge"]
    );
}

async fn assert_shared_start(fixture: &Fixture) {
    fixture.space().await;
    seed(
        fixture,
        "a/cards",
        "Cards overview",
        "Keep each limit current.",
    )
    .await;
    seed(fixture, "b/middle", "Preliminary", "Unclear notes").await;
    let state = released(fixture, None);
    let found = pages(&state, &fixture.person, "company card limits", None).await;
    assert_eq!(
        found,
        [(
            "a/cards".to_owned(),
            Some("Keep each limit current.".to_owned())
        )]
    );
}

async fn assert_cursor_stable_after_move_and_insert(fixture: &Fixture) {
    fixture.space().await;
    let first = seed(fixture, "finance/refund-invoice", "Notes", "Refund invoice").await;
    let second = seed(fixture, "guides/notes", "Notes", "Refund invoice").await;
    let state = released(fixture, None);
    let page1 = page_one(&state, &fixture.person, "refund invoice", None).await;
    assert_eq!(page1.items[0].path, "finance/refund-invoice");
    let cursor = page1.next_cursor.expect("next cursor");
    state
        .run_write(async |write| {
            move_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(first.id)?, 1)?,
                "finance/refund".to_owned(),
            )
            .await
        })
        .await
        .unwrap();
    edit_entry(
        &state,
        &fixture.person,
        second.id,
        1,
        ("Refund invoice", "Updated body"),
    )
    .await;
    seed(fixture, "urgent/refund-invoice", "Refund invoice", "New").await;
    let page2 = page_one(&state, &fixture.person, "refund invoice", Some(cursor)).await;
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].path, "guides/notes");
    assert!(page2.next_cursor.is_none());
}

async fn assert_restored_entry_excluded(fixture: &Fixture) {
    fixture.space().await;
    let notes = seed(fixture, "ops/notes", "Notes", "47821").await;
    seed(fixture, "a/first", "47821", "First").await;
    seed(fixture, "b/second", "47821", "Second").await;
    let state = released(fixture, None);
    edit_entry(
        &state,
        &fixture.person,
        notes.id.clone(),
        1,
        ("Notes", "Travel"),
    )
    .await;
    state
        .run_write(async |write| {
            delete_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::from_reference(notes.id.clone())?,
                    2,
                )?,
            )
            .await
        })
        .await
        .unwrap();
    let page1 = page_one(&state, &fixture.person, "47821", None).await;
    assert_eq!(page1.items[0].path, "a/first");
    let cursor = page1.next_cursor.expect("next cursor");
    state
        .run_write(async |write| {
            roll_back_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(notes.id)?, 3)?,
                2,
            )
            .await
        })
        .await
        .unwrap();
    let page2 = page_one(&state, &fixture.person, "47821", Some(cursor)).await;
    assert_eq!(page2.items[0].path, "b/second");
    assert!(page2.next_cursor.is_none());
}

async fn assert_unreadable_left_out(fixture: &Fixture) {
    fixture.space().await;
    let hidden = seed(fixture, "a/hidden", "Refund secrets", "Refund").await;
    seed(fixture, "b/open", "Notes", "Refund").await;
    seed(fixture, "c/open", "Notes", "Refund").await;
    let state = released(fixture, Some(hidden.id.clone()));
    let page1 = page_one(&state, &fixture.person, "refund", None).await;
    assert_eq!(page1.items[0].path, "b/open");
    let cursor = page1.next_cursor.expect("next cursor");
    edit_entry(&state, &fixture.person, hidden.id, 1, ("Notes", "Travel")).await;
    let page2 = page_one(&state, &fixture.person, "refund", Some(cursor)).await;
    assert_eq!(page2.items[0].path, "c/open");
    assert!(page2.next_cursor.is_none());
}

async fn page_one(
    state: &LibraryState,
    caller: &Caller,
    words: &str,
    cursor: Option<String>,
) -> Page<lorebay_core::KnowledgeListItem> {
    let filters = KnowledgeFilters::search(words.to_owned(), None).unwrap();
    let options = PageOptions::builder()
        .page_size(1_u64)
        .cursor(cursor)
        .build();
    search_knowledge(state, caller, SPACE, options, filters)
        .await
        .unwrap()
}

async fn edit_entry(
    state: &LibraryState,
    caller: &Caller,
    id: String,
    version: i64,
    (summary, content): (&str, &str),
) {
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some(summary.to_owned()),
        Some(content.to_owned()),
        None,
    )
    .unwrap();
    state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(id)?, version)?,
                changes,
            )
            .await
        })
        .await
        .unwrap();
}

async fn seed(fixture: &Fixture, name: &str, summary: &str, content: &str) -> KnowledgeEntry {
    create(&fixture.state, &fixture.person, name, summary, content)
        .await
        .unwrap()
}

/// A state with Knowledge search released, whose Host refuses to show `hidden`.
fn released(fixture: &Fixture, hidden: Option<String>) -> LibraryState {
    let mut gates = Gates {
        surfaces: vec![KNOWLEDGE_SEARCH_SURFACE],
        ..Gates::default()
    };
    if let Some(target) = hidden {
        gates.caller_policy = Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target,
            agent_only: false,
        }));
    }
    fixture.state_with(gates)
}

/// Every match, read one to a page.
async fn pages(
    state: &LibraryState,
    caller: &Caller,
    words: &str,
    folder: Option<&str>,
) -> Vec<(String, Option<String>)> {
    let mut found = Vec::new();
    let mut cursor = None;
    loop {
        let folder = folder.map(str::to_owned);
        let filters = KnowledgeFilters::search(words.to_owned(), folder).unwrap();
        let options = PageOptions::builder()
            .page_size(1_u64)
            .cursor(cursor)
            .build();
        let answer = search_knowledge(state, caller, SPACE, options, filters)
            .await
            .unwrap();
        found.extend(
            answer
                .items
                .into_iter()
                .map(|item| (item.path, item.snippet)),
        );
        cursor = answer.next_cursor;
        if cursor.is_none() {
            return found;
        }
    }
}
