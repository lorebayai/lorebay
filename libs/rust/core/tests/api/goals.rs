use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

mod attached_files;
mod bearings;
mod blocking;
mod catch_up;
mod changes;
mod confirming;
mod departure;
mod digest;
mod findings;
mod gates;
mod health;
mod history;
mod offers;
mod outline;
mod outline_text;
mod plans;
mod proposed_changes;
mod proposing;
mod pursuit;
pub(crate) mod rounds;
mod spend;
mod sponsor_questions;
mod standing;
mod tasks;
pub(crate) mod updates;
mod verifying;

use lorebay_core::{
    Caller, Goal, GoalAccept, GoalChanges, GoalCheckChange, GoalCheckKind, GoalDecline,
    GoalDirection, GoalDrop, GoalError, GoalOffer, GoalQuery, GoalState, InboxRecordFact,
    InboxRecordRef, LeaveRecipients, LibraryState, LinkKind, LinkReadError, NewGoal, NewGoalBudget,
    NewGoalCheck, NewGoalGate, NewGoalTarget, NotificationObjectKind, NotificationReadCandidate,
    NotificationReadDecision, PageOptions, RemovalConfirmation, SpaceMemberError, SpaceRole,
    accept_goal, add_finding, add_space_member, change_goal, change_space_member_role_in,
    decline_goal, drop_goal, find_link, get_goal, inbox_scope, list_goals, list_namespace_goals,
    offer_goal, read_browser_link, read_inbox_record, read_notifications_in, read_space_member,
    remove_person, remove_space_member_in, resolve_short_link, set_goal,
};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, new_space, org_member, page, uid,
    wait_for_events, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;
use crate::request_reads::RequestReadExt;

pub(super) async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

pub(crate) fn input() -> NewGoal {
    NewGoal {
        period: None,
        offer_to: None,
        title: "Launch plan".into(),
        outcome: "The team can use the release".into(),
        constraints: None,
        checks: vec![NewGoalCheck {
            wording: Some("The release is usable".into()),
            evidence_needed: Some(String::new()),
            kind: None,
            target: None,
            decider: None,
        }],
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: Vec::new(),
    }
}

async fn set(
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    input: NewGoal,
) -> Result<Goal, GoalError> {
    fixture
        .state
        .run_write(async |write| set_goal(write, caller, space, input).await)
        .await
}

async fn member(fixture: &Fixture, name: &str, role: SpaceRole) -> Caller {
    let (person, _) = org_member(
        &fixture.state,
        &TestCallerResolver::default(),
        &fixture.person,
        name,
        &[],
    )
    .await;
    add_space_member(&fixture.state, &fixture.person, SPACE, name, role)
        .await
        .unwrap();
    person
}

#[tokio::test]
async fn set_goal_makes_active_goal_at_terms_v1_owned_by_caller() {
    databases(async |f| {
        f.space().await;
        let mut terms = input();
        terms.budget = Some(NewGoalBudget {
            amount: 100.0,
            unit: "EUR".into(),
            words: None,
        });
        terms.gates.push(NewGoalGate {
            wording: "Ask before spending".into(),
            person: f.person.person_id().into(),
        });
        terms.checks.push(target_check(None));
        terms.checks.push(NewGoalCheck {
            kind: Some(GoalCheckKind::Judgment),
            wording: Some("People can use it".into()),
            target: None,
            evidence_needed: None,
            decider: None,
        });
        let goal = set(f, &f.person, SPACE, terms).await.unwrap();
        assert_eq!(goal.key, "G-1");
        assert_eq!(goal.state, GoalState::Active);
        assert_eq!(goal.owner.id, uid(f.person.person_id()));
        let read = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&goal).unwrap(),
            serde_json::to_value(&read.goal).unwrap()
        );
        let value = serde_json::to_value(read).unwrap();
        assert_record(&value);
        let page = list_goals(&f.state, &f.agent, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        assert_eq!(page.items[0].id, goal.id);
        assert!(!page.can_set);
        let events = wait_for_events(&f.database, 1, |event| event.kind == "goal.set")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.set")
                .count(),
            1
        );
    })
    .await;
}

fn assert_record(value: &Value) {
    assert!(value["short_link"].as_str().unwrap().contains("/g/"));
    assert_eq!(value["terms"]["version"], 1);
    assert_eq!(value["terms"]["cadence"], "weekly");
    assert_eq!(
        value["terms"]["outcome"]["parts"][0]["quoted"],
        "The team can use the release"
    );
    assert_eq!(value["checks_passed"], "Checks 0 of 3");
    assert_eq!(
        value["health"],
        json!({"health":null,"reason":"New · no agent yet","stated":null,"fired":[],"history":[]})
    );
    assert_new_checks(value);
    assert_eq!(value["terms"]["made"]["by"], value["owner"]);
    assert_eq!(value["terms"]["made"]["relayed"], Value::Null);
    assert_eq!(value["terms"]["made"]["edited"], Value::Null);
    for field in [
        "pursuer",
        "released",
        "next_update_due",
        "changes_waiting",
        "confirmation",
        "finished",
        "passed_on",
        "latest_update",
        "doing_now",
    ] {
        assert_eq!(value[field], Value::Null);
    }
    assert_eq!(
        value["spend"],
        json!({"words":"100 EUR budget · nothing reported", "budget": value["terms"]["budget"],"total":null,"other_units":[],"figures":[],"coverage":true,"stopped":[],"bounds":null})
    );
    assert_goal_optional_terms(value);
    assert_eq!(value["waiting"], json!([]));
    assert_eq!(
        value["work"],
        json!({"counts":{"planned":0,"working":0,"waiting":0,"done":0,"failed":0,"canceled":0},"questions":[],"results":[]})
    );
    assert_eq!(
        value["no_agent"]["line"],
        "No agent is working on this yet."
    );
    assert_eq!(value["no_agent"]["prompt"]["words"], "Work on G-1 in team:");
    assert_eq!(value["no_agent"]["needs_connect"], false);
}

fn assert_new_checks(value: &Value) {
    for (number, check) in value["checks"].as_array().unwrap().iter().enumerate() {
        assert_eq!(check["key"], format!("C-{}", number + 1));
        assert_eq!(check["state"], "not_checked");
        assert_eq!(check["wording_version"], 1);
        assert_eq!(check["evidence_needed"], Value::Null);
        assert_eq!(check["reset"], Value::Null);
        assert_eq!(check["findings"], json!([]));
    }
    let lines: Vec<_> = value["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["state_line"])
        .collect();
    let decides = format!(
        "{} decides · not decided yet",
        value["owner"]["name"].as_str().unwrap()
    );
    assert_eq!(
        lines,
        ["Not checked", "No reading yet · at most 120 ms", &decides]
    );
    assert_eq!(
        value["checks"][1]["target"],
        json!({"name":"Latency","unit":"ms","direction":"at_most","baseline":200.0,"target":120.0})
    );
    let mut decider = value["owner"].clone();
    decider["in_place"] = Value::Null;
    assert_eq!(value["checks"][2]["decider"], decider);
}

fn assert_goal_optional_terms(value: &Value) {
    let budget = &value["terms"]["budget"];
    assert_eq!(budget["amount"], 100.0);
    assert_eq!(budget["unit"], "EUR");
    assert_eq!(budget["words"]["parts"][0]["quoted"], "100 EUR");
    assert_eq!(value["terms"]["gates"].as_array().unwrap().len(), 1);
    assert!(value["terms"]["gates"][0]["id"].is_string());
    assert_eq!(value["terms"]["gates"][0]["person"], value["owner"]);
    assert_eq!(
        value["terms"]["gates"][0]["wording"]["parts"][0]["quoted"],
        "Ask before spending"
    );
}

#[tokio::test]
async fn set_goal_refuses_callers_it_does_not_take() {
    databases(async |f| {
        f.space().await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let (outsider, _) = org_member(
            &f.state,
            &TestCallerResolver::default(),
            &f.person,
            "outside",
            &[],
        )
        .await;
        let outside_agent = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: uuid::Uuid::now_v7().to_string(),
                name: "Outside".into(),
            }),
            ..outsider.clone()
        };
        f.state
            .run_write(async |write| new_space(write, &outsider, "elsewhere").await)
            .await
            .unwrap();
        f.join_agent(&outside_agent, "elsewhere").await;
        for (caller, code) in [
            (&viewer, "access.role_not_allowed"),
            (&f.agent, "caller.person_only"),
            (&outsider, "not_found.generic"),
            (&outside_agent, "not_found.generic"),
        ] {
            let problem = set(f, caller, SPACE, input())
                .await
                .unwrap_err()
                .problem()
                .unwrap();
            assert_eq!(problem.code.code, code);
            if code == "access.role_not_allowed" {
                assert_eq!(problem.detail, "Viewers in Team don't set goals.");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn list_goals_narrows_orders_and_reads_versions() {
    databases(assert_lists).await;
}

async fn assert_lists(f: &Fixture) {
    f.space().await;
    let other = member(f, "other", SpaceRole::Contributor).await;
    let viewer = member(f, "viewer", SpaceRole::Viewer).await;
    let first = set(f, &f.person, SPACE, input()).await.unwrap();
    let second = set_earlier_two_check_goal(f, &other).await;
    let space = make_space(f, "other-space").await;
    set(f, &f.person, &space.id, input()).await.unwrap();
    let mine = GoalQuery {
        view: Some("mine".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, mine, page())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    let owner = GoalQuery {
        owner: Some("other".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, owner, page())
            .await
            .unwrap()
            .items[0]
            .id,
        second.id
    );
    let order = GoalQuery {
        order: Some("deadline".into()),
        ..GoalQuery::default()
    };
    let ordered = list_goals(&f.state, &f.person, SPACE, order, page())
        .await
        .unwrap();
    assert_eq!(ordered.items[0].id, second.id);
    assert_eq!(ordered.items[0].checks_passed, "Checks 0 of 2");
    let summary = serde_json::to_value(&ordered.items[0]).unwrap();
    assert_eq!(summary["deadline"], "2099-01-01");
    assert_eq!(summary["check_states"], json!(["failed", "not_checked"]));
    assert_namespace_pages(f, first.id).await;
    assert_versions_and_empty_space(f, &viewer).await;
}

async fn set_earlier_two_check_goal(f: &Fixture, other: &Caller) -> Goal {
    let mut earlier = input();
    earlier.due = "2099-01-01".into();
    earlier.checks.push(NewGoalCheck {
        wording: Some("Second check".into()),
        evidence_needed: None,
        kind: None,
        target: None,
        decider: None,
    });
    let second = set(f, other, SPACE, earlier).await.unwrap();
    f.state
        .run_write(async |write| {
            add_finding(
                write,
                other,
                pursuit::at(&second.key),
                "C-1",
                findings::fail(),
            )
            .await
        })
        .await
        .unwrap();
    second
}

async fn assert_list_waiting(state: &LibraryState, caller: &Caller, key: &str) {
    let expected = serde_json::to_value(
        &get_goal(state, caller, SPACE, key, None)
            .await
            .unwrap()
            .goal
            .waiting,
    )
    .unwrap();
    let listed = list_goals(state, caller, SPACE, GoalQuery::default(), page())
        .await
        .unwrap();
    let item = listed.items.iter().find(|item| item.key == key).unwrap();
    let actual = serde_json::to_value(item).unwrap();
    assert_eq!(actual["waiting"], expected);
}

#[tokio::test]
async fn set_and_change_goal_name_the_wrong_check() {
    databases(async |f| {
        f.space().await;
        let mut two_checks = input();
        two_checks.checks.push(NewGoalCheck {
            wording: Some("   ".into()),
            evidence_needed: None,
            kind: None,
            target: None,
            decider: None,
        });
        let problem = set(f, &f.person, SPACE, two_checks)
            .await
            .unwrap_err()
            .problem()
            .unwrap();
        assert_eq!(problem.code.code, "validation.failed");
        assert_eq!(problem.errors[0].field, "checks.1.wording");

        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let changes = GoalChanges {
            version: goal.terms.version,
            checks: vec![
                GoalCheckChange {
                    check: Some("C-1".into()),
                    wording: Some("The release is ready".into()),
                    ..GoalCheckChange::default()
                },
                GoalCheckChange {
                    wording: Some("   ".into()),
                    ..GoalCheckChange::default()
                },
            ],
            ..GoalChanges::default()
        };
        let problem = f
            .state
            .run_write(async |write| change_goal(write, &f.person, SPACE, &goal.key, changes).await)
            .await
            .unwrap_err()
            .problem()
            .unwrap();
        assert_eq!(problem.code.code, "validation.failed");
        assert_eq!(problem.errors[0].field, "checks.1.wording");
    })
    .await;
}

#[tokio::test]
async fn goal_passes_on_when_its_owner_leaves_or_is_removed() {
    databases(async |f| {
        f.space().await;
        let lead = member(f, "new-owner", SpaceRole::Owner).await;
        for (number, cause) in ["member_left", "member_removed", "person_removed"]
            .into_iter()
            .enumerate()
        {
            let name = format!("owner{number}");
            let owner = member(f, &name, SpaceRole::Admin).await;
            let goal = set(f, &owner, SPACE, input()).await.unwrap();
            depart_owner(f, &owner, (&name, &lead), cause).await;
            let result = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
                .await
                .unwrap();
            let expected = if cause == "member_removed" {
                lead.person_id()
            } else {
                f.person.person_id()
            };
            assert_eq!(result.goal.owner.id, uid(expected));
            let passed = result.goal.passed_on.unwrap();
            assert_eq!(passed.cause, cause);
            assert_eq!(passed.from.id, uid(owner.person_id()));
            assert!(passed.words.starts_with("passed to "));
        }
        let events = wait_for_events(&f.database, 3, |event| event.kind == "goal.owner_changed")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.owner_changed")
                .count(),
            3
        );
        let priya = member(f, "priya", SpaceRole::Contributor).await;
        assert_lead_removal_goal_offers(f, &lead, &priya).await;
        assert_lead_removal_goal_refusals(f, &lead, &priya).await;
    })
    .await;
}

async fn remove_with_goals(
    f: &Fixture,
    actor: &Caller,
    target: &str,
    goals: BTreeMap<String, String>,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    let recipients = LeaveRecipients {
        goals,
        requests: None,
    };
    f.state
        .run_write(async |write| {
            remove_space_member_in(
                write,
                actor,
                SPACE,
                (target, None),
                (confirmation, &recipients),
            )
            .await
        })
        .await
}

async fn remove_with_goals_confirmed(
    f: &Fixture,
    actor: &Caller,
    target: &str,
    goals: BTreeMap<String, String>,
) -> Result<(), SpaceMemberError> {
    let confirmation = match remove_with_goals(
        f,
        actor,
        target,
        goals.clone(),
        RemovalConfirmation::Preview,
    )
    .await
    {
        Ok(()) => return Ok(()),
        Err(SpaceMemberError::ConfirmPreview(preview)) => {
            RemovalConfirmation::Confirmed(preview.confirmation)
        }
        Err(error) => return Err(error),
    };
    remove_with_goals(f, actor, target, goals, confirmation).await
}

async fn assert_lead_removal_goal_offers(f: &Fixture, lead: &Caller, priya: &Caller) {
    let ana = member(f, "ana", SpaceRole::Admin).await;
    let viewer = member(f, "goal-viewer", SpaceRole::Viewer).await;
    let offered = set(f, &ana, SPACE, input()).await.unwrap();
    let offered_second = set(f, &ana, SPACE, input()).await.unwrap();
    let kept = set(f, &ana, SPACE, input()).await.unwrap();
    let unnamed = set(f, &ana, SPACE, input()).await.unwrap();
    let leads_own = set(f, lead, SPACE, input()).await.unwrap();
    let goals = BTreeMap::from([
        (offered.key.clone(), priya.person_id().into()),
        (offered_second.key.clone(), f.person.person_id().into()),
        (kept.key.clone(), lead.person_id().into()),
    ]);
    assert_lead_removal_preview_and_validation(
        f,
        (lead, &ana, &viewer, priya),
        (&offered.key, &leads_own.key, &goals),
    )
    .await;
    remove_with_goals_confirmed(f, lead, "ana", goals)
        .await
        .unwrap();
    assert_offered_goals_waiting(
        f,
        lead,
        &[
            (&offered.key, priya.person_id()),
            (&offered_second.key, f.person.person_id()),
        ],
    )
    .await;
    for unchanged in [&kept.key, &unnamed.key] {
        let goal = get_goal(&f.state, lead, SPACE, unchanged, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(goal.owner.id, uid(lead.person_id()));
        assert!(goal.waiting.is_empty());
    }
    let accepted = f
        .state
        .run_write(async |w| {
            let input = GoalAccept {
                request: None,
                quote: None,
            };
            accept_goal(w, priya, pursuit::at(&offered.key), input).await
        })
        .await
        .unwrap();
    assert_eq!(accepted.owner.id, uid(priya.person_id()));
}

async fn assert_offered_goals_waiting(f: &Fixture, lead: &Caller, expected: &[(&str, &str)]) {
    let mut offer_keys = Vec::new();
    for &(goal_key, recipient) in expected {
        let after = get_goal(&f.state, lead, SPACE, goal_key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(after.owner.id, uid(lead.person_id()));
        let req = after
            .waiting
            .iter()
            .map(|row| row.expect_full())
            .find(|req| req.kind == "ownership" && req.waits_on.id == uid(recipient))
            .unwrap();
        offer_keys.push(req.request.key.clone());
    }
    assert_ne!(offer_keys[0], offer_keys[1]);
}

async fn assert_lead_removal_preview_and_validation(
    f: &Fixture,
    (lead, ana, viewer, priya): (&Caller, &Caller, &Caller, &Caller),
    (offered_key, leads_own_key, goals): (&str, &str, &BTreeMap<String, String>),
) {
    let preview_err =
        remove_with_goals(f, lead, "ana", goals.clone(), RemovalConfirmation::Preview)
            .await
            .unwrap_err();
    assert!(
        matches!(
            preview_err,
            SpaceMemberError::ConfirmPreview(ref preview)
                if preview.goals.iter().all(|g| g.recipient.id == lead.person_id())
        ),
        "{preview_err:?}"
    );
    for (bad_goals, expected_detail) in [
        (
            BTreeMap::from([(offered_key.to_owned(), viewer.person_id().into())]),
            "Choose an active member of this space who isn't a Viewer.",
        ),
        (
            BTreeMap::from([(leads_own_key.to_owned(), priya.person_id().into())]),
            "Name only goals owned by the person you're removing.",
        ),
    ] {
        let err = remove_with_goals_confirmed(f, lead, "ana", bad_goals)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                SpaceMemberError::InvalidInput {
                    field: "goals",
                    ref detail,
                    ..
                } if detail.english() == expected_detail
            ),
            "{err:?}"
        );
    }
    assert_eq!(
        get_goal(&f.state, lead, SPACE, offered_key, None)
            .await
            .unwrap()
            .goal
            .owner
            .id,
        uid(ana.person_id())
    );
}

async fn assert_lead_removal_goal_refusals(f: &Fixture, lead: &Caller, priya: &Caller) {
    let ana = member(f, "ana-refused", SpaceRole::Admin).await;
    let dropped = set(f, &ana, SPACE, input()).await.unwrap();
    let offered = set(f, &ana, SPACE, input()).await.unwrap();
    f.state
        .run_write(async |w| {
            let input = GoalDrop {
                reason: "Done".into(),
                confirm: true,
                revision: None,
                effects: None,
            };
            drop_goal(w, &ana, SPACE, &dropped.key, input).await
        })
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            let input = GoalOffer {
                to: f.person.person_id().into(),
                quote: None,
            };
            offer_goal(w, &ana, pursuit::at(&offered.key), input).await
        })
        .await
        .unwrap();
    for (goal_key, expected_code) in [
        (&dropped.key, "goal.state_invalid"),
        (&offered.key, "goal.offer_not_allowed"),
    ] {
        let err = remove_with_goals_confirmed(
            f,
            lead,
            "ana-refused",
            BTreeMap::from([(goal_key.clone(), priya.person_id().into())]),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), expected_code);
        assert_eq!(
            get_goal(&f.state, lead, SPACE, goal_key, None)
                .await
                .unwrap()
                .goal
                .owner
                .id,
            uid(ana.person_id())
        );
    }
    assert!(
        read_space_member(&f.state, lead, SPACE, ana.person_id())
            .await
            .is_ok()
    );
}

async fn viewer_with_goals(
    f: &Fixture,
    actor: &Caller,
    target: &str,
    goals: BTreeMap<String, String>,
    confirm: bool,
) -> Result<(), SpaceMemberError> {
    let confirmation = if confirm {
        match f
            .state
            .run_write(async |write| {
                change_space_member_role_in(
                    write,
                    actor,
                    SPACE,
                    (target, None),
                    (SpaceRole::Viewer, RemovalConfirmation::Preview, &goals),
                )
                .await
            })
            .await
        {
            Ok(_) => return Ok(()),
            Err(SpaceMemberError::ConfirmViewerPreview(preview)) => {
                RemovalConfirmation::Confirmed(preview.confirmation)
            }
            Err(error) => return Err(error),
        }
    } else {
        RemovalConfirmation::Preview
    };
    f.state
        .run_write(async |write| {
            change_space_member_role_in(
                write,
                actor,
                SPACE,
                (target, None),
                (SpaceRole::Viewer, confirmation.clone(), &goals),
            )
            .await
        })
        .await
        .map(|_| ())
}

struct ViewerChangeSetup {
    lead: Caller,
    ana: Caller,
    priya: Caller,
}

async fn setup_viewer_change(f: &Fixture) -> ViewerChangeSetup {
    f.space().await;
    let lead = member(f, "new-owner", SpaceRole::Owner).await;
    let ana = member(f, "ana", SpaceRole::Admin).await;
    let priya = member(f, "priya", SpaceRole::Contributor).await;
    ViewerChangeSetup { lead, ana, priya }
}

#[tokio::test]
async fn change_member_to_viewer_preview_names_default_owner_when_goals_given() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let g1 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let g2 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let preview_goals = BTreeMap::from([
            (g1.key.clone(), s.priya.person_id().into()),
            (g2.key.clone(), f.person.person_id().into()),
        ]);
        let preview_err = viewer_with_goals(f, &s.lead, "ana", preview_goals, false)
            .await
            .unwrap_err();
        assert!(
            matches!(
                preview_err,
                SpaceMemberError::ConfirmViewerPreview(ref preview)
                    if !preview.goals.is_empty()
                        && preview.goals.iter().all(|g| g.recipient.id == f.person.person_id())
            ),
            "{preview_err:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_refuses_invalid_goals_on_preview_and_confirm() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let viewer = member(f, "goal-viewer", SpaceRole::Viewer).await;
        let g1 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let leads_own = set(f, &s.lead, SPACE, input()).await.unwrap();
        assert_viewer_goal_validation(
            f,
            (&s.lead, &s.ana, &viewer, &s.priya),
            (&g1, &leads_own.key),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_rolls_back_when_offer_is_refused() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let dropped = set(f, &s.ana, SPACE, input()).await.unwrap();
        let offered = set(f, &s.ana, SPACE, input()).await.unwrap();
        assert_viewer_offer_refusals(f, (&s.lead, &s.ana, &s.priya), (&dropped.key, &offered.key))
            .await;
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_opens_offers_and_accept_transfers_owner() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let other = member(f, "other", SpaceRole::Contributor).await;
        let g1 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let g2 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let g3 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let g4 = set(f, &s.ana, SPACE, input()).await.unwrap();
        let goals = BTreeMap::from([
            (g1.key.clone(), s.priya.person_id().into()),
            (g3.key.clone(), other.person_id().into()),
            (g2.key.clone(), f.person.person_id().into()),
        ]);
        viewer_with_goals(f, &s.lead, "ana", goals, true)
            .await
            .unwrap();
        assert_offered_goals_waiting(
            f,
            &f.person,
            &[(&g1.key, s.priya.person_id()), (&g3.key, other.person_id())],
        )
        .await;
        for unchanged in [&g2.key, &g4.key] {
            let goal = get_goal(&f.state, &f.person, SPACE, unchanged, None)
                .await
                .unwrap()
                .goal;
            assert_eq!(goal.owner.id, uid(f.person.person_id()));
            assert!(goal.waiting.is_empty());
        }
        let accepted = f
            .state
            .run_write(async |w| {
                let input = GoalAccept {
                    request: None,
                    quote: None,
                };
                accept_goal(w, &s.priya, pursuit::at(&g1.key), input).await
            })
            .await
            .unwrap();
        assert_eq!(accepted.owner.id, uid(s.priya.person_id()));
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_declined_offer_keeps_default_owner() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let g = set(f, &s.ana, SPACE, input()).await.unwrap();
        let goals = BTreeMap::from([(g.key.clone(), s.priya.person_id().into())]);
        viewer_with_goals(f, &s.lead, "ana", goals, true)
            .await
            .unwrap();
        let after = get_goal(&f.state, &f.person, SPACE, &g.key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(after.owner.id, uid(f.person.person_id()));
        assert!(
            after
                .waiting
                .iter()
                .map(RequestReadExt::expect_full)
                .any(|req| req.kind == "ownership" && req.waits_on.id == uid(s.priya.person_id()))
        );
        let declined = f
            .state
            .run_write(async |w| {
                let input = GoalDecline {
                    from_step_up_page: false,
                    request: None,
                    version: None,
                    reason: "Capacity this week".into(),
                    quote: None,
                };
                decline_goal(w, &s.priya, pursuit::at(&g.key), input).await
            })
            .await
            .unwrap();
        assert_eq!(declined.owner.id, uid(f.person.person_id()));
        assert!(declined.waiting.is_empty());
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_refuses_self_demotion_with_non_empty_goals() {
    databases(async |f| {
        let s = setup_viewer_change(f).await;
        let leads_own = set(f, &s.lead, SPACE, input()).await.unwrap();
        let self_goals = BTreeMap::from([(leads_own.key.clone(), s.priya.person_id().into())]);
        for confirm in [false, true] {
            let err = viewer_with_goals(f, &s.lead, "new-owner", self_goals.clone(), confirm)
                .await
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    SpaceMemberError::InvalidInput {
                        field: "goals",
                        ref detail,
                        ..
                    } if detail.english()
                        == "You can't name goal takers when making yourself a Viewer."
                ),
                "{err:?}"
            );
        }
        assert_eq!(
            read_space_member(&f.state, &f.person, SPACE, s.lead.person_id())
                .await
                .unwrap()
                .role,
            SpaceRole::Owner
        );
        assert_eq!(
            get_goal(&f.state, &s.lead, SPACE, &leads_own.key, None)
                .await
                .unwrap()
                .goal
                .owner
                .id,
            uid(s.lead.person_id())
        );
    })
    .await;
}

#[tokio::test]
async fn change_member_to_viewer_allows_self_demotion_with_empty_goals() {
    databases(async |f| {
        f.space().await;
        let lead = member(f, "new-owner", SpaceRole::Owner).await;
        let leads_own = set(f, &lead, SPACE, input()).await.unwrap();
        let preview_err = viewer_with_goals(f, &lead, "new-owner", BTreeMap::new(), false)
            .await
            .unwrap_err();
        assert!(
            matches!(preview_err, SpaceMemberError::ConfirmViewerPreview(_)),
            "{preview_err:?}"
        );
        viewer_with_goals(f, &lead, "new-owner", BTreeMap::new(), true)
            .await
            .unwrap();
        assert_eq!(
            get_goal(&f.state, &f.person, SPACE, &leads_own.key, None)
                .await
                .unwrap()
                .goal
                .owner
                .id,
            uid(f.person.person_id())
        );
    })
    .await;
}

async fn assert_viewer_goal_validation(
    f: &Fixture,
    (lead, ana, viewer, priya): (&Caller, &Caller, &Caller, &Caller),
    (g1, leads_own_key): (&Goal, &str),
) {
    let bad_recipient = "Choose an active member of this space who isn't a Viewer.";
    let conflict = [
        (g1.id.to_string(), priya.person_id().into()),
        (g1.key.clone(), f.person.person_id().into()),
    ];
    let cases = [
        (
            vec![(g1.key.clone(), viewer.person_id().into())],
            bad_recipient,
        ),
        (
            vec![(g1.key.clone(), ana.person_id().into())],
            bad_recipient,
        ),
        (vec![(g1.key.clone(), "non-member".into())], bad_recipient),
        (
            vec![(leads_own_key.to_owned(), priya.person_id().into())],
            "Name only goals owned by the person you're making a Viewer.",
        ),
        (
            conflict.to_vec(),
            "A goal was named twice with different recipients.",
        ),
    ];
    for (pairs, expected_detail) in cases {
        let bad_goals: BTreeMap<String, String> = pairs.into_iter().collect();
        for confirm in [false, true] {
            let err = viewer_with_goals(f, lead, "ana", bad_goals.clone(), confirm)
                .await
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    SpaceMemberError::InvalidInput { field: "goals", ref detail, .. }
                        if detail.english() == expected_detail
                ),
                "{err:?}"
            );
        }
    }
    let role = read_space_member(&f.state, lead, SPACE, ana.person_id())
        .await
        .unwrap()
        .role;
    assert_eq!(role, SpaceRole::Admin);
    let owner = get_goal(&f.state, lead, SPACE, &g1.key, None)
        .await
        .unwrap()
        .goal
        .owner
        .id;
    assert_eq!(owner, uid(ana.person_id()));
}

async fn assert_viewer_offer_refusals(
    f: &Fixture,
    (lead, ana, priya): (&Caller, &Caller, &Caller),
    (dropped_key, offered_key): (&str, &str),
) {
    f.state
        .run_write(async |w| {
            let input = GoalDrop {
                reason: "Done".into(),
                confirm: true,
                revision: None,
                effects: None,
            };
            drop_goal(w, ana, SPACE, dropped_key, input).await
        })
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            let input = GoalOffer {
                to: lead.person_id().into(),
                quote: None,
            };
            offer_goal(w, ana, pursuit::at(offered_key), input).await
        })
        .await
        .unwrap();
    for (goal_key, expected_code) in [
        (dropped_key, "goal.state_invalid"),
        (offered_key, "goal.offer_not_allowed"),
    ] {
        let err = viewer_with_goals(
            f,
            lead,
            "ana",
            BTreeMap::from([(goal_key.to_owned(), priya.person_id().into())]),
            true,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), expected_code);
        assert_eq!(
            get_goal(&f.state, lead, SPACE, goal_key, None)
                .await
                .unwrap()
                .goal
                .owner
                .id,
            uid(ana.person_id())
        );
    }
    assert_eq!(
        read_space_member(&f.state, lead, SPACE, ana.person_id())
            .await
            .unwrap()
            .role,
        SpaceRole::Admin
    );
}

#[tokio::test]
async fn read_inbox_record_omits_foreign_organization_goal_details() {
    databases(async |f| {
        f.space().await;
        let own = set(f, &f.person, SPACE, input()).await.unwrap();
        let other = other_tenant(f).await;
        let foreign = set(f, &other, SPACE, input()).await.unwrap();

        let own_fact = read_goal_inbox_fact(f, own.id, None).await.unwrap();
        assert_eq!(own_fact.title.as_deref(), Some("Launch plan"));
        assert_eq!(own_fact.state.as_deref(), Some("Active"));
        assert_eq!(own_fact.id.as_deref(), Some(own.id.to_string().as_str()));
        assert!(own_fact.short_link.is_some());

        let missing = read_goal_inbox_fact(f, uuid::Uuid::now_v7(), None).await;
        assert_eq!(missing, None);
        assert_eq!(read_goal_inbox_fact(f, foreign.id, None).await, None);
        assert_eq!(
            read_goal_inbox_fact(f, foreign.id, Some(&foreign.key)).await,
            Some(InboxRecordFact::builder().key(foreign.key).build())
        );
    })
    .await;
}

async fn read_goal_inbox_fact(
    f: &Fixture,
    id: uuid::Uuid,
    key: Option<&str>,
) -> Option<InboxRecordFact> {
    let scope = inbox_scope(&f.state, &f.person, "team", "inbox_read")
        .await
        .unwrap();
    let target = InboxRecordRef::builder()
        .id(id)
        .key(key.map(str::to_owned))
        .kind("goal")
        .build();
    f.state
        .run_server_read(async |handle| {
            Ok::<_, anyhow::Error>(
                read_inbox_record(handle.transaction(), f.state.settings(), &scope, &target)
                    .await?,
            )
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn read_notifications_denies_foreign_organization_goals() {
    databases(async |f| {
        f.space().await;
        let own = set(f, &f.person, SPACE, input()).await.unwrap();
        let other = other_tenant(f).await;
        let foreign = set(f, &other, SPACE, input()).await.unwrap();

        let cand = |goal_id| {
            NotificationReadCandidate::builder()
                .id(uuid::Uuid::now_v7())
                .agent_id(None)
                .event_id(None)
                .kind(NotificationObjectKind::Notice)
                .refs(vec![("goal".into(), goal_id)])
                .space_id(Some(own.space.id))
                .type_key("goals.changed")
                .build()
        };
        let (own_cand, missing_cand, foreign_cand) =
            (cand(own.id), cand(uuid::Uuid::now_v7()), cand(foreign.id));
        let candidates = [own_cand.clone(), missing_cand.clone(), foreign_cand.clone()];
        let mut decisions = read_notifications_in(
            &f.database,
            Some(uid(&f.person.tenant_id)),
            Some(uid(&f.person.person_id)),
            &candidates,
        )
        .await
        .unwrap();

        match decisions.remove(&own_cand.id).unwrap() {
            NotificationReadDecision::Ready { names, .. } => {
                assert_eq!(names.get(&own.id).map(String::as_str), Some("Launch plan"));
            }
            NotificationReadDecision::Denied => {
                panic!("expected own goal notification to be ready")
            }
        }
        assert_eq!(
            decisions.remove(&missing_cand.id),
            Some(NotificationReadDecision::Denied)
        );
        assert_eq!(
            decisions.remove(&foreign_cand.id),
            Some(NotificationReadDecision::Denied)
        );
    })
    .await;
}

async fn make_space(f: &Fixture, slug: &str) -> lorebay_core::Space {
    f.state
        .run_write(async |write| new_space(write, &f.person, slug).await)
        .await
        .unwrap()
        .0
}

fn target_check(baseline_unit: Option<&str>) -> NewGoalCheck {
    NewGoalCheck {
        kind: Some(GoalCheckKind::Target),
        wording: None,
        evidence_needed: None,
        decider: None,
        target: Some(NewGoalTarget {
            name: "Latency".into(),
            unit: "ms".into(),
            direction: GoalDirection::AtMost,
            baseline: 200.0,
            baseline_unit: baseline_unit.map(str::to_owned),
            target: 120.0,
        }),
    }
}

async fn assert_namespace_pages(f: &Fixture, first: uuid::Uuid) {
    let mut standing = input();
    standing.due.clear();
    standing.period = Some("week".into());
    let repeating = set(f, &f.person, SPACE, standing).await.unwrap();
    let mut cursor = None;
    let mut ids = Vec::new();
    loop {
        let result = list_namespace_goals(
            &f.state,
            &f.person,
            None,
            GoalQuery {
                order: Some("deadline".into()),
                ..GoalQuery::default()
            },
            PageOptions {
                page_size: 1,
                cursor,
            },
        )
        .await
        .unwrap();
        ids.extend(result.items.iter().map(|goal| goal.id));
        cursor = result.next_cursor;
        if ids.len() == 1 {
            let space = make_space(f, "third-space").await;
            set(f, &f.person, &space.id, input()).await.unwrap();
        }
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids.len(), 4);
    let unique: HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), 4);
    assert!(ids.contains(&first));
    assert_eq!(ids.last(), Some(&repeating.id));
}

async fn assert_versions_and_empty_space(f: &Fixture, viewer: &Caller) {
    assert_eq!(
        get_goal(&f.state, &f.person, SPACE, "G-1", Some(1))
            .await
            .unwrap()
            .goal
            .terms
            .version,
        1
    );
    assert_eq!(
        get_goal(&f.state, &f.person, SPACE, "G-1", Some(2))
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "not_found.generic"
    );
    let bad = GoalQuery {
        view: Some("unknown".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, bad, page())
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "validation.failed"
    );
    let empty = make_space(f, "empty").await;
    add_space_member(&f.state, &f.person, &empty.id, "viewer", SpaceRole::Viewer)
        .await
        .unwrap();
    let result = list_goals(&f.state, viewer, &empty.id, GoalQuery::default(), page())
        .await
        .unwrap();
    assert_eq!(result.empty.as_deref(), Some("No goals yet"));
    assert!(!result.can_set);
}

async fn depart_owner(f: &Fixture, owner: &Caller, (name, lead): (&str, &Caller), cause: &str) {
    if cause == "person_removed" {
        f.state
            .run_write(async |write| {
                remove_person(write, &owner.tenant_id, owner.person_id()).await
            })
            .await
            .unwrap();
    } else {
        let actor = if cause == "member_left" { owner } else { lead };
        super::helpers::remove_space_member_confirmed(&f.state, actor, SPACE, name)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn goal_short_link_offers_join_in_open_space() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let token = goal.short_link.rsplit_once('/').unwrap().1;
        let (bob, _) = org_member(
            &f.state,
            &TestCallerResolver::default(),
            &f.person,
            "bob",
            &[],
        )
        .await;
        let found = f
            .state
            .run_server_read(async |handle| {
                find_link(handle.transaction(), token)
                    .await
                    .map_err(anyhow::Error::new)
            })
            .await
            .unwrap()
            .unwrap();

        let offer = read_browser_link(&f.state, &bob, (&found, token), LinkKind::Goal, None)
            .await
            .unwrap();
        assert_eq!(offer["kind"], "space");
        assert_eq!(offer["join_offer"], true);
        assert!(matches!(
            resolve_short_link(&f.state, &bob, "g", token, None).await,
            Err(LinkReadError::NotFound)
        ));
        let refused = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        assert!(matches!(
            read_browser_link(&refused, &bob, (&found, token), LinkKind::Goal, None).await,
            Err(LinkReadError::NotFound)
        ));

        add_space_member(&f.state, &f.person, SPACE, "bob", SpaceRole::Contributor)
            .await
            .unwrap();
        let opened = read_browser_link(&f.state, &bob, (&found, token), LinkKind::Goal, None)
            .await
            .unwrap();
        assert_eq!(opened["kind"], "goal");
        assert_eq!(opened["id"], goal.id.to_string());
    })
    .await;
}
