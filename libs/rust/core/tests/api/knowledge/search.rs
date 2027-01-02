use std::num::NonZeroUsize;
use std::sync::Arc;

use lorebay_core::{
    Caller, KNOWLEDGE_SEARCH_SURFACE, KnowledgeEntry, KnowledgeError, KnowledgeFilters,
    KnowledgeListItem, LibraryState, Page, PageOptions, Settings, list_knowledge, search_knowledge,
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
async fn list_knowledge_keeps_folder_when_first_entry_is_refused() {
    with_postgres(assert_mixed_folder_kept).await;
    with_sqlite(async |fixture, _| assert_mixed_folder_kept(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_entry_from_whole_question() {
    with_postgres(assert_whole_question).await;
    with_sqlite(async |fixture, _| assert_whole_question(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_only_forms_of_a_typed_word() {
    with_postgres(assert_only_forms).await;
    with_sqlite(async |fixture, _| assert_only_forms(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_quotes_the_line_holding_the_most_of_the_typed_words() {
    with_postgres(assert_best_passage).await;
    with_sqlite(async |fixture, _| assert_best_passage(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_nothing_by_a_word_most_entries_hold() {
    with_postgres(assert_common_words_skipped).await;
    with_sqlite(async |fixture, _| assert_common_words_skipped(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_counts_only_readable_entries_for_common_words() {
    with_postgres(assert_common_words_skip_hidden).await;
    with_sqlite(async |fixture, _| assert_common_words_skip_hidden(fixture).await).await;
}

#[tokio::test]
async fn search_knowledge_finds_nothing_for_another_organization() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let entry = seed(fixture, "a/refunds", "Refund steps", "Steps").await;
        let space = entry.space.unwrap().id;
        let stranger = other_tenant(fixture).await;
        let state = released(fixture, None, None);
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
    let state = released(fixture, None, None);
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
    let state = released(fixture, None, None);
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

async fn assert_only_forms(fixture: &Fixture) {
    fixture.space().await;
    seed(
        fixture,
        "a/cards",
        "Cards overview",
        "Keep each limit current.",
    )
    .await;
    seed(fixture, "b/middle", "Preliminary", "Unclear notes").await;
    seed(fixture, "c/friday", "Schedule", "Every Friday.").await;
    let state = released(fixture, None, None);
    let found = pages(&state, &fixture.person, "company card limits fridge", None).await;
    assert_eq!(
        found,
        [(
            "a/cards".to_owned(),
            Some("Keep each limit current.".to_owned())
        )]
    );
}

async fn assert_best_passage(fixture: &Fixture) {
    fixture.space().await;
    let content = "We are paid on the monthly pay day, before the weekend.\n\
                   Payslips appear in the HR tool two days earlier.";
    seed(fixture, "a/payslips", "When payslips appear", content).await;
    seed(fixture, "b/noon", "Notes", "We are out before noon.").await;
    seed(fixture, "c/nine", "Notes", "We are full before nine.").await;
    let state = released(fixture, None, Some(1));
    let found = pages(
        &state,
        &fixture.person,
        "When do payslips appear before we are paid?",
        None,
    )
    .await;
    assert_eq!(
        found,
        [(
            "a/payslips".to_owned(),
            Some("Payslips appear in the HR tool two days earlier.".to_owned())
        )]
    );
}

async fn assert_common_words_skipped(fixture: &Fixture) {
    fixture.space().await;
    for (name, summary, content) in [
        ("a/kettle", "The kettle", "Body"),
        ("b/door", "The door", "Body"),
        ("c/lights", "The lights", "Body"),
        ("d/boiler", "The boiler", "Check the valve."),
    ] {
        seed(fixture, name, summary, content).await;
    }
    let state = released(fixture, None, Some(4));
    assert_eq!(
        pages(&state, &fixture.person, "the boiler", None).await,
        [("d/boiler".to_owned(), None)]
    );
    assert!(
        pages(&state, &fixture.person, "the sauna", None)
            .await
            .is_empty()
    );
    assert_eq!(pages(&state, &fixture.person, "the", None).await.len(), 4);
}

async fn assert_common_words_skip_hidden(fixture: &Fixture) {
    fixture.space().await;
    seed(fixture, "a/boiler", "The boiler", "Body").await;
    seed(fixture, "b/sink", "The sink", "Body").await;
    let hidden = seed(fixture, "c/hidden", "Boiler room", "Body").await;
    let state = released(fixture, Some(hidden.id), Some(2));
    assert_eq!(
        pages(&state, &fixture.person, "the boiler", None).await,
        [("a/boiler".to_owned(), None)]
    );
}

async fn assert_unreadable_left_out(fixture: &Fixture) {
    fixture.space().await;
    let hidden = seed(fixture, "a/hidden", "Refund secrets", "Refund").await;
    seed(fixture, "b/open", "Notes", "Refund").await;
    let state = released(fixture, Some(hidden.id), None);
    let found = pages(&state, &fixture.person, "refund", None).await;
    assert_eq!(found, [("b/open".to_owned(), Some("Refund".to_owned()))]);

    let root = folder_page(&state, &fixture.person, None, None).await;
    assert_eq!(item_paths(&root), ["b/"]);
    assert_eq!(root.next_cursor, None);

    let hidden_folder = folder_page(&state, &fixture.person, Some("a"), None).await;
    assert!(hidden_folder.items.is_empty());
    assert_eq!(hidden_folder.next_cursor, None);

    let open_folder = folder_page(&state, &fixture.person, Some("b"), None).await;
    assert_eq!(item_paths(&open_folder), ["b/open"]);
    assert_eq!(open_folder.next_cursor, None);
}

async fn assert_mixed_folder_kept(fixture: &Fixture) {
    fixture.space().await;
    let refused = seed(fixture, "deploy/first", "Secret", "Body").await;
    seed(fixture, "deploy/deep/open", "Open", "Body").await;
    seed(fixture, "z.md", "Last", "Body").await;
    let state = released(fixture, Some(refused.id), None);

    let first = folder_page(&state, &fixture.agent, None, None).await;
    assert_eq!(item_paths(&first), ["deploy/"]);
    assert!(first.next_cursor.is_some());
    let second = folder_page(&state, &fixture.agent, None, first.next_cursor).await;
    assert_eq!(item_paths(&second), ["z.md"]);
    assert_eq!(second.next_cursor, None);

    let deploy = folder_page(&state, &fixture.agent, Some("deploy"), None).await;
    assert_eq!(item_paths(&deploy), ["deploy/deep/"]);
    assert_eq!(deploy.next_cursor, None);

    let deep = folder_page(&state, &fixture.agent, Some("deploy/deep"), None).await;
    assert_eq!(item_paths(&deep), ["deploy/deep/open"]);
    assert_eq!(deep.next_cursor, None);
}

async fn seed(fixture: &Fixture, name: &str, summary: &str, content: &str) -> KnowledgeEntry {
    create(&fixture.state, &fixture.person, name, summary, content)
        .await
        .unwrap()
}

/// A state with Knowledge search released, whose Host refuses to show `hidden`.
fn released(fixture: &Fixture, hidden: Option<String>, min_entries: Option<usize>) -> LibraryState {
    let mut gates = Gates {
        surfaces: vec![KNOWLEDGE_SEARCH_SURFACE],
        ..Gates::default()
    };
    if let Some(entries) = min_entries {
        let mut core = Settings::default();
        core.knowledge_common_word_entries = NonZeroUsize::new(entries).unwrap();
        gates.core = Some(core);
    }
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

async fn folder_page(
    state: &LibraryState,
    caller: &Caller,
    prefix: Option<&str>,
    cursor: Option<String>,
) -> Page<KnowledgeListItem> {
    let filters = KnowledgeFilters::new(prefix.map(str::to_owned), None).unwrap();
    let options = PageOptions::builder()
        .page_size(1_u64)
        .cursor(cursor)
        .build();
    list_knowledge(state, caller, SPACE, options, filters)
        .await
        .unwrap()
}

fn item_paths(page: &Page<KnowledgeListItem>) -> Vec<&str> {
    page.items.iter().map(|item| item.path.as_str()).collect()
}
