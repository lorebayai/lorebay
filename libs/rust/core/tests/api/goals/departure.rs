use lorebay_core::{
    AskQuestion, Caller, SpaceMemberError, SpaceRole, SpaceRoleCapError, SpaceRoleCapInput,
    TenantKind, archive_space, ask_question, change_space_role_cap, get_goal, read_person_request,
    read_space, read_space_member, remove_person, remove_person_as, remove_space_member,
};
use serde_json::{Value, json};

use super::{databases, input, member, set};
use crate::helpers::{Fixture, SPACE, change_space_member_role};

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
async fn last_owner_goal_refuses_viewer_cap_atomically() {
    databases(async |f| {
        f.space().await;
        let reader = member(f, "bob", SpaceRole::Contributor).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let request = question(f, &f.agent, &f.person).await;
        for archived in [false, true] {
            if archived {
                archive_space(&f.state, &f.person, SPACE, true)
                    .await
                    .unwrap();
            }
            let before = snapshot(f, &reader, &f.person, &request, &goal.key).await;
            let error = cap(f, &f.person, SpaceRole::Viewer).await.unwrap_err();
            assert_eq!(
                snapshot(f, &reader, &f.person, &request, &goal.key).await,
                before
            );
            assert_problem(error);
        }
    })
    .await;
}

#[tokio::test]
async fn ownerless_goal_refuses_member_leaving_and_viewer_demotion_atomically() {
    databases(async |f| {
        f.space().await;
        cap(f, &f.person, SpaceRole::Admin).await.unwrap();
        let owner = member(f, "bob", SpaceRole::Admin).await;
        let goal = set(f, &owner, SPACE, input()).await.unwrap();
        let request = question(f, &f.agent, &owner).await;
        let before = snapshot(f, &f.person, &owner, &request, &goal.key).await;
        let changed =
            change_space_member_role(&f.state, &f.person, SPACE, "bob", SpaceRole::Viewer)
                .await
                .unwrap_err();
        assert_member_problem(changed);
        assert_eq!(
            snapshot(f, &f.person, &owner, &request, &goal.key).await,
            before
        );
        let removed = remove_space_member(
            &f.state,
            &owner,
            SPACE,
            "bob",
            lorebay_core::RemovalConfirmation::Confirmed,
        )
        .await
        .unwrap_err();
        assert_member_problem(removed);
        assert_eq!(
            snapshot(f, &f.person, &owner, &request, &goal.key).await,
            before
        );
    })
    .await;
}

#[tokio::test]
async fn role_cap_preview_lists_goal_that_passes_to_owner() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let goal = set(f, &bob, SPACE, input()).await.unwrap();
        let listed = previewed_goals(f, &bob).await;
        assert_eq!(
            listed,
            [(goal.key.clone(), f.person.person_id().to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn role_cap_preview_names_promoted_admin_when_last_owner_holds_goal() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Admin).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let listed = previewed_goals(f, &f.person).await;
        assert_eq!(listed, [(goal.key.clone(), bob.person_id().to_owned())]);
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

async fn previewed_goals(f: &Fixture, person: &Caller) -> Vec<(String, String)> {
    let cap = SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policy").unwrap();
    let (tenant, id) = (&person.tenant_id, person.person_id());
    let refused = f
        .state
        .run_write(async |write| {
            change_space_role_cap(write, tenant, TenantKind::Org, id, cap, false).await
        })
        .await;
    let Err(SpaceRoleCapError::Preview(preview)) = refused else {
        panic!("{refused:?}");
    };
    let goals = preview.spaces.iter().flat_map(|space| &space.goals);
    goals
        .map(|goal| (goal.key.clone(), goal.recipient.id.clone()))
        .collect()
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
    f.state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &person.tenant_id,
                TenantKind::Org,
                person.person_id(),
                SpaceRoleCapInput::new(Some(role), "Team policy").unwrap(),
                true,
            )
            .await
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

fn assert_member_problem(error: SpaceMemberError) {
    let problem = match error {
        SpaceMemberError::Access(error) => error.problem(),
        _ => None,
    }
    .unwrap();
    assert_eq!(problem.code.code, CODE);
    assert_eq!(problem.detail, DETAIL);
}
