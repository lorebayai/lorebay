use lorebay_core::{
    ActorChannel, Caller, KnowledgeTarget, NewKnowledgeEntry, PersonRequestContent,
    PersonRequestRejection, PersonRequestSource, TaskChanges, VersionedKnowledgeTarget,
    change_task, create_knowledge_entry, delete_knowledge_entry, delete_task, read_person_request,
    reject_person_request, submit_person_requests,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};

use super::helpers::{Fixture, SPACE, target, title, with_postgres, with_sqlite};

#[tokio::test]
async fn renaming_a_task_replaces_its_stored_name() {
    with_postgres(assert_renamed).await;
    with_sqlite(async |fixture, _| assert_renamed(fixture).await).await;
}

#[tokio::test]
async fn deleting_a_task_deletes_its_stored_name() {
    with_postgres(assert_task_deleted).await;
    with_sqlite(async |fixture, _| assert_task_deleted(fixture).await).await;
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

async fn assert_renamed(fixture: &Fixture) {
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
}

async fn assert_task_deleted(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Refunds").await;
    assert_eq!(stored_names(fixture, "task").await, ["\nt 1\nrefunds\n"]);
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
