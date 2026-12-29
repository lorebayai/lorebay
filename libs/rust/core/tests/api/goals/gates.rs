use lorebay_core::{
    AskApproval, AskedRequest, GoalGateChanges, GoalGateEdit, PersonRequest, PersonRequestError,
    PersonRequestStatus, RequestApproval, RequestWords, approve_request, ask_approval,
    change_goal_gates, read_person_request,
};

use super::*;
use crate::catch_up::shared_channel_state;
use crate::helpers::{browser, change_space_member_role};
use crate::request_reads::RequestReadExt;

async fn setup(f: &Fixture) -> Caller {
    f.space().await;
    let decider = member(f, "morgan", SpaceRole::Contributor).await;
    let mut goal = input();
    goal.gates = [
        "Send the print order",
        "Publish the announcement",
        "Invite the partners",
    ]
    .into_iter()
    .map(|wording| NewGoalGate {
        wording: wording.into(),
        person: decider.person_id.clone(),
    })
    .collect();
    set(f, &f.person, SPACE, goal).await.unwrap();
    decider
}

async fn ask(f: &Fixture, body: Value) -> Result<AskedRequest, PersonRequestError> {
    let input: AskApproval = serde_json::from_value(body).unwrap();
    f.state
        .run_write(async |write| ask_approval(write, &f.agent, SPACE, input).await)
        .await
}

async fn read(f: &Fixture, key: &str) -> PersonRequest {
    read_person_request(&f.state, &f.person, SPACE, key)
        .await
        .unwrap()
}

async fn goal(f: &Fixture) -> Goal {
    get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal
}

#[tokio::test]
async fn ask_approval_under_gate_waits_on_gate_person_with_gate_words() {
    databases(async |f| {
        let decider = setup(f).await;
        let asked = ask(
            f,
            json!({"goal":"G-1", "gate":"1", "action":"Send October print order"}),
        )
        .await
        .unwrap();
        let details = &asked.request.details;
        assert_eq!(details.waits_on.as_ref().unwrap().id, decider.person_id);
        assert!(details.blocking);
        let Some(RequestWords::Approval(words)) = &details.words else {
            panic!("expected Approval words")
        };
        assert_eq!(
            words.gate.as_deref(),
            Some("G-1 · Ask before: 'Send the print order'")
        );
        let read = read(f, details.key.as_deref().unwrap()).await;
        assert_eq!(
            serde_json::to_value(read.details.words).unwrap()["gate"],
            words.gate.as_ref().unwrap().as_str()
        );
        let waiting = goal(f).await.waiting;
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].expect_full().request.id.to_string(), details.id);
        assert_eq!(
            waiting[0].expect_full().waits_on.id.to_string(),
            decider.person_id
        );
    })
    .await;
}

#[tokio::test]
async fn ask_approval_refuses_gate_goal_terms_lack() {
    databases(async |f| {
        setup(f).await;
        let error = ask(
            f,
            json!({"goal":"G-1", "gate":"4", "action":"Send October print order"}),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        let words = error.message().english();
        assert!(words.contains("Send the print order"));
        assert!(words.contains("Publish the announcement"));
        assert!(goal(f).await.waiting.is_empty());
        let left = lorebay_core::list_person_requests(
            &f.state,
            &f.agent,
            SPACE,
            page(),
            lorebay_core::PersonRequestFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert!(left.items.is_empty());
    })
    .await;
}

#[tokio::test]
async fn approve_request_under_gate_opens_only_that_request() {
    databases(async |f| {
        let decider = setup(f).await;
        let first = ask(f, json!({"goal":"G-1", "gate":"1", "action":"Send October print order", "values":[{"name":"Amount", "value":"$1,240"}]})).await.unwrap();
        let second = ask(f, json!({"goal":"G-1", "gate":"1", "action":"Send November print order"})).await.unwrap();
        let other = ask(f, json!({"goal":"G-1", "gate":"2", "action":"Publish launch announcement"})).await.unwrap();
        let key = first.request.details.key.as_deref().unwrap();
        f.state.run_write(async |write| approve_request(write, &browser(&decider), SPACE, key, RequestApproval::default()).await).await.unwrap();
        assert_eq!(read(f, key).await.details.status, PersonRequestStatus::Resolved);
        for asked in [&second, &other] {
            assert_eq!(read(f, asked.request.details.key.as_deref().unwrap()).await.details.status, PersonRequestStatus::Pending);
        }
        let read = goal(f).await;
        let approval = read.terms.gates[0].approvals[0].expect_full();
        assert_eq!(approval.request.key, key);
        assert_eq!(approval.action, "Send October print order");
        assert_eq!(approval.values[0].value, "$1,240");
        assert_eq!(approval.approver.id.to_string(), decider.person_id);
        assert!(read.terms.gates[1].approvals.is_empty());
        assert_shared_approvals(f).await;
    }).await;
}

async fn assert_shared_approvals(f: &Fixture) {
    let shared = shared_channel_state(f);
    let read = get_goal(&shared, &f.agent, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal;
    let approval = serde_json::to_value(&read.terms.gates[0].approvals[0]).unwrap();
    assert!(approval.get("say").is_some());
    for key in ["request", "action", "values"] {
        assert!(approval.get(key).is_none());
    }
    assert_eq!(read.waiting.len(), 2);
    for waiting in read.waiting {
        let notice = serde_json::to_value(waiting).unwrap();
        assert!(notice.get("say").is_some());
        assert!(notice.get("request").is_none());
    }
}

#[tokio::test]
async fn change_goal_gates_stales_waiting_approvals_of_changed_and_removed_gates() {
    databases(async |f| {
        let decider = setup(f).await;
        let task = f.task("Prepare October print order").await;
        let first = ask(f, json!({"goal":"G-1", "gate":"1", "action":"Send October print order", "task_id":task.task_id})).await.unwrap();
        let removed = ask(f, json!({"goal":"G-1", "gate":"2", "action":"Publish launch announcement"})).await.unwrap();
        let kept = ask(f, json!({"goal":"G-1", "gate":"3", "action":"Invite launch partners"})).await.unwrap();
        assert_eq!(f.read(&task).await.task.state, lorebay_core::TaskState::Waiting);
        let changes = GoalGateChanges {
            edit: Some(GoalGateEdit { gate: "1".into(), wording: Some("Send the revised print order".into()), person: None }),
            remove: Some("2".into()),
            ..Default::default()
        };
        f.state.run_write(async |write| change_goal_gates(write, &f.person, SPACE, "G-1", changes).await).await.unwrap();
        for asked in [&first, &removed] {
            assert_eq!(read(f, asked.request.details.key.as_deref().unwrap()).await.details.status, PersonRequestStatus::Stale);
        }
        assert_eq!(read(f, kept.request.details.key.as_deref().unwrap()).await.details.status, PersonRequestStatus::Pending);
        assert_eq!(f.read(&task).await.task.state, lorebay_core::TaskState::Working);
        let key = first.request.details.key.as_deref().unwrap();
        let error = f.state.run_write(async |write| approve_request(write, &browser(&decider), SPACE, key, RequestApproval::default()).await).await.unwrap_err();
        assert_eq!(error.code(), "request.already_stale");
        assert!(error.message().english().contains("gate's wording or person changed"));
    }).await;
}

#[tokio::test]
async fn gate_approval_moves_to_goal_owner_when_gate_person_becomes_viewer() {
    databases(async |f| {
        f.space().await;
        let decider = member(f, "morgan", SpaceRole::Contributor).await;
        let owner = member(f, "taylor", SpaceRole::Admin).await;
        let mut terms = input();
        terms.gates = vec![NewGoalGate {
            wording: "Send the print order".into(),
            person: decider.person_id.clone(),
        }];
        set(f, &owner, SPACE, terms).await.unwrap();
        let asked = ask(
            f,
            json!({"goal":"G-1", "gate":"1", "action":"Send October print order"}),
        )
        .await
        .unwrap();
        assert_eq!(
            asked.request.details.waits_on.as_ref().unwrap().id,
            decider.person_id
        );
        change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
            .await
            .unwrap();
        let moved = read(f, asked.request.details.key.as_deref().unwrap()).await;
        assert_eq!(moved.details.waits_on.unwrap().id, owner.person_id);
    })
    .await;
}

#[tokio::test]
async fn change_goal_gates_keeps_approval_when_only_wording_attribution_changes() {
    databases(async |f| {
        f.space().await;
        let terms = serde_json::from_value(json!({
            "title": "Launch plan",
            "outcome": {"parts": [{"inferred": "The team can use the release"}]},
            "checks": [{"wording": {"parts": [{"inferred": "The release is usable"}]}}],
            "due": "2099-12-31",
            "gates": [{"wording": {"parts": [{"inferred": "Send the print order"}]}, "person": f.person.person_id}]
        })).unwrap();
        let proposed = f.state.run_write(async |write| lorebay_core::propose_goal(write, &f.agent, SPACE, terms).await).await.unwrap();
        let approval = lorebay_core::GoalApproval {
            from_step_up_page: false,
            request: Some(proposed.proposed.as_ref().unwrap().expect_full().request.id.to_string()),
            version: 1,
            quote: None,
        };
        f.state.run_write(async |write| lorebay_core::approve_goal(write, &browser(&f.person), super::pursuit::at("G-1"), approval).await).await.unwrap();
        let asked = ask(f, json!({"goal": "G-1", "gate": "1", "action": "Send October print order"})).await.unwrap();
        let changes = GoalGateChanges {
            edit: Some(GoalGateEdit { gate: "1".into(), wording: Some("Send the print order".into()), person: None }),
            ..Default::default()
        };
        f.state.run_write(async |write| change_goal_gates(write, &f.person, SPACE, "G-1", changes).await).await.unwrap();
        assert_eq!(read(f, asked.request.details.key.as_deref().unwrap()).await.details.status, PersonRequestStatus::Pending);
    }).await;
}
