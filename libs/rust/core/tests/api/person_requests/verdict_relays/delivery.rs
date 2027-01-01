use lorebay_core::{LibraryState, ReviewerRef, claim_task};

use super::super::super::helpers::{change_space_member_role, wait_for_events};
use super::*;

#[tokio::test]
async fn finish_routes_redone_results_and_delivers_when_nobody_can_review() {
    with_sqlite(async |fixture, _| review_delivery(fixture).await).await;
    with_postgres(review_delivery).await;
}

async fn review_delivery(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let reviewer = person(fixture, "rhea").await.unwrap();
    member(fixture, "rhea", SpaceRole::Contributor)
        .await
        .unwrap();
    let lead = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Admin).await.unwrap();

    let named = Some(ReviewerRef::Id(lead.person_id().to_owned()));
    let redo = redo_result(&state, (&maker, &reviewer), "Revise the rollout", named).await;
    assert_waiter(&redo, &reviewer);
    assert!(
        redo.reviewer_note
            .unwrap()
            .contains("sent the last version back")
    );

    let original = finish_reviewed(&state, &maker, "Add support notes", false).await;
    let id = original.read.task.task_id.expose();
    relay_return(&state, &reviewer, id, 0, None).await;
    change_space_member_role(&state, &fixture.person, SPACE, "rhea", SpaceRole::Viewer)
        .await
        .unwrap();
    let redo = finish_next(&state, &maker, id, None).await;
    assert_waiter(&redo, &lead);

    change_space_member_role(&state, &fixture.person, SPACE, "sam", SpaceRole::Viewer)
        .await
        .unwrap();
    sole_owner_delivery(fixture, &state, &maker).await;
}

async fn sole_owner_delivery(fixture: &Fixture, state: &LibraryState, maker: &Caller) {
    let delivered = finish_reviewed(state, maker, "Prepare the launch summary", true).await;
    let task = &delivered.read.task;
    let owner = &fixture.person;
    assert!(task.review_request.is_none());
    assert_eq!(
        task.review_words,
        Some(format!("Delivered to {}", task.person))
    );
    assert_eq!(
        task.review_reason.as_deref(),
        Some("No one else can review here yet")
    );
    let matches = |event: &lorebay_core::Event| {
        event.kind == "task.finished"
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_deref())
                == Some(task.key.as_str())
    };
    let events = wait_for_events(&fixture.database, 1, matches)
        .await
        .unwrap();
    let delivery = events.iter().find(|event| matches(event)).unwrap();
    assert_eq!(
        delivery.recipients,
        [Uuid::parse_str(owner.person_id()).unwrap()]
    );

    let id = task.task_id.expose();
    let accepted = relay_accept(state, owner, id, None).await;
    assert!(accepted.verdict.own_party);
    assert_eq!(accepted.verdict.by.id, owner.person_id());
    assert!(accepted.verdict.words.contains("own agent's work"));
    relay_return(state, owner, id, accepted.review_revision, None).await;
    let redo = finish_next(state, maker, id, None).await;
    assert_waiter(&redo, owner);
}

async fn redo_result(
    state: &LibraryState,
    (maker, returner): (&Caller, &Caller),
    title: &str,
    named: Option<ReviewerRef>,
) -> TaskWrite {
    let original = finish_reviewed(state, maker, title, false).await;
    let id = original.read.task.task_id.expose();
    relay_return(state, returner, id, 0, None).await;
    finish_next(state, maker, id, named).await
}

pub(super) async fn finish_next(
    state: &LibraryState,
    maker: &Caller,
    id: &str,
    named: Option<ReviewerRef>,
) -> TaskWrite {
    state
        .run_write(async |write| claim_task(write, maker, task_target(id)).await)
        .await
        .unwrap();
    let mut input = finish_input("Changes addressed", false);
    input.review = None;
    input.reviewer = named;
    state
        .run_write(async |write| finish_task(write, maker, task_target(id), input).await)
        .await
        .unwrap()
}

fn assert_waiter(task: &TaskWrite, reviewer: &Caller) {
    let request = task
        .read
        .task
        .review_request
        .as_ref()
        .unwrap()
        .expect_full();
    assert_eq!(request.waits_on.as_ref().unwrap().id, reviewer.person_id());
}
