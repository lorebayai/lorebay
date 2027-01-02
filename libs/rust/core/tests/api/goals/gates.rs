use crate::helpers;
use std::sync::Arc;
use std::time::Duration;

use lorebay_core::{
    ActorChannel, AskApproval, AskedRequest, CreateStepUpInput, DecisionPages, GoalAccept,
    GoalGateChanges, GoalGateEdit, GoalHealthValue, GoalOffer, GoalOutlineInput, LibraryState,
    PersonRequest, PersonRequestError, PersonRequestStatus, PersonRequestTarget, RequestApproval,
    RequestDecline, RequestWords, SpendInput, StepUpTarget, TaskChanges, TaskGoalChange,
    TaskSettings, WaitingRequestFilters, accept_goal, add_spend_report, approve_request,
    ask_approval, change_goal_gates, change_task, count_waiting_requests, create_step_up,
    decline_request, get_goal_outline, list_waiting_requests, not_me_request, offer_goal,
    read_person_request, read_pursuit,
};
use lorebay_types::Clock;
use uuid::Uuid;

use super::*;
use crate::catch_up::shared_channel_state;
use crate::helpers::{Gates, browser, change_space_member_role, target};
use crate::person_requests::backdate;
use crate::person_requests::relays::relay_state;
use crate::request_reads::RequestReadExt;
use crate::task_claims::StepClock;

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
async fn gate_names_who_decides_in_its_persons_place() {
    databases(async |f| {
        let decider = setup(f).await;
        let before = goal(f).await;
        let space = lorebay_core::read_space(&f.state, &f.person, SPACE)
            .await
            .unwrap()
            .name;
        let named = &before.terms.gates[0].person.name;
        let owner = &before.owner.name;
        change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
            .await
            .unwrap();
        assert_gate_in_place(
            f,
            format!("{owner} decides in {named}'s place · {named} became a Viewer of {space}"),
        )
        .await;
        helpers::remove_space_member_confirmed(&f.state, &f.person, SPACE, "morgan")
            .await
            .unwrap();
        assert_gate_in_place(
            f,
            format!("{owner} decides in {named}'s place · {named} left {space}"),
        )
        .await;
        add_space_member(&f.state, &f.person, SPACE, "morgan", SpaceRole::Contributor)
            .await
            .unwrap();
        let back = serde_json::to_value(goal(f).await).unwrap();
        assert!(back["terms"]["gates"][0]["in_place"].is_null());
        assert_eq!(back["terms"]["gates"][0]["person"]["id"], decider.person_id);
        assert_eq!(back["terms"]["version"], before.terms.version);
    })
    .await;
}

async fn assert_gate_in_place(f: &Fixture, words: String) {
    let read = serde_json::to_value(goal(f).await).unwrap();
    let gate = &read["terms"]["gates"][0];
    assert_eq!(gate["in_place"]["words"], words);
    assert_eq!(gate["in_place"]["by"]["id"], read["owner"]["id"]);
}

#[tokio::test]
async fn ask_under_gate_whose_person_left_waits_on_the_reads_decider() {
    databases(async |f| {
        setup(f).await;
        helpers::remove_space_member_confirmed(&f.state, &f.person, SPACE, "morgan")
            .await
            .unwrap();
        let read = serde_json::to_value(goal(f).await).unwrap();
        let deciding = &read["terms"]["gates"][0]["in_place"]["by"]["id"];
        assert_eq!(deciding, &read["owner"]["id"]);
        let asked = ask(
            f,
            json!({"goal":"G-1", "gate":"1", "action":"Send October print order"}),
        )
        .await
        .unwrap();
        assert_eq!(
            &asked.request.details.waits_on.as_ref().unwrap().id,
            deciding
        );
    })
    .await;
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
        let state = f.state_with(Gates {
            decision_pages: DecisionPages {
                step_up: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let browser_decider = Caller {
            channel: Some(ActorChannel::Web),
            person_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..decider.clone()
        };
        let request_id = Uuid::parse_str(&first.request.details.id).unwrap();
        state
            .run_write(async |write| {
                create_step_up(
                    write,
                    &browser_decider,
                    CreateStepUpInput::builder()
                        .request_id(request_id)
                        .goal_id(None)
                        .target(StepUpTarget::Approval)
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        state
            .run_write(async |write| {
                approve_request(write, &browser_decider, SPACE, key, RequestApproval::default())
                    .await
            })
            .await
            .unwrap();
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
            edit: Default::default(),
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

fn budget_state(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    let clock = super::health::clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(TaskSettings {
            claim_lease: Duration::from_secs(3 * 86_400),
            lapse: Duration::from_secs(4 * 86_400),
            ..Default::default()
        }),
        ..Gates::default()
    });
    (state, clock)
}

async fn setup_budget_goal(f: &Fixture, state: &LibraryState, with_gate: bool) -> String {
    let mut goal = input();
    goal.due = "2026-12-31".into();
    goal.cadence = Some("daily".into());
    goal.budget = Some(NewGoalBudget {
        amount: 400.0,
        unit: "USD".into(),
        words: None,
    });
    if with_gate {
        goal.gates = vec![NewGoalGate {
            wording: "Send the print order".into(),
            person: f.person.person_id.clone(),
        }];
    }
    let created = state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    super::pursuit::pursue(state, &f.agent, &created.key)
        .await
        .unwrap();
    created.key
}

async fn spend_on(
    state: &LibraryState,
    clock: &StepClock,
    agent: &Caller,
    goal_key: &str,
    amount: f64,
) {
    let now: chrono::DateTime<chrono::Utc> = clock.now().into();
    let input = SpendInput::builder()
        .amount(Some(amount))
        .unit(Some("USD".into()))
        .basis(Some("metered".into()))
        .as_of(Some(now.to_rfc3339()))
        .build();
    state
        .run_write(async |w| add_spend_report(w, agent, super::pursuit::at(goal_key), input).await)
        .await
        .unwrap();
}

async fn ask_gate_with_task(
    state: &LibraryState,
    worker: &Caller,
    task: &lorebay_core::CreatedTask,
) {
    let input: AskApproval = serde_json::from_value(
        json!({"goal":"G-1", "gate":"1", "action":"Send October print order", "task_id":task.task_id}),
    )
    .unwrap();
    state
        .run_write(async |w| ask_approval(w, worker, SPACE, input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn change_goal_gates_refreshes_goal_health_after_staling_gate_ask() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = budget_state(f);
        setup_budget_goal(f, &state, true).await;
        let worker = f.agent_named(&f.agent, "Worker").await;
        let task = super::tasks::start(&state, &worker, SPACE, "Print run", Some("G-1")).await;
        clock.advance(2 * 86_400 + 1);
        super::health::tick(&state).await;
        spend_on(&state, &clock, &f.agent, "G-1", 352.0).await;
        let before_ask = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(before_ask.spend.coverage, Some(false));
        assert_ne!(before_ask.health.health, Some(GoalHealthValue::AtRisk));
        ask_gate_with_task(&state, &worker, &task).await;
        super::assert_list_waiting(&state, &f.person, "G-1").await;
        let waiting = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(waiting.spend.coverage, Some(true));
        assert_eq!(waiting.health.health, Some(GoalHealthValue::AtRisk));

        let changes = GoalGateChanges {
            edit: Some(GoalGateEdit {
                gate: "1".into(),
                wording: Some("Send the revised print order".into()),
                person: None,
            }),
            ..Default::default()
        };
        let changed = state
            .run_write(async |w| change_goal_gates(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        assert_eq!(changed.spend.coverage, Some(false));
        assert_ne!(changed.health.health, Some(GoalHealthValue::AtRisk));
        let after = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(after.revision, changed.revision);
        assert_eq!(after.health.health, changed.health.health);
        assert_eq!(after.health.reason, changed.health.reason);
        super::health::assert_recipients(f, "ChangeGoalGates", &[uid(f.person.person_id())]).await;
    })
    .await;
}

async fn assert_cached_goal_omits_foreign_gates(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    expected: &Goal,
) {
    let pursued = read_pursuit(state, caller, &expected.id.to_string())
        .await
        .unwrap();
    assert_eq!(pursued.goal.waiting.len(), expected.waiting.len());
    assert!(
        pursued
            .goal
            .terms
            .gates
            .iter()
            .all(|g| g.approvals.is_empty())
    );
    let outline = get_goal_outline(
        state,
        caller,
        super::pursuit::at(key),
        GoalOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    let header_goal = outline.header.unwrap().goal.goal;
    assert_eq!(header_goal.waiting.len(), expected.waiting.len());
    assert!(
        header_goal
            .terms
            .gates
            .iter()
            .all(|g| g.approvals.is_empty())
    );
}

#[tokio::test]
async fn change_goal_gates_refreshes_other_goal_when_staled_task_was_filed_under_it() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = budget_state(f);
        let mut first = input();
        first.gates = vec![NewGoalGate {
            wording: "Send the print order".into(),
            person: f.person.person_id.clone(),
        }];
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, first).await)
            .await
            .unwrap();
        setup_budget_goal(f, &state, false).await;
        let worker = f.agent_named(&f.agent, "Worker").await;
        let task = super::tasks::start(&state, &worker, SPACE, "Print run", None).await;
        clock.advance(2 * 86_400 + 1);
        super::health::tick(&state).await;
        spend_on(&state, &clock, &f.agent, "G-2", 352.0).await;
        ask_gate_with_task(&state, &worker, &task).await;
        let file = TaskChanges::builder()
            .goal(TaskGoalChange::Under("G-2".into()))
            .build();
        state
            .run_write(async |w| change_task(w, &f.person, target(&task), file).await)
            .await
            .unwrap();
        let waiting = get_goal(&state, &f.person, SPACE, "G-2", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(waiting.spend.coverage, Some(true));
        assert_eq!(waiting.health.health, Some(GoalHealthValue::AtRisk));
        assert_cached_goal_omits_foreign_gates(&state, &f.person, "G-2", &waiting).await;

        let changes = GoalGateChanges {
            remove: Some("1".into()),
            ..Default::default()
        };
        state
            .run_write(async |w| change_goal_gates(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        let after = get_goal(&state, &f.person, SPACE, "G-2", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(after.spend.coverage, Some(false));
        assert_ne!(after.health.health, Some(GoalHealthValue::AtRisk));
    })
    .await;
}

#[tokio::test]
async fn accept_goal_moves_fallback_gate_approval_to_new_owner() {
    databases(async |f| {
        f.space().await;
        let morgan = member(f, "morgan", SpaceRole::Contributor).await;
        let taylor = member(f, "taylor", SpaceRole::Admin).await;
        let priya = member(f, "priya", SpaceRole::Admin).await;
        let mut terms = input();
        terms.gates = vec![
            NewGoalGate {
                wording: "Send the print order".into(),
                person: morgan.person_id.clone(),
            },
            NewGoalGate {
                wording: "Publish the announcement".into(),
                person: taylor.person_id.clone(),
            },
        ];
        set(f, &taylor, SPACE, terms).await.unwrap();
        let task = f.task("Prepare October print order").await;
        let fallback = ask(
            f,
            json!({"goal":"G-1", "gate":"1", "action":"Send October print order", "task_id":task.task_id}),
        )
        .await
        .unwrap();
        let owner_gate = ask(
            f,
            json!({"goal":"G-1", "gate":"2", "action":"Publish launch announcement"}),
        )
        .await
        .unwrap();
        change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
            .await
            .unwrap();
        let offer = GoalOffer {
            to: priya.person_id.clone(),
            quote: None,
        };
        f.state
            .run_write(async |w| offer_goal(w, &taylor, super::pursuit::at("G-1"), offer).await)
            .await
            .unwrap();
        let accept = GoalAccept {
            request: None,
            quote: None,
        };
        f.state
            .run_write(async |w| accept_goal(w, &priya, super::pursuit::at("G-1"), accept).await)
            .await
            .unwrap();
        let moved = read(f, fallback.request.details.key.as_deref().unwrap()).await;
        assert_eq!(moved.details.waits_on.unwrap().id, priya.person_id);
        let kept = read(f, owner_gate.request.details.key.as_deref().unwrap()).await;
        assert_eq!(kept.details.waits_on.unwrap().id, taylor.person_id);
    })
    .await;
}

#[tokio::test]
async fn not_me_reopens_fallback_gate_approval_for_current_goal_owner() {
    databases(async |f| {
        setup(f).await;
        let priya = member(f, "priya", SpaceRole::Admin).await;
        change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
            .await
            .unwrap();
        let (state, agent) = relay_state(f, Gates::default());
        let asked = ask(
            f,
            json!({"goal":"G-1", "gate":"1", "action":"Send October print order"}),
        )
        .await
        .unwrap();
        let key = asked.request.details.key.as_deref().unwrap();
        let decline = RequestDecline {
            quote: Some("Keep the print order on hold.".into()),
            ..Default::default()
        };
        state
            .run_write(async |w| decline_request(w, &agent, SPACE, key, decline).await)
            .await
            .unwrap();
        let declined = read_person_request(&state, &browser(&f.person), SPACE, key)
            .await
            .unwrap();
        let declined = serde_json::to_value(declined).unwrap();
        let undo = super::confirming::void_input(
            declined["resolution"]["not_me"]["decision"]
                .as_str()
                .unwrap(),
        );
        let offer = GoalOffer {
            to: priya.person_id.clone(),
            quote: None,
        };
        state
            .run_write(async |w| offer_goal(w, &f.person, super::pursuit::at("G-1"), offer).await)
            .await
            .unwrap();
        let accept = GoalAccept {
            request: None,
            quote: None,
        };
        state
            .run_write(async |w| accept_goal(w, &priya, super::pursuit::at("G-1"), accept).await)
            .await
            .unwrap();
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: key,
        };
        state
            .run_write(async |w| not_me_request(w, &browser(&f.person), target, undo).await)
            .await
            .unwrap();
        let reopened = read(f, key).await;
        assert_eq!(reopened.details.status, PersonRequestStatus::Pending);
        assert_eq!(reopened.details.waits_on.unwrap().id, priya.person_id);
    })
    .await;
}

async fn hold_declined_gate_request(f: &Fixture, decider: &Caller) -> (String, String) {
    let (state, agent) = relay_state(f, Gates::default());
    let asked = ask(
        f,
        json!({"goal":"G-1", "gate":"1", "action":"Send October print order"}),
    )
    .await
    .unwrap();
    let id = asked.request.details.id;
    let key = asked.request.details.key.unwrap();
    let decline = RequestDecline {
        quote: Some("Keep the print order on hold.".into()),
        ..Default::default()
    };
    state
        .run_write(async |w| decline_request(w, &agent, SPACE, &key, decline).await)
        .await
        .unwrap();
    let declined = read_person_request(&state, &browser(decider), SPACE, &key)
        .await
        .unwrap();
    let decision = serde_json::to_value(declined).unwrap()["resolution"]["not_me"]["decision"]
        .as_str()
        .unwrap()
        .to_owned();
    let hold = serde_json::from_value(json!({"decision": decision, "hold": true})).unwrap();
    let target = PersonRequestTarget::Space {
        space: SPACE,
        request: &key,
    };
    state
        .run_write(async |w| not_me_request(w, &browser(decider), target, hold).await)
        .await
        .unwrap();
    (id, key)
}

async fn setup_held_fallback_gate_transfer(f: &Fixture, priya: &Caller) -> (String, String) {
    change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
        .await
        .unwrap();
    let (id, key) = hold_declined_gate_request(f, &f.person).await;
    let offer = GoalOffer {
        to: priya.person_id.clone(),
        quote: None,
    };
    f.state
        .run_write(async |w| offer_goal(w, &f.person, super::pursuit::at("G-1"), offer).await)
        .await
        .unwrap();
    let accept = GoalAccept {
        request: None,
        quote: None,
    };
    f.state
        .run_write(async |w| accept_goal(w, priya, super::pursuit::at("G-1"), accept).await)
        .await
        .unwrap();
    (id, key)
}

#[tokio::test]
async fn expired_held_not_me_projects_fallback_gate_approval_for_current_goal_owner() {
    databases(async |f| {
        setup(f).await;
        let priya = member(f, "priya", SpaceRole::Admin).await;
        let (id, key) = setup_held_fallback_gate_transfer(f, &priya).await;
        backdate(f, &id).await.unwrap();
        let projected = read(f, &key).await;
        assert_eq!(projected.details.status, PersonRequestStatus::Pending);
        assert_eq!(projected.details.waits_on.unwrap().id, priya.person_id);
        let waiting = goal(f).await.waiting;
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            waiting[0].expect_full().waits_on.id.to_string(),
            priya.person_id
        );
        super::assert_list_waiting(&f.state, &f.person, "G-1").await;
        assert_eq!(
            count_waiting_requests(&f.state, &priya)
                .await
                .unwrap()
                .values()
                .sum::<u64>(),
            1
        );
        assert_eq!(
            count_waiting_requests(&f.state, &f.person)
                .await
                .unwrap()
                .values()
                .sum::<u64>(),
            0
        );
        let priya_waiting = list_waiting_requests(
            &f.state,
            &priya,
            page(),
            WaitingRequestFilters::default(),
            Some("UTC"),
        )
        .await
        .unwrap();
        assert_eq!(priya_waiting.items.len(), 1);
        assert_eq!(
            priya_waiting.items[0].waits_on.as_ref().unwrap().id,
            priya.person_id
        );
    })
    .await;
}

#[tokio::test]
async fn expired_held_not_me_projects_stale_timestamp_when_gate_changed() {
    databases(async |f| {
        setup(f).await;
        change_space_member_role(&f.state, &f.person, SPACE, "morgan", SpaceRole::Viewer)
            .await
            .unwrap();
        let (id, key) = hold_declined_gate_request(f, &f.person).await;
        let changes = GoalGateChanges {
            edit: Some(GoalGateEdit {
                gate: "1".into(),
                wording: Some("Send the revised print order".into()),
                person: None,
            }),
            ..Default::default()
        };
        f.state
            .run_write(async |w| change_goal_gates(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        let deadline = backdate(f, &id).await.unwrap();
        let projected = read(f, &key).await;
        assert_eq!(projected.details.status, PersonRequestStatus::Stale);
        assert_eq!(projected.decided_by, None);
        assert_eq!(projected.decided_at, Some(deadline.timestamp_millis()));
    })
    .await;
}

#[tokio::test]
async fn task_scoped_check_linked_approval_omits_unlisted_gate_words() {
    databases(async |f| {
        setup(f).await;
        super::pursuit::pursue(&f.state, &f.agent, "G-1")
            .await
            .unwrap();
        let check_id = goal(f).await.terms.checks[0].id;
        let work = super::tasks::start(&f.state, &f.agent, SPACE, "Verify release", Some("G-1"))
            .await;
        let asked = ask(
            f,
            json!({
                "task_id": work.task_id.expose(),
                "check": check_id.to_string(),
                "action": "Restart release worker"
            }),
        )
        .await
        .unwrap();
        let details = &asked.request.details;
        assert_eq!(details.check_id, Some(check_id));
        let Some(RequestWords::Approval(words)) = &details.words else {
            panic!("expected Approval words");
        };
        assert_eq!(words.gate, None);
        assert_eq!(words.gate_wording, None);
        let projected = read(f, details.key.as_deref().unwrap()).await;
        assert_eq!(projected.details.check_id, Some(check_id));
        assert!(serde_json::to_value(projected.details.words).unwrap()["gate"].is_null());
    })
    .await;
}
