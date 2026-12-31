use super::helpers::{Gates, RefuseRead};
use lorebay_core::read_space;
use lorebay_core::{
    ActorChannel, AgentIdentity, Caller, KnowledgeTarget, NewKnowledgeEntry, NewSpace,
    PersonRequestContent, PersonRequestRejection, PersonRequestSource, RemovalConfirmation,
    SearchError, SearchKind, SearchQuery, SearchResults, SpaceAccessError, SpaceVisibility,
    TaskChanges, VersionedKnowledgeTarget, archive_space, change_task, create_knowledge_entry,
    create_space, delete_knowledge_entry, delete_space, delete_task, read_person_request,
    reject_person_request, remove_space_member, search_records, submit_person_requests,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use std::sync::Arc;
use uuid::Uuid;

use super::helpers::{
    Fixture, SPACE, TestCallerResolver, new_task_in_space, org_member, target, title,
    with_postgres, with_sqlite,
};

#[tokio::test]
async fn search_records_puts_the_current_spaces_exact_key_first() {
    both(assert_key_order).await;
}

#[tokio::test]
async fn search_records_narrows_by_namespace_id() {
    both(assert_namespace_id).await;
}

#[tokio::test]
async fn search_records_does_not_find_a_proposed_entry() {
    both(assert_proposed_not_found).await;
}

#[tokio::test]
async fn search_records_leaves_out_spaces_the_caller_cannot_open() {
    both(assert_unjoined_spaces).await;
}

#[tokio::test]
async fn search_records_hides_a_space_and_its_records_from_a_removed_person() {
    both(assert_removed_person).await;
}

#[tokio::test]
async fn search_records_finds_nothing_in_a_deleted_space_before_its_purge() {
    both(assert_deleted_space).await;
}

#[tokio::test]
async fn search_records_limits_an_agent_to_its_sponsors_spaces() {
    both(assert_agent_spaces).await;
}

#[tokio::test]
async fn a_tasks_stored_name_follows_its_rename_and_deletion() {
    with_postgres(assert_task_followed).await;
    with_sqlite(async |fixture, _| assert_task_followed(fixture).await).await;
}

#[tokio::test]
async fn removing_knowledge_deletes_its_stored_name() {
    with_postgres(assert_knowledge_removed).await;
    with_sqlite(async |fixture, _| assert_knowledge_removed(fixture).await).await;
}

#[tokio::test]
async fn a_declined_create_proposal_leaves_no_stored_name() {
    with_postgres(assert_proposal_declined).await;
    with_sqlite(async |fixture, _| assert_proposal_declined(fixture).await).await;
}

async fn both(run: impl AsyncFn(&Fixture)) {
    with_postgres(&run).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

async fn assert_key_order(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Ops", SpaceVisibility::Open).await;
    fixture.task("Refunds batch").await;
    task_in(fixture, "ops", "Vendor refunds").await;
    let person = &fixture.person;
    assert_eq!(
        found(fixture, person, "t1", Some("ops")).await,
        ["Task Vendor refunds @ops", "Task Refunds batch @team"]
    );
    assert_eq!(
        found(fixture, person, "T-1", Some(SPACE)).await,
        ["Task Refunds batch @team", "Task Vendor refunds @ops"]
    );
    for narrowed in ["ops#T-1", "team/ops#T 1"] {
        assert_eq!(
            found(fixture, person, narrowed, None).await,
            ["Task Vendor refunds @ops"],
            "{narrowed}"
        );
    }
    assert!(
        found(fixture, person, "other/ops#T-1", None)
            .await
            .is_empty()
    );
}

async fn assert_namespace_id(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Refunds batch").await;
    let narrowed = format!("{}/team#T-1", fixture.person.tenant_id);
    assert_eq!(
        found(fixture, &fixture.person, &narrowed, None).await,
        ["Task Refunds batch @team"]
    );
}

async fn assert_proposed_not_found(fixture: &Fixture) {
    fixture.space().await;
    let content = PersonRequestContent::Create {
        entry: guide(),
        rationale: Some("Improve the guide".to_owned()),
    };
    fixture
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_requests(write, &fixture.agent, source, vec![content]).await
        })
        .await
        .unwrap();
    for typed in ["guide", "K-1"] {
        assert!(
            found(fixture, &fixture.person, typed, None)
                .await
                .is_empty(),
            "{typed}"
        );
    }
    let request = search(fixture, &fixture.person, "R-1", None).await;
    assert_eq!(request.groups[0].kind, SearchKind::Request);
    assert_eq!(request.groups[0].items[0].key.as_deref(), Some("R-1"));
    let link = request.groups[0].items[0].short_link.as_deref();
    assert!(link.is_some_and(|link| link.contains("/r/")), "{link:?}");
}

async fn assert_unjoined_spaces(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Secret", SpaceVisibility::Private).await;
    fixture.task("Refunds").await;
    task_in(fixture, "secret", "Secret refunds").await;
    let outsider = member(fixture, &[]).await;
    for typed in ["secret", "refunds", "T-1", "refudns"] {
        assert!(
            found(fixture, &outsider, typed, None).await.is_empty(),
            "{typed}"
        );
    }
    assert_eq!(
        found(fixture, &outsider, "team", None).await,
        ["Space Team @team"]
    );
    for typed in [" ", "ref\0unds"] {
        let query = SearchQuery::builder().q(typed).build();
        let answer = search_records(&fixture.state, &outsider, &query).await;
        assert!(
            matches!(answer, Err(SearchError::InvalidQuery)),
            "{typed:?}"
        );
    }
    for space in ["secret", "te\0am"] {
        let query = SearchQuery::builder()
            .q("team")
            .space(Some(space.to_owned()))
            .build();
        let answer = search_records(&fixture.state, &outsider, &query).await;
        assert!(
            matches!(answer, Err(SearchError::Access(SpaceAccessError::NotFound))),
            "{space:?}"
        );
    }
}

async fn assert_removed_person(fixture: &Fixture) {
    fixture.space().await;
    fixture.task("Refunds").await;
    let removed = member(fixture, &[SPACE]).await;
    assert_eq!(
        found(fixture, &removed, "refunds", None).await,
        ["Task Refunds @team"]
    );
    remove_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();
    for typed in ["refunds", "T-1", "team"] {
        assert!(
            found(fixture, &removed, typed, None).await.is_empty(),
            "{typed}"
        );
    }
}

async fn assert_deleted_space(fixture: &Fixture) {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    add_space(fixture, owner, "Ops", SpaceVisibility::Open).await;
    task_in(fixture, "ops", "Vendor refunds").await;
    archive_space(state, owner, "ops", true).await.unwrap();
    let archived = search(fixture, owner, "vendor", None).await;
    assert!(archived.groups[0].items[0].space_archived);
    delete_space(state, owner, "ops", true, Some("Ops"))
        .await
        .unwrap();
    for typed in ["vendor", "T-1", "ops", "vednor"] {
        assert!(
            found(fixture, owner, typed, None).await.is_empty(),
            "{typed}"
        );
    }
}

async fn assert_agent_spaces(fixture: &Fixture) {
    fixture.space().await;
    add_space(fixture, &fixture.person, "Ops", SpaceVisibility::Open).await;
    fixture.task("Refunds").await;
    task_in(fixture, "ops", "Vendor refunds").await;
    assert_eq!(
        found(fixture, &fixture.agent, "refunds", None).await,
        ["Task Refunds @team"]
    );
    assert!(found(fixture, &fixture.agent, "ops", None).await.is_empty());
}

async fn add_space(
    fixture: &Fixture,
    owner: &Caller,
    name: &str,
    visibility: SpaceVisibility,
) -> String {
    let input = NewSpace::new(name.to_owned(), None)
        .unwrap()
        .with_visibility(visibility);
    fixture
        .state
        .run_write(async |write| create_space(write, owner, input).await)
        .await
        .unwrap()
        .0
        .id
}

// Only agents create tasks, and `fixture.agent` stays in `team` alone.
async fn task_in(fixture: &Fixture, space: &str, name: &str) {
    let writer = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: format!("{space}-writer"),
        }),
        ..fixture.agent.clone()
    };
    fixture.join_agent(&writer, space).await;
    new_task_in_space(&fixture.state, &writer, space, name).await;
}

async fn member(fixture: &Fixture, spaces: &[&str]) -> Caller {
    let resolver = TestCallerResolver::default();
    org_member(&fixture.state, &resolver, &fixture.person, "bob", spaces)
        .await
        .0
}

async fn search(fixture: &Fixture, caller: &Caller, q: &str, space: Option<&str>) -> SearchResults {
    let query = SearchQuery::builder()
        .q(q)
        .space(space.map(str::to_owned))
        .build();
    search_records(&fixture.state, caller, &query)
        .await
        .unwrap()
}

async fn found(fixture: &Fixture, caller: &Caller, q: &str, space: Option<&str>) -> Vec<String> {
    search(fixture, caller, q, space)
        .await
        .groups
        .into_iter()
        .flat_map(|group| group.items)
        .map(|hit| format!("{:?} {} @{}", hit.kind, hit.name, hit.space.slug))
        .collect()
}

async fn assert_task_followed(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Refunds").await;
    let changes = TaskChanges::builder()
        .title(Some(title("Vendor payouts")))
        .build();
    fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(&task), changes).await)
        .await
        .unwrap();
    let names = stored_names(fixture, "task").await;
    assert_eq!(names, ["\nt 1\nvendor payouts\n"]);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap();
    assert!(stored_names(fixture, "task").await.is_empty());
}

async fn assert_knowledge_removed(fixture: &Fixture) {
    fixture.space().await;
    let entry = guide();
    fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await
        .unwrap();
    let names = stored_names(fixture, "knowledge").await;
    assert_eq!(names, ["\nk 1\nguide\nguide\n"]);
    let removed = KnowledgeTarget::from_reference("K-1".to_owned()).unwrap();
    let removed = VersionedKnowledgeTarget::new(removed, 1).unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, removed).await
        })
        .await
        .unwrap();
    assert!(stored_names(fixture, "knowledge").await.is_empty());
}

async fn assert_proposal_declined(fixture: &Fixture) {
    fixture.space().await;
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let content = PersonRequestContent::Create {
        entry: guide(),
        rationale: Some("Improve the guide".to_owned()),
    };
    let submitted = fixture
        .state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_requests(write, &fixture.agent, source, vec![content]).await
        })
        .await
        .unwrap()
        .remove(0);
    let key = submitted.person_request.details.key.as_deref().unwrap();
    let request = read_person_request(&fixture.state, &owner, SPACE, key)
        .await
        .unwrap();
    let hash = request.details.proposals[0].hash.clone();
    let proposal = &submitted.proposal_ids[0];
    let rejection = PersonRequestRejection::new(hash, None, None, None).unwrap();
    fixture
        .state
        .run_write(async |write| {
            reject_person_request(write, &owner, SPACE, proposal, rejection).await
        })
        .await
        .unwrap();
    assert!(stored_names(fixture, "knowledge").await.is_empty());
}

fn guide() -> NewKnowledgeEntry {
    NewKnowledgeEntry::new(
        "Guide".to_owned(),
        None,
        "Summary".to_owned(),
        "Body".to_owned(),
    )
    .unwrap()
}

// No read returns a stored name, and only the table shows text a write left behind.
async fn stored_names(fixture: &Fixture, kind: &str) -> Vec<String> {
    let query = Query::select()
        .column(Alias::new("name"))
        .from(Alias::new("space_search_name"))
        .and_where(Expr::col(Alias::new("kind")).eq(kind))
        .to_owned();
    let rows = fixture.database.query_all(&query).await.unwrap();
    rows.iter()
        .map(|row| row.try_get("", "name").unwrap())
        .collect()
}

#[tokio::test]
async fn search_records_omits_a_task_denied_by_host_policy() {
    both(async |fixture| {
        fixture.space().await;
        let space = read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap();
        fixture.task("Refunds").await;
        let query = SearchQuery::builder().q("refunds").build();
        let visible = search_records(&fixture.state, &fixture.person, &query)
            .await
            .unwrap();
        assert!(visible.groups.iter().any(|group| !group.items.is_empty()));
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_task",
                space_id: Some(space.id),
            })),
            ..Gates::default()
        });

        let denied = search_records(&state, &fixture.person, &query)
            .await
            .unwrap();

        assert!(
            denied
                .groups
                .iter()
                .all(|group| group.items.is_empty() && !group.more)
        );
    })
    .await;
}

#[tokio::test]
async fn erasing_a_task_title_keeps_its_numeric_search_key() {
    both(async |fixture| {
        fixture.space().await;
        // 32 is never a day-of-month in the erasure marker date.
        for number in 1..=31 {
            fixture.task(&format!("Other {number}")).await;
        }
        let target = fixture.task("Private title").await;
        assert_eq!(target.key, "T-32");
        let record =
            lorebay_core::resolve_operator_record(&fixture.database, target.task_id.expose())
                .await
                .unwrap();
        let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
        fixture
            .state
            .run_write(async |write| {
                lorebay_core::erase_record_field(write, &record, "title", now).await
            })
            .await
            .unwrap();
        for q in ["32", "erased"] {
            let hits = search(fixture, &fixture.person, q, None).await;
            let item = hits
                .groups
                .iter()
                .flat_map(|group| &group.items)
                .find(|item| item.key.as_deref() == Some("T-32"));
            assert!(item.is_some(), "expected T-32 for query {q:?}: {hits:?}");
        }
        assert!(
            found(fixture, &fixture.person, "Private", None)
                .await
                .is_empty()
        );
    })
    .await;
}
