use crate::request_reads::RequestReadExt;
use lorebay_core::{
    ActorChannel, Caller, ConfirmGoalOutcome, CreateStepUpInput, DecisionPages, Goal, GoalApproval,
    GoalChanges, GoalCheckChange, GoalDecline, GoalError, GoalHealthValue, GoalState, LibraryState,
    NewFinding, NewGoalUpdate, PersonRequestStatus, PersonRequestTarget, ProposedGoalChange,
    SpaceRole, StepUpTarget, add_finding, add_goal_update, approve_goal, change_goal,
    create_step_up, decline_goal, deliver_ordinary_arrivals, get_goal, propose_goal_change,
    read_agent_waiting, read_person_request, set_goal, withdraw_person_request,
};
use lorebay_types::Secret;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use super::pursuit::at;
use super::{databases, input, member, set};
use crate::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, change_space_member_role, target, wait_for_events,
};
use crate::person_requests::{backdate, settlement_job_with};
use crate::task_claims::StepClock;

fn change(version: i64, fields: Value) -> ProposedGoalChange {
    let mut value = json!({"version":version,"rationale":"The release needs a clearer scope"});
    value
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

async fn propose(state: &LibraryState, agent: &Caller, input: ProposedGoalChange) -> Goal {
    deliver_ordinary_arrivals(state, agent).await.unwrap();
    state
        .run_write(async |w| propose_goal_change(w, agent, at("G-1"), input).await)
        .await
        .unwrap()
}

async fn approve(
    state: &LibraryState,
    caller: &Caller,
    request: &str,
    version: i64,
    quote: Option<&str>,
) -> Result<ConfirmGoalOutcome, GoalError> {
    let input = GoalApproval {
        edit: Default::default(),
        from_step_up_page: false,
        request: Some(request.into()),
        version,
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| approve_goal(w, caller, at("G-1"), input).await)
        .await
}

async fn approve_stepped_change(
    state: &LibraryState,
    browser: &Caller,
    proposed: &Goal,
) -> ConfirmGoalOutcome {
    let id = proposed.waiting[0].expect_full().request.id;
    let input = CreateStepUpInput::builder()
        .request_id(id)
        .goal_id(None)
        .target(StepUpTarget::GoalChange {
            version: 1,
            edit_hash: None,
        })
        .build();
    state
        .run_write(async |w| create_step_up(w, browser, input).await)
        .await
        .unwrap();
    let approval = GoalApproval {
        edit: Default::default(),
        from_step_up_page: true,
        request: Some(request(proposed)),
        version: 1,
        quote: None,
    };
    approve_edit(state, browser, approval).await.unwrap()
}

fn request(goal: &Goal) -> String {
    goal.waiting
        .iter()
        .map(RequestReadExt::expect_full)
        .find(|r| r.kind == "proposal")
        .unwrap()
        .request
        .key
        .clone()
}

async fn read(state: &LibraryState, caller: &Caller) -> Goal {
    get_goal(state, caller, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal
}

#[tokio::test]
async fn approved_change_becomes_next_terms_version() {
    databases(async |f| {
        f.space().await; set(f, &f.person, SPACE, input()).await.unwrap();
        let proposed = propose(&f.state, &f.agent, change(1, json!({"due":"2099-12-30","outcome":{"parts":[{"inferred":"Ship a smaller release"}]}}))).await;
        assert_eq!(proposed.terms.version, 1);
        assert_eq!(proposed.changes_waiting.as_deref(), Some("1 change waiting"));
        let key = request(&proposed);
        let detail = serde_json::to_value(read_person_request(&f.state, &f.person, SPACE, &key).await.unwrap()).unwrap();
        let words = &detail["words"]["proposals"][0];
        assert!(words["difference"].as_array().unwrap().iter().any(|line| line.as_str().unwrap().contains("makes it harder")));
        assert_eq!(words["goal"]["terms"]["outcome"]["parts"][0]["inferred"], "Ship a smaller release");
        assert!(words["preview"].is_object());
        let ConfirmGoalOutcome::Done(saved) = approve(&f.state, &f.person, &key, 1, None).await.unwrap() else { panic!("unexpected wait") };
        assert_eq!(saved.terms.version, 2);
        assert_eq!(saved.terms.deadline.as_deref(), Some("2099-12-30"));
        assert!(saved.changes_waiting.is_none());
        let approved = read_person_request(&f.state, &f.person, SPACE, &key).await.unwrap();
        assert!(approved.details.resolution.unwrap().drops_goal.is_none());
    }).await;
}

#[tokio::test]
async fn waiting_line_says_who_decides_change_to_which_goal() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let proposed = propose(
            &f.state,
            &f.agent,
            change(1, json!({"title":"Smaller scope"})),
        )
        .await;
        let other = f.agent_named(&f.person, "Listener").await;
        let waiting = read_agent_waiting(&f.state, &other, false).await.unwrap();
        let line = format!(
            "{} decides a change to G-1 Launch plan · asked by research",
            proposed.owner.name
        );
        assert!(waiting.text.contains(&line), "{}", waiting.text);
        super::assert_list_waiting(&f.state, &f.person, "G-1").await;
    })
    .await;
}

#[tokio::test]
async fn change_preview_keeps_spend_ahead_after_pursuer_releases_goal() {
    databases(async |f| {
        let (state, clock) = super::health::rules_goal(f, "2026-12-31", "daily").await;
        clock.advance(36 * 3600);
        super::health::spend_now(&state, &clock, &f.agent, 312.0).await;
        clock.advance(3 * 24 * 3600);
        let released = super::pursuit::release(&state, &f.agent, "G-1", "Handing over")
            .await
            .unwrap();
        assert_eq!(released.health.health, Some(GoalHealthValue::AtRisk));
        assert!(released.health.reason.contains("78% of budget spent"));
        let proposed = propose(
            &state,
            &f.agent,
            change(1, json!({"title":"Partner launch"})),
        )
        .await;
        let key = request(&proposed);
        let detail = serde_json::to_value(
            read_person_request(&state, &f.person, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        let preview = &detail["words"]["proposals"][0]["preview"];
        assert_eq!(preview["health"], "at_risk", "{preview}");
        let ConfirmGoalOutcome::Done(saved) =
            approve(&state, &f.person, &key, 1, None).await.unwrap()
        else {
            panic!("unexpected wait")
        };
        assert_eq!(*preview, serde_json::to_value(saved.health).unwrap());
    })
    .await;
}

#[tokio::test]
async fn change_preview_clears_failure_streak_when_check_is_removed() {
    databases(async |f| {
        let (state, _) = super::health::failure_setup(f).await;
        super::health::fail_health_task(f, &state, "T-3", None).await;
        assert_eq!(
            read(&state, &f.person).await.health.health,
            Some(GoalHealthValue::AtRisk)
        );
        let fields = json!({
            "remove":["C-1"],
            "checks":[{"wording":{"parts":[{"inferred":"The replacement release is usable"}]}}]
        });
        let proposed = propose(&state, &f.agent, change(1, fields)).await;
        let key = request(&proposed);
        let detail = serde_json::to_value(
            read_person_request(&state, &f.person, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        let preview = &detail["words"]["proposals"][0]["preview"];
        assert_eq!(preview["health"], "on_track", "{preview}");
        let ConfirmGoalOutcome::Done(saved) =
            approve(&state, &f.person, &key, 1, None).await.unwrap()
        else {
            panic!("unexpected wait")
        };
        assert_eq!(*preview, serde_json::to_value(saved.health).unwrap());
    })
    .await;
}

#[tokio::test]
async fn change_preview_keeps_update_derived_health() {
    databases(async |f| {
        f.space().await;
        let clock = super::health::clock();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(lorebay_core::TaskSettings {
                goal_silent_after: Duration::from_secs(30 * 24 * 3600),
                ..Default::default()
            }),
            ..Gates::default()
        });
        let mut terms = input();
        terms.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
            .await
            .unwrap();
        super::pursuit::pursue(&state, &f.agent, "G-1")
            .await
            .unwrap();
        for (version, health) in [
            (1, GoalHealthValue::UpdateMissing),
            (2, GoalHealthValue::AtRisk),
        ] {
            if version == 1 {
                clock.advance(3 * 24 * 3600);
                super::health::tick(&state).await;
            } else {
                let update = NewGoalUpdate {
                    headline: Some("The release needs another review".into()),
                    health: Some(health),
                    ..NewGoalUpdate::default()
                };
                state
                    .run_write(async |w| add_goal_update(w, &f.agent, at("G-1"), update).await)
                    .await
                    .unwrap();
            }
            assert_eq!(read(&state, &f.person).await.health.health, Some(health));
            let fields = json!({"title":format!("Launch scope {version}")});
            let proposed = propose(&state, &f.agent, change(version, fields)).await;
            let key = request(&proposed);
            let detail = serde_json::to_value(
                read_person_request(&state, &f.person, SPACE, &key)
                    .await
                    .unwrap(),
            )
            .unwrap();
            let preview = &detail["words"]["proposals"][0]["preview"];
            assert_eq!(preview["health"], serde_json::to_value(health).unwrap());
            let ConfirmGoalOutcome::Done(saved) =
                approve(&state, &f.person, &key, 1, None).await.unwrap()
            else {
                panic!("unexpected wait")
            };
            assert_eq!(*preview, serde_json::to_value(saved.health).unwrap());
        }
    })
    .await;
}

#[tokio::test]
async fn change_preview_derives_confirmation_from_draft_checks() {
    databases(async |f| {
        f.space().await;
        let clock = super::health::clock();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        let mut terms = input();
        terms.checks.push(terms.checks[0].clone());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
            .await
            .unwrap();
        state
            .run_write(async |w| {
                add_finding(w, &f.person, at("G-1"), "C-1", super::findings::pass()).await
            })
            .await
            .unwrap();
        clock.advance(25 * 3600);
        super::health::tick(&state).await;
        assert_eq!(
            read(&state, &f.person).await.health.health,
            Some(GoalHealthValue::AtRisk)
        );
        let proposed = propose(&state, &f.agent, change(1, json!({"remove":["C-2"]}))).await;
        let key = request(&proposed);
        let detail = serde_json::to_value(
            read_person_request(&state, &f.person, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        let preview = &detail["words"]["proposals"][0]["preview"];
        assert!(preview["health"].is_null(), "{preview}");
        let ConfirmGoalOutcome::Done(saved) =
            approve(&state, &f.person, &key, 1, None).await.unwrap()
        else {
            panic!("unexpected wait")
        };
        assert!(saved.health.health.is_none());
        assert_eq!(
            preview["fired"],
            serde_json::to_value(saved.health.fired).unwrap()
        );
        assert!(saved.confirmation.is_some());
    })
    .await;
}

#[tokio::test]
async fn change_preview_clears_update_health_when_checks_reset() {
    for added in [true, false] {
        databases(async |f| {
            f.space().await;
            let clock = super::health::clock();
            let mut gates = Gates {
                clock: Some(clock.clone()),
                ..Gates::default()
            };
            gates.decision_pages.step_up = true;
            let state = f.state_with(gates);
            let mut terms = input();
            terms.cadence = Some("daily".into());
            state
                .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
                .await
                .unwrap();
            super::pursuit::pursue(&state, &f.agent, "G-1")
                .await
                .unwrap();
            let update = NewGoalUpdate {
                headline: Some("The release needs another review".into()),
                health: Some(GoalHealthValue::AtRisk),
                ..NewGoalUpdate::default()
            };
            state
                .run_write(async |w| add_goal_update(w, &f.agent, at("G-1"), update).await)
                .await
                .unwrap();
            clock.advance(1);
            let fields = if added {
                json!({"checks":[{"wording":{"parts":[{"quoted":"Partners can sign in"}]}}]})
            } else {
                json!({"checks":[{"check":"C-1","kind":"judgment","decider":f.person.person_id()}]})
            };
            let proposed = propose(&state, &f.agent, change(1, fields)).await;
            let key = request(&proposed);
            let detail = read_person_request(&state, &f.person, SPACE, &key)
                .await
                .unwrap();
            let detail = serde_json::to_value(detail).unwrap();
            let preview = &detail["words"]["proposals"][0]["preview"];
            assert!(preview["health"].is_null(), "{preview}");
            assert!(preview["stated"].is_null(), "{preview}");
            let outcome = if added {
                approve(&state, &f.person, &key, 1, None).await.unwrap()
            } else {
                let mut browser = f.person.clone();
                browser.channel = Some(ActorChannel::Web);
                browser.person_sign_in_id = Some(Uuid::now_v7().to_string());
                approve_stepped_change(&state, &browser, &proposed).await
            };
            let ConfirmGoalOutcome::Done(saved) = outcome else {
                panic!("unexpected wait")
            };
            assert_eq!(*preview, serde_json::to_value(saved.health).unwrap());
        })
        .await;
    }
}

#[tokio::test]
async fn landed_version_makes_other_changes_stale() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let first = request(
            &propose(
                &f.state,
                &f.agent,
                change(1, json!({"title":"Small launch"})),
            )
            .await,
        );
        let other = propose(
            &f.state,
            &f.agent,
            change(1, json!({"title":"Partner launch"})),
        )
        .await;
        let second = other
            .waiting
            .iter()
            .map(RequestReadExt::expect_full)
            .find(|r| r.request.key != first)
            .unwrap()
            .request
            .key
            .clone();
        approve(&f.state, &f.person, &first, 1, None).await.unwrap();
        assert_eq!(
            approve(&f.state, &f.person, &second, 1, None)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "request.already_stale"
        );
        let stale = f
            .state
            .run_write(async |w| {
                propose_goal_change(
                    w,
                    &f.agent,
                    at("G-1"),
                    change(1, json!({"title":"Old scope"})),
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(stale.problem().unwrap().code.code, "goal.change_stale");
        assert_stale_notice(&f.state, &f.agent).await;
    })
    .await;
}

#[tokio::test]
async fn agent_may_add_a_gate_but_not_edit_one() {
    databases(async |f| {
        f.space().await; set(f, &f.person, SPACE, input()).await.unwrap();
        let proposed = propose(&f.state, &f.agent, change(1, json!({"gate":{"wording":{"parts":[{"quoted":"Before publishing"}]},"person":f.person.person_id()}}))).await;
        assert!(proposed.terms.gates.is_empty());
        approve(&f.state, &f.person, &request(&proposed), 1, None).await.unwrap();
        assert_eq!(read(&f.state, &f.person).await.terms.gates.len(), 1);
        let refused = f.state.run_write(async |w| propose_goal_change(w, &f.agent, at("G-1"), change(2, json!({"edit_gate":"1"}))).await).await.unwrap_err();
        assert_eq!(refused.problem().unwrap().code.code, "goal.gates_owner_only");
        let outsider = member(f, "other", SpaceRole::Contributor).await;
        let agent = f.agent_named(&outsider, "Reader").await;
        let refused = f.state.run_write(async |w| propose_goal_change(w, &agent, at("G-1"), change(2, json!({"title":"Other scope"}))).await).await.unwrap_err();
        assert_eq!(refused.problem().unwrap().code.code, "access.role_not_allowed");
        let proposed = propose(&f.state, &f.agent, change(2, json!({"title":"Reviewed launch"}))).await;
        let edits = serde_json::from_value(json!({"request":request(&proposed),"version":1,"title":"Launch plan","gates":{"edit":{"gate":"1","wording":"Before public release","person":outsider.person_id()}}})).unwrap();
        let review = edit_review(&f.state, &f.person, edits).await.unwrap();
        assert!(review.edit_hash.is_some());
        for value in ["Before publishing", "Before public release", "alice", "other"] {
            assert!(review.difference.iter().any(|line| line.contains(value)), "missing {value}: {:?}", review.difference);
        }
        assert!(review.difference.iter().filter(|line| line.contains("decider")).all(|line| !line.contains(f.person.person_id()) && !line.contains(outsider.person_id())));
    }).await;
}

#[tokio::test]
async fn approve_goal_waits_for_step_up_when_change_moves_check_decider() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates {
            decision_pages: DecisionPages {
                step_up: true,
                ..Default::default()
            },
            ..Default::default()
        });
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let proposed = propose(
            &state,
            &f.agent,
            change(
                1,
                json!({"checks":[{"check":"C-1","kind":"judgment","decider":dana.person_id()}]}),
            ),
        )
        .await;
        let key = request(&proposed);
        let detail = read_person_request(&state, &f.person, SPACE, &key)
            .await
            .unwrap();
        let words = serde_json::to_value(detail.details.words).unwrap();
        assert!(
            words
                .to_string()
                .contains("C-1 decider:  → dana · reworded · review it as making it easier"),
            "{words}"
        );
        for (operation, step_up) in [("approve_goal", true), ("decline_goal", false)] {
            let offer = detail
                .details
                .decisions
                .iter()
                .find(|d| d.operation == operation)
                .unwrap();
            assert_eq!(offer.requires_step_up, step_up);
        }
        assert!(matches!(
            approve(&state, &f.person, &key, 1, None).await.unwrap(),
            ConfirmGoalOutcome::Waiting(_)
        ));
        let refusal = GoalDecline {
            from_step_up_page: false,
            request: Some(key),
            version: Some(1),
            reason: "Keep the current check".into(),
            quote: None,
        };
        state
            .run_write(async |w| decline_goal(w, &f.person, at("G-1"), refusal).await)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn reworded_check_needs_a_step_up() {
    databases(async |f| {
        f.space().await;
        let resolver = Arc::new(TestCallerResolver::default());
        let relay = super::confirming::sign_in(&resolver, f.agent_named(&f.person, "Reviewer").await, false);
        let state = f.state_with(Gates { caller: Some(resolver), decision_pages: DecisionPages { step_up: true, ..Default::default() }, ..Default::default() });
        state.run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, input()).await).await.unwrap();
        let proposed = propose(&state, &f.agent, change(1, json!({"checks":[{"check":"C-1","wording":{"parts":[{"quoted":"Partners can use the release"}]}}]}))).await;
        let key = request(&proposed);
        assert!(matches!(approve(&state, &f.person, &key, 1, None).await.unwrap(), ConfirmGoalOutcome::Waiting(_)));
        assert_eq!(approve(&state, &relay, &key, 1, Some("Approved")).await.unwrap_err().problem().unwrap().code.code, "request.relay_not_allowed");
        let browser = Caller { channel: Some(ActorChannel::Web), person_sign_in_id: Some(Uuid::now_v7().to_string()), ..f.person.clone() };
        let id = proposed.waiting[0].expect_full().request.id;
        let stale = state.run_write(async |w| create_step_up(w, &browser, CreateStepUpInput::builder().request_id(id).goal_id(None).target(StepUpTarget::GoalChange { version:2 , edit_hash: None}).build()).await).await.unwrap_err();
        assert_eq!(stale.problem().unwrap().code.code, "goal.version_changed");
        let saved = approve_stepped_change(&state, &browser, &proposed).await;
        assert!(matches!(saved, ConfirmGoalOutcome::Done(_)));
        assert_eq!(read(&state, &f.person).await.terms.version, 2);
    }).await;
}

#[tokio::test]
async fn not_me_restores_current_terms_and_names_owner_on_health_change() {
    databases(async |f| {
        let r = super::confirming::relay_setup(f, vec![super::findings::pass_fail("The release is usable")], (false,false)).await;
        let proposed = propose(&r.state, &r.quill, change(1, json!({"title":"Smaller scope","due":"2026-12-02","checks":[{"wording":{"parts":[{"inferred":"Partners can sign in"}]}}]}))).await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Approved")).await.unwrap();
        r.clock.advance(2 * 24 * 3600);
        super::health::tick(&r.state).await;
        assert_eq!(read(&r.state, &r.sam).await.health.health, Some(GoalHealthValue::OffTrack));
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let restored = read(&r.state, &r.sam).await;
        assert_eq!(restored.terms.version, 3);
        assert_eq!(restored.title, "Launch plan");
        assert_eq!(restored.state, GoalState::Active);
        assert_eq!(restored.health.health, Some(GoalHealthValue::AtRisk));
        super::health::assert_recipients(f, "NotMeRequest", &[restored.owner.id]).await;
        assert_eq!(restored.terms.checks.len(), 1);
        assert!(restored.terms.made.taken_back.is_some());
        assert_eq!(
            restored.terms.made.taken_back.as_ref().unwrap().words,
            "Version 2 taken back by sam (Not me)"
        );
        let browser = Caller { channel: Some(ActorChannel::Web), ..r.sam.clone() };
        approve(&r.state, &browser, &key, 2, None).await.unwrap();
        assert_eq!(read(&r.state, &r.sam).await.terms.checks.len(), 2);
    }).await;
}

#[tokio::test]
async fn not_me_opens_reversing_change_after_later_version() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let proposed = propose(
            &r.state,
            &r.quill,
            change(1, json!({"title":"Small release"})),
        )
        .await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Approved"))
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                change_goal(
                    w,
                    &r.sam,
                    SPACE,
                    "G-1",
                    GoalChanges {
                        version: 2,
                        cadence: Some("monthly".into()),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let current = read(&r.state, &r.sam).await;
        assert_eq!(current.title, "Small release");
        assert_eq!(current.terms.cadence, "monthly");
        let reversal = request(&current);
        let detail = serde_json::to_value(
            read_person_request(&r.state, &r.sam, SPACE, &reversal)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail["decisions"][1]["label"], "Dismiss");
        dismiss(&r.state, &r.sam, reversal).await;
        assert_eq!(read(&r.state, &r.sam).await.state, GoalState::Active);
    })
    .await;
}

async fn planned_tree(
    f: &Fixture,
    state: &LibraryState,
    agent: &Caller,
) -> (lorebay_core::CreatedTask, lorebay_core::CreatedTask) {
    let root = super::tasks::start(state, agent, SPACE, "Prepare release", None).await;
    let planned = super::tasks::try_plan(
        state,
        (agent, SPACE),
        root.task_id.expose(),
        "Ship release",
        None,
    )
    .await
    .unwrap();
    state
        .run_write(async |w| lorebay_core::claim_task(w, agent, target(&planned)).await)
        .await
        .unwrap();
    let child = super::tasks::try_plan(
        state,
        (agent, SPACE),
        planned.task_id.expose(),
        "Publish notes",
        None,
    )
    .await
    .unwrap();
    file_and_offer(f, state, agent, &planned).await;
    assert!(
        lorebay_core::read_task(state, agent, SPACE, &child.key, None)
            .await
            .unwrap()
            .task
            .goal
            .is_none()
    );
    (planned, child)
}

async fn file_and_offer(
    f: &Fixture,
    state: &LibraryState,
    agent: &Caller,
    planned: &lorebay_core::CreatedTask,
) {
    state
        .run_write(async |w| {
            lorebay_core::change_task(
                w,
                agent,
                target(planned),
                lorebay_core::TaskChanges::builder()
                    .goal(lorebay_core::TaskGoalChange::Under("G-1".into()))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let recipient = member(f, "planner", SpaceRole::Contributor).await;
    state
        .run_write(async |w| {
            lorebay_core::offer_task(
                w,
                agent,
                SPACE,
                lorebay_core::OfferTask::builder()
                    .task_id(Secret::from(planned.task_id.expose().to_owned()))
                    .to(recipient.person_id().to_owned())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn approved_proposed_drop_names_no_health_recipient() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        r.clock.advance(25 * 3600);
        super::health::tick(&r.state).await;
        assert_eq!(
            read(&r.state, &r.sam).await.health.health,
            Some(GoalHealthValue::AtRisk)
        );
        let proposed = propose(
            &r.state,
            &r.quill,
            change(1, json!({"drop":"No launch is needed"})),
        )
        .await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Drop it"))
            .await
            .unwrap();
        let dropped = read(&r.state, &r.sam).await;
        assert_eq!(dropped.state, GoalState::Dropped);
        assert!(dropped.health.health.is_none());
        super::health::assert_recipients(f, "ApproveGoal", &[]).await;
    })
    .await;
}

#[tokio::test]
async fn proposed_drop_says_what_approving_does() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        f.state
            .run_write(async |w| lorebay_core::pursue_goal(w, &f.agent, at("G-1")).await)
            .await
            .unwrap();
        let (planned, child) = planned_tree(f, &f.state, &f.agent).await;
        f.state
            .run_write(async |w| {
                add_finding(w, &f.person, at("G-1"), "C-1", super::findings::pass()).await
            })
            .await
            .unwrap();
        let goal = read(&f.state, &f.person).await;
        let achievement = goal.waiting[0].expect_full().request.key.clone();
        let proposed = propose(
            &f.state,
            &f.agent,
            change(1, json!({"drop":"The release is no longer needed"})),
        )
        .await;
        let key = request(&proposed);
        let detail = serde_json::to_value(
            read_person_request(&f.state, &f.person, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(
            detail["words"]["proposals"][0]["effects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e.as_str().unwrap().contains("cancels"))
        );
        approve(&f.state, &f.person, &key, 1, None).await.unwrap();
        let approved = read_person_request(&f.state, &f.person, SPACE, &key)
            .await
            .unwrap();
        assert_eq!(approved.details.resolution.unwrap().drops_goal, Some(true));
        let dropped = read(&f.state, &f.person).await;
        assert_eq!(dropped.state, GoalState::Dropped);
        assert!(dropped.pursuer.is_none());
        let ended = read_person_request(&f.state, &f.person, SPACE, &achievement)
            .await
            .unwrap();
        assert_eq!(ended.details.status, PersonRequestStatus::Stale);
        assert!(dropped.confirmation.is_none());
        assert!(dropped.waiting.is_empty());
        assert_canceled(&f.state, &f.person, [planned, child]).await;
    })
    .await;
}

#[tokio::test]
async fn not_me_on_a_drop_reopens_goal_and_lists_canceled_tasks() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let (planned, child) = planned_tree(f, &r.state, &r.quill).await;
        let proposed = propose(
            &r.state,
            &r.quill,
            change(1, json!({"drop":"No launch is needed"})),
        )
        .await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Drop it"))
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let goal = read(&r.state, &r.sam).await;
        assert_eq!(goal.state, GoalState::Active);
        let taken_back = goal.terms.made.taken_back.unwrap();
        assert_eq!(taken_back.words, "Drop taken back by sam (Not me)");
        let tasks = taken_back.canceled_tasks;
        assert!(tasks.iter().any(|task| task.key == planned.key));
        assert!(tasks.iter().any(|task| task.key == child.key));
        assert_canceled(&r.state, &r.sam, [planned, child]).await;
    })
    .await;
}

async fn declined(r: &super::confirming::RelayTeam) -> (String, String) {
    let proposed = propose(
        &r.state,
        &r.quill,
        change(1, json!({"title":"Small launch"})),
    )
    .await;
    let key = request(&proposed);
    let id = proposed.waiting[0].expect_full().request.id.to_string();
    r.state
        .run_write(async |w| {
            decline_goal(
                w,
                &r.juno,
                at("G-1"),
                GoalDecline {
                    from_step_up_page: false,
                    request: Some(key.clone()),
                    version: Some(1),
                    reason: "Later".into(),
                    quote: Some("Later".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    (key, id)
}

#[tokio::test]
async fn declined_change_waits_again_when_taken_back() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let (key, id) = declined(&r).await;
        let detail = serde_json::to_value(
            read_person_request(&r.state, &r.sam, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail["resolution"]["not_me"]["mode"], "hold");
        let web = Caller {
            channel: Some(ActorChannel::Web),
            ..r.sam.clone()
        };
        let decision = super::proposing::relayed_decision(&r, &key).await;
        let hold = lorebay_core::NotMeRequestInput {
            hold: Some(true),
            ..super::confirming::void_input(&decision.to_string())
        };
        r.state
            .run_write(async |w| {
                lorebay_core::not_me_request(
                    w,
                    &web,
                    PersonRequestTarget::Space {
                        space: SPACE,
                        request: &key,
                    },
                    hold,
                )
                .await
            })
            .await
            .unwrap();
        backdate(f, &id).await.unwrap();
        let jobs = settlement_job_with(f, r.state.clone()).await.unwrap();
        wait_for_events(&f.database, 1, |event| {
            event.kind == "request.decision_voided"
        })
        .await
        .unwrap();
        jobs.stop().await;
        let pending = serde_json::to_value(
            read_person_request(&r.state, &r.sam, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["waits_on"]["id"], r.sam.person_id());
    })
    .await;
}

#[tokio::test]
async fn declined_change_goes_stale_when_taken_back_after_new_terms() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let (key, _) = declined(&r).await;
        r.state
            .run_write(async |w| {
                change_goal(
                    w,
                    &r.sam,
                    SPACE,
                    "G-1",
                    GoalChanges {
                        version: 1,
                        title: Some("Owner's launch".into()),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        let input = super::confirming::void_input(&decision.to_string());
        r.state
            .run_write(async |w| {
                lorebay_core::not_me_request(
                    w,
                    &r.sam,
                    lorebay_core::PersonRequestTarget::Space {
                        space: SPACE,
                        request: &key,
                    },
                    input,
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(
            approve(&r.state, &r.sam, &key, 1, None)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "request.already_stale"
        );
        let arrivals = deliver_ordinary_arrivals(&r.state, &r.quill).await.unwrap();
        assert!(arrivals.items.iter().any(|a| {
            a.words
                .as_deref()
                .is_some_and(|s| s.contains("propose the change again"))
        }));
    })
    .await;
}

#[tokio::test]
async fn owner_terms_edit_makes_changes_stale() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let pending = request(
            &propose(
                &f.state,
                &f.agent,
                change(1, json!({"title":"Another launch"})),
            )
            .await,
        );
        f.state
            .run_write(async |w| {
                change_goal(
                    w,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalChanges {
                        version: 1,
                        title: Some("Owner's launch".into()),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(
            approve(&f.state, &f.person, &pending, 1, None)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "request.already_stale"
        );
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &pending,
        };
        let refused = f
            .state
            .run_write(async |w| withdraw_person_request(w, &f.agent, target, None).await)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "request.already_stale");
        let arrivals = deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap();
        assert!(arrivals.items.iter().any(|a| {
            a.words
                .as_deref()
                .is_some_and(|s| s.contains("propose the change again"))
        }));
    })
    .await;
}

async fn assert_canceled(
    state: &LibraryState,
    person: &Caller,
    tasks: [lorebay_core::CreatedTask; 2],
) {
    for task in tasks {
        assert_eq!(
            lorebay_core::read_task(state, person, SPACE, &task.key, None)
                .await
                .unwrap()
                .task
                .state,
            lorebay_core::TaskState::Canceled
        );
    }
}

async fn assert_stale_notice(state: &LibraryState, agent: &Caller) {
    let arrivals = deliver_ordinary_arrivals(state, agent).await.unwrap();
    assert!(
        arrivals.items.iter().any(|a| {
            a.words
                .as_deref()
                .is_some_and(|s| s.contains("propose the change again"))
        }),
        "{arrivals:?}"
    );
}

async fn dismiss(state: &LibraryState, caller: &Caller, reversal: String) {
    state
        .run_write(async |w| {
            decline_goal(
                w,
                caller,
                at("G-1"),
                GoalDecline {
                    from_step_up_page: false,
                    request: Some(reversal),
                    version: Some(1),
                    reason: "Keep the later terms".into(),
                    quote: None,
                },
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn agent_withdraws_pending_goal_change() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let key = request(
            &propose(
                &f.state,
                &f.agent,
                change(1, json!({"title":"Smaller scope"})),
            )
            .await,
        );
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &key,
        };
        let withdrawn = f
            .state
            .run_write(async |w| withdraw_person_request(w, &f.agent, target, None).await)
            .await
            .unwrap();
        assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
        let err = approve(&f.state, &f.person, &key, 1, None)
            .await
            .unwrap_err();
        assert_eq!(
            err.problem().unwrap().code.code,
            "request.already_withdrawn"
        );
    })
    .await;
}

#[tokio::test]
async fn approval_refuses_demoted_check_decider_or_gate_person() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let proposed = propose(&f.state, &f.agent, change(1, json!({"checks":[{"kind":"judgment","decider":dana.person_id(),"wording":{"parts":[{"quoted":"Approved by Dana"}]}}],"gate":{"wording":{"parts":[{"quoted":"Before shipping"}]},"person":dana.person_id()}}))).await;
        let key = request(&proposed);
        change_space_member_role(&f.state, &f.person, SPACE, "dana", SpaceRole::Viewer).await.unwrap();
        let edit: lorebay_core::GoalEditReviewInput = serde_json::from_value(
            json!({"request": key, "version": 1, "gates": {"add": {"wording": "Gate", "person": "dana"}}}),
        )
        .unwrap();
        assert_eq!(
            edit_review(&f.state, &f.person, edit)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "validation.failed"
        );
        let err = approve(&f.state, &f.person, &key, 1, None).await.unwrap_err();
        assert_eq!(err.problem().unwrap().code.code, "goal.decider_not_allowed");
    })
    .await;
}

#[tokio::test]
async fn change_difference_tags_budget_add_and_clear() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let add_key = request(&propose(&f.state, &f.agent, change(1, json!({"budget":{"amount":400,"unit":"USD ","words":{"parts":[{"quoted":"400 USD"}]}}}))).await);
        let added = serde_json::to_value(read_person_request(&f.state, &f.person, SPACE, &add_key).await.unwrap()).unwrap();
        assert!(added["words"]["proposals"][0]["difference"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("makes it harder")), "{added}");
        assert_eq!(added["words"]["proposals"][0]["goal"]["spend"]["budget"]["amount"], 400.0);
        assert_eq!(added["words"]["proposals"][0]["goal"]["spend"]["budget"]["unit"], "USD");
        approve(&f.state, &f.person, &add_key, 1, None).await.unwrap();
        let hidden_key = request(&propose(&f.state, &f.agent, change(2, json!({"budget":{"amount":400,"unit":"USD \u{200b}","words":{"parts":[{"quoted":"400 USD"}]}}}))).await);
        let hidden = serde_json::to_value(read_person_request(&f.state, &f.person, SPACE, &hidden_key).await.unwrap()).unwrap();
        assert_eq!(hidden["words"]["proposals"][0]["goal"]["spend"]["budget"]["unit"], "USD");
        let clear_key = request(&propose(&f.state, &f.agent, change(2, json!({"budget":null}))).await);
        let cleared = serde_json::to_value(read_person_request(&f.state, &f.person, SPACE, &clear_key).await.unwrap()).unwrap();
        assert!(cleared["words"]["proposals"][0]["goal"]["spend"]["budget"].is_null());
        assert!(cleared["words"]["proposals"][0]["difference"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("makes it easier")), "{cleared}");
    })
    .await;
}

#[tokio::test]
async fn not_me_reversing_change_keeps_removed_checks_and_valid_findings() {
    databases(async |f| {
        let r = super::confirming::relay_setup(f, vec![super::findings::pass_fail("Check one"), super::findings::pass_fail("Check two"), super::findings::pass_fail("Check three")], (false, true)).await;
        r.state.run_write(async |w| add_finding(w, &r.sam, at("G-1"), "C-2", super::findings::pass()).await).await.unwrap();
        let proposed = propose(&r.state, &r.quill, change(1, json!({"title":"Small release","remove":["C-2"],"checks":[{"check":"C-3","evidence_needed":{"parts":[{"quoted":"Attach link"}]}}]}))).await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Approved")).await.unwrap();
        r.state.run_write(async |w| change_goal(w, &r.sam, SPACE, "G-1", GoalChanges { version: 2, checks: vec![GoalCheckChange { check: Some("C-1".into()), wording: Some("Check one v3".into()), ..Default::default() }], remove: vec!["C-3".into()], ..Default::default() }).await).await.unwrap();
        r.state.run_write(async |w| add_finding(w, &r.sam, at("G-1"), "C-1", NewFinding { wording_version: Some(3), ..super::findings::pass() }).await).await.unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let reversal = request(&read(&r.state, &r.sam).await);
        let detail = serde_json::to_value(read_person_request(&r.state, &r.sam, SPACE, &reversal).await.unwrap()).unwrap();
        let checks = detail["words"]["proposals"][0]["goal"]["terms"]["checks"].as_array().unwrap();
        assert_eq!(checks.len(), 2, "{checks:?}");
        assert_eq!(checks[0]["state"], "passed", "{checks:?}");
        assert_eq!(checks[1]["state"], "not_checked", "{checks:?}");
        assert!(detail["words"]["proposals"][0]["effects"].as_array().unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn reworded_passing_check_shows_reset_and_effects_in_request_detail() {
    databases(async |f| {
        let r = super::confirming::relay_setup(f, vec![super::findings::pass_fail("The release is usable")], (false, true)).await;
        let key = request(&propose(&r.state, &r.quill, change(1, json!({"checks":[{"check":"C-1","wording":{"parts":[{"quoted":"Partners can use the release"}]}}]}))).await);
        let detail = serde_json::to_value(read_person_request(&r.state, &r.sam, SPACE, &key).await.unwrap()).unwrap();
        let proposal = &detail["words"]["proposals"][0];
        let reset = proposal["goal"]["terms"]["checks"][0]["reset"].as_str().unwrap_or("");
        assert!(reset.contains("on version 1"), "{proposal}");
        assert!(
            proposal["effects"].as_array().unwrap().iter().any(|e| {
                e.as_str().is_some_and(|text| {
                    text.starts_with("C-1: ")
                        && text.contains("passed")
                        && text.contains("not_checked")
                        && text.contains(reset)
                })
            }),
            "{proposal}"
        );
        let approval: GoalApproval = serde_json::from_value(json!({"request":key,"version":1,"due":"2099-12-30","checks":[{"check":"C-1","wording":"The release is usable"}]})).unwrap();
        let ConfirmGoalOutcome::Done(saved) = approve_edit(&r.state, &r.sam, approval).await.unwrap() else {
            panic!("unexpected wait");
        };
        assert_eq!(saved.terms.checks[0].state, "passed");
        let second = request(&propose(&r.state, &r.quill, change(saved.terms.version, json!({"checks":[{"check":"C-1","wording":{"parts":[{"quoted":"Partners verify the release"}]}}]}))).await);
        super::proposing::revise(&r.state, &r.quill, &second, json!({"due":"2099-12-29","checks":[{"check":"C-1","wording":{"parts":[{"quoted":"The release is usable"}]}}]})).await.unwrap();
        let ConfirmGoalOutcome::Done(saved) = approve(&r.state, &r.sam, &second, 2, None).await.unwrap() else {
            panic!("unexpected wait");
        };
        assert_eq!(saved.terms.checks[0].state, "passed");
    })
    .await;
}

#[tokio::test]
async fn generated_target_words_stay_inferred_after_approval() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates { decision_pages: DecisionPages { step_up: true, ..Default::default() }, ..Default::default() });
        let original = state.run_write(async |w| set_goal(w, &f.person, SPACE, input()).await).await.unwrap();
        let mut target = json!({"name":"Load time","unit":"ms","direction":"at_most","baseline":180,"target":120});
        let proposed = propose(&state, &f.agent, change(1, json!({"checks":[{"kind":"target","target":target},{"kind":"target","target":target,"wording":{"parts":[{"quoted":"Load is fast"}]}}]}))).await;
        let key = request(&proposed);
        let detail = serde_json::to_value(read_person_request(&state, &f.person, SPACE, &key).await.unwrap()).unwrap();
        let draft = &detail["words"]["proposals"][0]["goal"];
        let checks = &draft["terms"]["checks"];
        let inferred = checks[1]["wording"].clone();
        assert!(inferred["parts"][0]["inferred"].is_string());
        assert!(inferred["parts"][0].get("by").is_none());
        assert_eq!(checks[0]["wording"], serde_json::to_value(&original.terms.checks[0]).unwrap()["wording"]);
        assert_eq!(checks[2]["wording"]["parts"][0]["quoted"], "Load is fast");
        let quoted = checks[2]["wording"].clone();
        assert!(!quoted["parts"][0]["by"].is_null());
        assert_eq!(draft["checks_passed"], "Checks 0 of 3");
        approve(&state, &f.person, &key, 1, None).await.unwrap();
        assert_eq!(serde_json::to_value(read(&state, &f.person).await).unwrap()["terms"]["checks"][1]["wording"], inferred);
        target["target"] = json!(100);
        let proposed = propose(&state, &f.agent, change(2, json!({"checks":[{"check":"C-3","target":target}]}))).await;
        let key = request(&proposed);
        let detail = serde_json::to_value(read_person_request(&state, &f.person, SPACE, &key).await.unwrap()).unwrap();
        assert_eq!(detail["words"]["proposals"][0]["goal"]["terms"]["checks"][2]["wording"], quoted);
        let browser = Caller { channel: Some(ActorChannel::Web), person_sign_in_id: Some(Uuid::now_v7().to_string()), ..f.person.clone() };
        assert!(matches!(approve_stepped_change(&state, &browser, &proposed).await, ConfirmGoalOutcome::Done(_)));
        assert_eq!(serde_json::to_value(read(&state, &f.person).await).unwrap()["terms"]["checks"][2]["wording"], quoted);
        let proposed = propose(&state, &f.agent, change(3, json!({"checks":[{"check":"C-2","target":target}]}))).await;
        let detail = serde_json::to_value(read_person_request(&state, &f.person, SPACE, &request(&proposed)).await.unwrap()).unwrap();
        let wording = &detail["words"]["proposals"][0]["goal"]["terms"]["checks"][1]["wording"];
        assert!(wording["parts"][0]["inferred"].is_string());
        assert_ne!(*wording, inferred);
    }).await;
}

#[tokio::test]
async fn reversing_change_cannot_remove_last_check() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let key = request(
            &propose(
                &r.state,
                &r.quill,
                change(
                    1,
                    json!({"checks":[{"wording":{"parts":[{"quoted":"The export opens"}]}}]}),
                ),
            )
            .await,
        );
        approve(&r.state, &r.juno, &key, 1, Some("Approved"))
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                change_goal(
                    w,
                    &r.sam,
                    SPACE,
                    "G-1",
                    GoalChanges {
                        version: 2,
                        remove: vec!["C-1".into()],
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let before = read(&r.state, &r.sam).await;
        let err = approve(&r.state, &r.sam, &request(&before), 1, None)
            .await
            .unwrap_err();
        assert_eq!(err.problem().unwrap().code.code, "validation.failed");
        let after = read(&r.state, &r.sam).await;
        assert_eq!(after.terms.version, before.terms.version);
        assert_eq!(after.terms.checks.len(), 1);
        assert_eq!(
            serde_json::to_value(after.waiting).unwrap(),
            serde_json::to_value(before.waiting).unwrap()
        );
    })
    .await;
}

#[tokio::test]
async fn reversing_change_restores_budget_and_check_requirements_together() {
    databases(async |f| {
        let r = super::confirming::relay_setup(f, vec![super::findings::pass_fail("The release is usable")], (false,false)).await;
        let mut terms = input();
        terms.budget = Some(lorebay_core::NewGoalBudget { amount:400.0, unit:"USD".into(), words:None });
        r.state.run_write(async |w| set_goal(w, &r.sam, SPACE, terms).await).await.unwrap();
        let goal = super::pursuit::at("G-2");
        let proposed = r.state.run_write(async |w| propose_goal_change(w, &r.quill, goal, change(1, json!({"checks":[{"check":"C-1","evidence_needed":{"parts":[{"quoted":"Link the release notes"}]}}],"budget":{"amount":200,"unit":"USD"}}))).await).await.unwrap();
        let key = request(&proposed);
        let approval = GoalApproval { edit: Default::default(), from_step_up_page:false, request:Some(key.clone()), version:1, quote:Some("Approved".into()) };
        r.state.run_write(async |w| approve_goal(w, &r.juno, goal, approval).await).await.unwrap();
        r.state.run_write(async |w| change_goal(w, &r.sam, SPACE, "G-2", GoalChanges { version:2, cadence:Some("monthly".into()), budget:Some(None), ..Default::default() }).await).await.unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let current = get_goal(&r.state, &r.sam, SPACE, "G-2", None).await.unwrap().goal;
        let approval = GoalApproval { edit: Default::default(), from_step_up_page:false, request:Some(request(&current)), version:1, quote:None };
        let ConfirmGoalOutcome::Done(saved) = r.state.run_write(async |w| approve_goal(w, &r.sam, goal, approval).await).await.unwrap() else { panic!("unexpected wait") };
        assert_eq!(saved.terms.budget.as_ref().unwrap().amount, 400.0);
        assert_eq!(saved.terms.budget.as_ref().unwrap().unit, "USD");
        assert_eq!(serde_json::to_value(&saved.terms.checks[0].evidence_needed).unwrap(), serde_json::to_value(&proposed.terms.checks[0].evidence_needed).unwrap());
    }).await;
}

#[tokio::test]
async fn revised_change_uses_new_version_and_stale_change_cannot_be_revised() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let goal = propose(
            &f.state,
            &f.agent,
            change(1, json!({"title":"Small launch"})),
        )
        .await;
        let key = request(&goal);
        let mut invalid = super::proposing::revision(json!({"title":"Small launch"}));
        invalid.rationale = Some("x".repeat(f.state.settings().core.texts.reason + 1));
        let error = f
            .state
            .run_write(async |w| {
                lorebay_core::revise_person_request(w, &f.agent, SPACE, &key, invalid).await
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        super::proposing::revise(&f.state, &f.agent, &key, json!({"due":"2099-12-30"}))
            .await
            .unwrap();
        assert_eq!(
            approve(&f.state, &f.person, &key, 1, None)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "goal.version_changed"
        );
        f.state
            .run_write(async |w| {
                change_goal(
                    w,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalChanges {
                        version: 1,
                        title: Some("Competing edit".into()),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        let stale =
            super::proposing::revise(&f.state, &f.agent, &key, json!({"title":"Try again"}))
                .await
                .unwrap_err();
        assert_eq!(stale.code(), "request.already_stale");
    })
    .await;
}

#[tokio::test]
async fn owner_sees_review_before_approving_without_changing_proposal() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = super::pursuit::clocked(f);
        state.run_write(async |w| set_goal(w, &f.person, SPACE, input()).await).await.unwrap();
        let goal = propose(&state, &f.agent, change(1, json!({"title":"Small launch","outcome":{"parts":[{"inferred":"Ship a focused launch"}]},"constraints":{"parts":[{"inferred":"Keep existing clients"}]},"budget":{"amount":400,"unit":"USD","words":{"parts":[{"inferred":"400 USD"}]}},"gate":{"wording":{"parts":[{"inferred":"Before publishing"}]},"person":f.person.person_id()}}))).await;
        let key = request(&goal);
        let input: lorebay_core::GoalEditReviewInput =
            serde_json::from_value(json!({"request":key,"version":1,"due":"2099-12-30"})).unwrap();
        let review = edit_review(&state, &f.person, input.clone()).await.unwrap();
        let mut noop = input.clone();
        noop.edit = serde_json::from_value(json!({"due":goal.terms.deadline,"outcome":"Ship a focused launch","constraints":"Keep existing clients","budget":{"amount":400,"unit":"USD","words":"400 USD"},"gates":{"edit":{"gate":"1","wording":"Before publishing"}}})).unwrap();
        let mut no_edit = input.clone();
        no_edit.edit = Default::default();
        for unedited in [noop, no_edit] {
            assert!(edit_review(&state, &f.person, unedited).await.unwrap().edit_hash.is_none());
        }
        assert!(review.difference.iter().any(|line| line.contains("2099-12-30")));
        assert!(review.title.is_some());
        assert!(review.terms.as_ref().is_some_and(|t| t.checks.iter().all(|c| !c.state.is_empty())));
        assert_unapplied(&state, &f.person, &goal, &key).await;
        let denied = edit_review(&state, &f.agent, input.clone()).await.unwrap_err();
        assert_eq!(denied.problem().unwrap().code.code, "caller.person_only");
        let approval = GoalApproval { from_step_up_page: false, request: Some(key.clone()), version: 1, quote: None, edit: input.edit };
        let ConfirmGoalOutcome::Done(saved) =
            assert_repeated_goal_edit(&state, &f.person, approval).await
        else { panic!("unexpected wait") };
        assert_eq!(saved.terms.deadline.as_deref(), Some("2099-12-30"));
        assert!(saved.terms.made.edited.is_some());
        assert_eq!(read_person_request(&state, &f.person, SPACE, &key).await.unwrap().details.resolution.unwrap().edited, Some(true));
        let next = propose(&state, &f.agent, change(saved.terms.version, json!({"title":"Follow-up launch"}))).await;
        let next_key = request(&next);
        let ConfirmGoalOutcome::Done(saved) = approve(&state, &f.person, &next_key, 1, None).await.unwrap() else { panic!("unexpected wait") };
        assert!(saved.terms.made.edited.is_none());
        assert!(read_person_request(&state, &f.person, SPACE, &next_key).await.unwrap().details.resolution.unwrap().edited.is_none());
        assert_post_midnight_due_retry(&state, &clock, &f.person, &f.agent, saved.terms.version).await;
    })
    .await;
}

#[tokio::test]
async fn edited_rewording_waits_for_exact_review_and_keeps_proposal() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates { decision_pages: DecisionPages {step_up:true, ..Default::default()}, ..Default::default() });
        state.run_write(async |w| set_goal(w, &f.person, SPACE, input()).await).await.unwrap();
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let goal = propose(&state, &f.agent, change(1, json!({"title":"Small launch"}))).await;
        let key = request(&goal);
        let mut approval: GoalApproval = serde_json::from_value(json!({"request":key,"version":1,"checks":[{"check":"C-1","wording":"Partners use the release"},{"wording":"Publish the guide","kind":"judgment","decider":"dana"}],"gates":{"add":{"wording":"Before publishing","person":"dana"}}})).unwrap();
        let ConfirmGoalOutcome::Waiting(wait) = approve_edit(&state, &f.person, approval.clone()).await.unwrap() else { panic!("expected wait") };
        let review = wait.review.unwrap();
        assert!(review.requires_step_up);
        assert!(
            review
                .difference
                .iter()
                .any(|line| line.contains("gate decider") && line.contains("dana") && !line.contains(dana.person_id())),
            "{:?}",
            review.difference
        );
        assert_unapplied(&state, &f.person, &goal, &key).await;
        let browser = Caller {channel:Some(ActorChannel::Web), person_sign_in_id:Some(Uuid::now_v7().to_string()), ..f.person.clone()};
        let reviewed = lorebay_core::review_goal_edits(&state, &browser, SPACE, "G-1", lorebay_core::GoalEditReviewInput {request:key.clone(),version:1,edit:approval.edit.clone()}).await.unwrap();
        assert_eq!(review.edit_hash, reviewed.edit_hash);
        let id = goal.waiting[0].expect_full().request.id;
        lorebay_core::record_step_up_opener(&state, &f.person, id, None, Some(&approval)).await.unwrap();
        let request = read_person_request(&state, &browser, SPACE, &key).await.unwrap();
        let page = lorebay_core::read_request_step_up(&state, &browser, &request).await.unwrap().unwrap();
        assert_eq!(page.edit.unwrap().review.edit_hash, review.edit_hash);
        assert_eq!(page.decisions.iter().filter(|d| d.decision.operation == "approve_goal").count(), 1);
        assert!(page.decisions[0].decision.requires_step_up);
        state.run_write(async |w| create_step_up(w, &browser, CreateStepUpInput::builder().request_id(id).goal_id(None).target(StepUpTarget::GoalChange {version:1, edit_hash:review.edit_hash.as_deref()}).build()).await).await.unwrap();
        approval.from_step_up_page = true;
        let mut other = approval.clone(); other.edit.title = Some("Other edits".into());
        assert!(matches!(approve_edit(&state, &browser, other).await.unwrap(), ConfirmGoalOutcome::Waiting(_)));
        let ConfirmGoalOutcome::Done(saved) = approve_edit(&state, &browser, approval.clone()).await.unwrap() else { panic!("unexpected wait") };
        assert_eq!(saved.terms.checks.len(), 2);
        assert!(saved.terms.made.edited.is_some());
        change_space_member_role(&state, &f.person, SPACE, "dana", SpaceRole::Viewer).await.unwrap();
        assert!(matches!(approve_edit(&state, &browser, approval).await.unwrap(), ConfirmGoalOutcome::Done(_)));
    }).await;
}

#[tokio::test]
async fn carried_edit_clearing_rewording_drops_step_up_requirement() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates { decision_pages: DecisionPages { step_up: true, ..Default::default() }, ..Default::default() });
        let initial = state.run_write(async |w| set_goal(w, &f.person, SPACE, input()).await).await.unwrap();
        let original_wording: String = initial.terms.checks[0].wording.parts.iter().map(|p| match p { lorebay_core::GoalTextPart::Quoted { quoted, .. } => quoted.as_str(), lorebay_core::GoalTextPart::Inferred { inferred } => inferred.as_str() }).collect();
        let goal = propose(&state, &f.agent, change(1, json!({"checks":[{"check":"C-1","wording":{"parts":[{"inferred":"Partners test the launch"}]}}]}))).await;
        let key = request(&goal);
        let approval: GoalApproval = serde_json::from_value(json!({"request":key,"version":1,"checks":[{"check":"C-1","wording":original_wording}]})).unwrap();
        let id = goal.waiting[0].expect_full().request.id;
        lorebay_core::record_step_up_opener(&state, &f.person, id, None, Some(&approval)).await.unwrap();
        let browser = Caller { channel: Some(ActorChannel::Web), person_sign_in_id: Some(Uuid::now_v7().to_string()), ..f.person.clone() };
        let req = read_person_request(&state, &browser, SPACE, &key).await.unwrap();
        let page = lorebay_core::read_request_step_up(&state, &browser, &req).await.unwrap().unwrap();
        assert!(!page.edit.unwrap().review.requires_step_up);
        let approve_step = page.decisions.iter().find(|d| d.decision.operation == "approve_goal").unwrap();
        assert!(!approve_step.decision.requires_step_up);
        assert!(!approve_step.fresh_sign_in);
    }).await;
}

#[tokio::test]
async fn proposed_drop_takes_no_edits() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let goal = propose(
            &f.state,
            &f.agent,
            change(1, json!({"drop":"No longer needed"})),
        )
        .await;
        let key = request(&goal);
        let denied =
            super::proposing::revise(&f.state, &f.agent, &key, json!({"title":"Ignored title"}))
                .await
                .unwrap_err();
        assert_eq!(denied.code(), "validation.failed");
        let input = lorebay_core::GoalEditReviewInput {
            request: key.clone(),
            version: 1,
            edit: serde_json::from_value(json!({"due":"2099-12-30"})).unwrap(),
        };
        let denied = edit_review(&f.state, &f.person, input.clone())
            .await
            .unwrap_err();
        assert_eq!(denied.problem().unwrap().code.code, "validation.failed");
        let approval = GoalApproval {
            from_step_up_page: false,
            request: Some(key.clone()),
            version: 1,
            quote: None,
            edit: input.edit,
        };
        let denied = approve_edit(&f.state, &f.person, approval)
            .await
            .unwrap_err();
        assert_eq!(denied.problem().unwrap().code.code, "validation.failed");
        assert_eq!(
            read_person_request(&f.state, &f.person, SPACE, &key)
                .await
                .unwrap()
                .details
                .status,
            PersonRequestStatus::Pending
        );
    })
    .await;
}

async fn edit_review(
    state: &LibraryState,
    caller: &Caller,
    input: lorebay_core::GoalEditReviewInput,
) -> Result<lorebay_core::EditReview, GoalError> {
    lorebay_core::review_goal_edits(state, caller, SPACE, "G-1", input).await
}

async fn approve_edit(
    state: &LibraryState,
    caller: &Caller,
    input: GoalApproval,
) -> Result<ConfirmGoalOutcome, GoalError> {
    state
        .run_write(async |w| approve_goal(w, caller, at("G-1"), input).await)
        .await
}

async fn assert_post_midnight_due_retry(
    state: &LibraryState,
    clock: &StepClock,
    person: &Caller,
    agent: &Caller,
    terms_version: i64,
) {
    let due_today = propose(
        state,
        agent,
        change(terms_version, json!({"title":"Today launch"})),
    )
    .await;
    let mut approval: GoalApproval = serde_json::from_value(
        json!({"request":request(&due_today),"version":1,"due":"2026-12-01"}),
    )
    .unwrap();
    assert!(matches!(
        approve_edit(state, person, approval.clone()).await.unwrap(),
        ConfirmGoalOutcome::Done(_)
    ));
    clock.advance(25 * 3600);
    assert!(matches!(
        approve_edit(state, person, approval.clone()).await.unwrap(),
        ConfirmGoalOutcome::Done(_)
    ));
    approval.edit.due = Some("2026-12-02".into());
    assert_eq!(
        approve_edit(state, person, approval)
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "request.already_decided"
    );
}

async fn assert_repeated_goal_edit(
    state: &LibraryState,
    caller: &Caller,
    approval: GoalApproval,
) -> ConfirmGoalOutcome {
    let outcome = approve_edit(state, caller, approval.clone()).await.unwrap();
    assert!(matches!(
        approve_edit(state, caller, approval.clone()).await.unwrap(),
        ConfirmGoalOutcome::Done(_)
    ));
    let mut changed = approval;
    changed.edit.due = Some("2099-12-29".into());
    for edit in [changed.edit.clone(), Default::default()] {
        changed.edit = edit;
        assert_eq!(
            approve_edit(state, caller, changed.clone())
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "request.already_decided"
        );
    }
    outcome
}

async fn assert_unapplied(state: &LibraryState, caller: &Caller, goal: &Goal, key: &str) {
    let current = read(state, caller).await;
    assert_eq!(current.terms.version, goal.terms.version);
    assert_eq!(current.terms.deadline, goal.terms.deadline);
    let request = read_person_request(state, caller, SPACE, key)
        .await
        .unwrap();
    assert_eq!(request.details.target.as_ref().unwrap().version, Some(1));
}

#[tokio::test]
async fn not_me_after_conversion_preserves_standing_deadline_and_cadence() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let proposed = propose(
            &r.state,
            &r.quill,
            change(
                1,
                json!({"title":"Small release","due":"2098-12-30","cadence":"monthly"}),
            ),
        )
        .await;
        let key = request(&proposed);
        approve(&r.state, &r.juno, &key, 1, Some("Approved"))
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                lorebay_core::make_goal_standing(
                    w,
                    &r.sam,
                    SPACE,
                    "G-1",
                    lorebay_core::GoalStandingInput {
                        period: "day".into(),
                        budget: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let current = read(&r.state, &r.sam).await;
        let ConfirmGoalOutcome::Done(saved) =
            approve(&r.state, &r.sam, &request(&current), 1, None)
                .await
                .unwrap()
        else {
            panic!("unexpected wait")
        };
        assert_eq!(saved.title, "Launch plan");
        assert!(saved.terms.deadline.is_none());
        assert_eq!(saved.terms.cadence, "daily");
        assert_eq!(saved.standing.unwrap().period, "day");
    })
    .await;
}
