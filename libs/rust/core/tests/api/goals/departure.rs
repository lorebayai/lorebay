use crate::helpers;
use std::slice::from_ref;
use std::sync::Arc;

use lorebay_core::{
    AskQuestion, Caller, Event, LibraryState, NotificationObjectKind, NotificationReadCandidate,
    NotificationReadDecision, RemovalConfirmation, SpaceRole, SpaceRoleCapError, SpaceRoleCapInput,
    TenantKind, ask_question, change_space_role_cap, get_goal, read_notifications_in,
    read_person_request, read_space, read_space_member, remove_person, remove_person_as,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{databases, input, member, set};
use crate::helpers::{Fixture, Gates, SPACE, TestCallerResolver, state, uid, wait_for_events};

const CODE: &str = "goal.owner_required";
const DETAIL: &str = "This change would leave a goal without an eligible owner. Arrange an Owner or Admin in the space first.";

#[tokio::test]
async fn last_owner_goal_refuses_org_departure_and_removal_atomically() {
    databases(async |f| {
        f.space().await;
        let reader = member(f, "bob", SpaceRole::Contributor).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let request = question(f, &f.agent, &f.person).await;
        let before = snapshot(f, &reader, &f.person, &request, &goal.key).await;
        for mode in ["host", "leave", "remove"] {
            let error = f
                .state
                .run_write(async |write| match mode {
                    "host" => remove_person(write, &f.person.tenant_id, f.person.person_id()).await,
                    "leave" => remove_person_as(write, &f.person, f.person.person_id()).await,
                    _ => remove_person_as(write, &reader, f.person.person_id()).await,
                })
                .await
                .unwrap_err();
            assert_eq!(
                snapshot(f, &reader, &f.person, &request, &goal.key).await,
                before
            );
            assert_eq!(error.code(), CODE, "{mode}: {error}");
            assert_eq!(error.to_string(), DETAIL);
        }
    })
    .await;
}

#[tokio::test]
async fn role_cap_preview_lists_goal_that_passes_to_owner() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let goal = set(f, &bob, SPACE, input()).await.unwrap();
        let listed = previewed_goals(&f.state, &bob).await;
        assert_eq!(
            listed,
            Some(vec![(goal.key.clone(), f.person.person_id().to_owned())])
        );
    })
    .await;
}

#[tokio::test]
async fn role_cap_preview_skips_promoted_admin_whose_account_is_being_deleted() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Admin).await;
        let carol = member(f, "carol", SpaceRole::Admin).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let state = deleting_state(f, &bob);
        let listed = previewed_goals(&state, &f.person).await;
        change_cap(&state, &f.person, SpaceRole::Viewer, true)
            .await
            .unwrap();
        let passed = get_goal(&state, &carol, SPACE, &goal.key, None)
            .await
            .unwrap();
        assert_eq!(listed, Some(vec![(goal.key, carol.person_id().to_owned())]));
        assert_eq!(passed.goal.owner.id.to_string(), carol.person_id());
    })
    .await;
}

#[tokio::test]
async fn contributor_sets_ownerless_goal_but_cannot_abandon_it() {
    databases(async |f| {
        f.space().await;
        let owner = member(f, "bob", SpaceRole::Contributor).await;
        f.state
            .run_write(async |write| {
                remove_person(write, &f.person.tenant_id, f.person.person_id()).await
            })
            .await
            .unwrap();
        let goal = set(f, &owner, SPACE, input()).await.unwrap();
        assert_eq!(goal.owner.id.to_string(), owner.person_id());
        let agent = f.agent_named(&owner, "Scribe").await;
        let request = question(f, &agent, &owner).await;
        let before = snapshot(f, &owner, &owner, &request, &goal.key).await;
        let error = cap(f, &owner, SpaceRole::Viewer).await.unwrap_err();
        assert_problem(error);
        let error = f
            .state
            .run_write(async |write| remove_person_as(write, &owner, owner.person_id()).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), CODE);
        assert_eq!(
            snapshot(f, &owner, &owner, &request, &goal.key).await,
            before
        );
    })
    .await;
}

/// The fixture's state under a Host that is deleting `person`'s account.
fn deleting_state(f: &Fixture, person: &Caller) -> LibraryState {
    let mut resolver = TestCallerResolver::default();
    resolver.deleting.push(person.person_id().parse().unwrap());
    let gates = Gates {
        caller: Some(Arc::new(resolver)),
        ..Gates::default()
    };
    state(f.database.clone(), gates)
}

async fn previewed_goals(state: &LibraryState, person: &Caller) -> Option<Vec<(String, String)>> {
    let refused = change_cap(state, person, SpaceRole::Viewer, false).await;
    let Err(SpaceRoleCapError::Preview(preview)) = refused else {
        return None;
    };
    let goals = preview.spaces.iter().flat_map(|space| &space.goals);
    let listed = goals.map(|goal| (goal.key.clone(), goal.recipient.id.clone()));
    Some(listed.collect())
}

async fn question(f: &Fixture, agent: &Caller, owner: &Caller) -> String {
    f.state
        .run_write(async |write| {
            ask_question(
                write,
                agent,
                SPACE,
                AskQuestion::builder()
                    .to(owner.person_id())
                    .question("Can we proceed?")
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id
}

async fn snapshot(
    f: &Fixture,
    reader: &Caller,
    owner: &Caller,
    request: &str,
    goal: &str,
) -> Value {
    let member = read_space_member(&f.state, reader, SPACE, owner.person_id())
        .await
        .unwrap();
    let space = read_space(&f.state, owner, SPACE).await.unwrap();
    json!({
        "member": {"role": member.role, "cap": member.space_role_cap, "effective": space.role},
        "goal": get_goal(&f.state, reader, SPACE, goal, None).await.unwrap(),
        "request": read_person_request(&f.state, reader, SPACE, request).await.unwrap(),
    })
}

async fn cap(f: &Fixture, person: &Caller, role: SpaceRole) -> Result<(), SpaceRoleCapError> {
    change_cap(&f.state, person, role, true).await
}

async fn change_cap(
    state: &LibraryState,
    person: &Caller,
    role: SpaceRole,
    confirm: bool,
) -> Result<(), SpaceRoleCapError> {
    let input = SpaceRoleCapInput::new(Some(role), "Team policy").unwrap();
    state
        .run_write(async |write| {
            if confirm {
                helpers::confirm_change_space_role_cap(
                    write,
                    (&person.tenant_id, TenantKind::Org, person.person_id()),
                    None,
                    input,
                )
                .await
            } else {
                change_space_role_cap(
                    write,
                    &person.tenant_id,
                    TenantKind::Org,
                    person.person_id(),
                    None,
                    input,
                    RemovalConfirmation::Preview,
                )
                .await
            }
        })
        .await
        .map(|_| ())
}

fn assert_problem(error: SpaceRoleCapError) {
    let problem = error.problem().unwrap();
    assert_eq!(problem.code.code, CODE);
    assert_eq!(problem.code.status, 409);
    assert_eq!(problem.code.exit_code, 1);
    assert_eq!(problem.detail, DETAIL);
}

#[tokio::test]
async fn read_notifications_denies_org_removed_transfer_after_leaving_space() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Owner).await;
        let ren = member(f, "ren", SpaceRole::Contributor).await;
        question(f, &f.agent, &ren).await;
        f.state
            .run_write(async |write| remove_person_as(write, &f.person, ren.person_id()).await)
            .await
            .unwrap();
        let ev = removed_transfer_event(f).await;
        let to = ev.metadata["passed_requests"][0]["to"].as_str().unwrap();
        let (recipient, actor) = if to == bob.person_id() {
            (&bob, &f.person)
        } else {
            (&f.person, &bob)
        };
        let space_id = ev.refs.space_id.unwrap();
        let cand = NotificationReadCandidate::builder()
            .id(Uuid::now_v7())
            .agent_id(None)
            .event_id(Some(ev.id))
            .kind(NotificationObjectKind::Notice)
            .refs(vec![("space".into(), space_id)])
            .space_id(Some(space_id))
            .type_key("spaces.removed")
            .build();
        let before = read_transfer_decision(f, recipient.person_id(), &cand).await;
        assert!(matches!(
            before,
            Some(NotificationReadDecision::Ready { .. })
        ));
        helpers::remove_space_member_confirmed(&f.state, actor, SPACE, recipient.person_id())
            .await
            .unwrap();
        let after = read_transfer_decision(f, recipient.person_id(), &cand).await;
        assert_eq!(after, Some(NotificationReadDecision::Denied));
    })
    .await;
}

async fn removed_transfer_event(f: &Fixture) -> Event {
    let is_removed = |ev: &Event| {
        ev.kind == "member.removed"
            && ev.metadata.get("cause").and_then(Value::as_str) == Some("person_removed")
    };
    let events = wait_for_events(&f.database, 1, is_removed).await.unwrap();
    events.into_iter().find(is_removed).unwrap()
}

async fn read_transfer_decision(
    f: &Fixture,
    person_id: &str,
    cand: &NotificationReadCandidate,
) -> Option<NotificationReadDecision> {
    let mut decisions = read_notifications_in(
        &f.database,
        Some(uid(&f.person.tenant_id)),
        Some(uid(person_id)),
        from_ref(cand),
    )
    .await
    .unwrap();
    decisions.remove(&cand.id)
}
