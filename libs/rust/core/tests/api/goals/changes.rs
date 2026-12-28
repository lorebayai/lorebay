use std::sync::Arc;
use std::time::SystemTime;
use uuid::Uuid;

use lorebay_core::{
    CallTarget, GoalChanges, GoalCheckChange, GoalDrop, GoalGateChanges, GoalGateEdit, TargetKind,
    WriteOperation, authorize_repeat, change_goal, change_goal_gates, drop_goal, reopen_goal,
};

use super::*;
use crate::helpers::{Gates, change_space_member_role};
use crate::task_claims::StepClock;
use lorebay_problem::ExitCodes;

pub(super) fn title_change(version: i64) -> GoalChanges {
    GoalChanges {
        version,
        title: Some("Changed launch".into()),
        ..GoalChanges::default()
    }
}

async fn change(f: &Fixture, caller: &Caller, changes: GoalChanges) -> Result<Goal, GoalError> {
    f.state
        .run_write(async |write| change_goal(write, caller, SPACE, "G-1", changes).await)
        .await
}

async fn gates(f: &Fixture, changes: GoalGateChanges) -> Result<Goal, GoalError> {
    f.state
        .run_write(async |write| change_goal_gates(write, &f.person, SPACE, "G-1", changes).await)
        .await
}

async fn read(f: &Fixture) -> Goal {
    get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal
}

#[tokio::test]
async fn change_goal_makes_next_terms_version_and_keeps_earlier_readable() {
    databases(async |f| {
        f.space().await;
        let mut initial = input();
        initial.checks = vec![initial.checks[0].clone(); 3];
        let first = set(f, &f.person, SPACE, initial).await.unwrap();
        let edits = vec![
            GoalCheckChange {
                check: Some("C-2".into()),
                wording: Some("The team can sign in".into()),
                ..GoalCheckChange::default()
            },
            GoalCheckChange {
                kind: Some(GoalCheckKind::Target),
                target: target_check(None).target,
                ..GoalCheckChange::default()
            },
        ];
        let changed = change(
            f,
            &f.person,
            GoalChanges {
                due: Some("2099-12-30".into()),
                checks: edits,
                remove: vec!["C-3".into()],
                ..title_change(1)
            },
        )
        .await
        .unwrap();
        assert_changed_terms(f, first, changed).await;
    })
    .await;
}

#[tokio::test]
async fn change_goal_rewrites_only_generated_words_when_target_changes() {
    databases(async |f| {
        f.space().await;
        let mut initial = input();
        initial.checks = vec![target_check(None), target_check(None)];
        initial.checks[0].wording = Some("Search feels instant".into());
        set(f, &f.person, SPACE, initial).await.unwrap();
        let checks = ["C-1", "C-2"].map(|key| GoalCheckChange {
            check: Some(key.into()),
            target: target_check(None).target.map(|target| NewGoalTarget {
                target: 100.0,
                ..target
            }),
            ..GoalCheckChange::default()
        });

        let changes = GoalChanges {
            version: 1,
            checks: checks.into(),
            ..GoalChanges::default()
        };
        let changed = change(f, &f.person, changes).await.unwrap();

        let words = serde_json::to_value(&changed.terms.checks).unwrap();
        let own = &words[0]["wording"]["parts"][0];
        assert_eq!(own["quoted"], "Search feels instant");
        assert_eq!(
            words[1]["wording"]["parts"],
            json!([{"inferred": "Latency at most 100 ms"}])
        );
    })
    .await;
}

#[tokio::test]
async fn change_goal_refuses_each_documented_error() {
    databases(assert_change_errors).await;
}

async fn assert_change_errors(f: &Fixture) {
    f.space().await;
    let viewer = member(f, "viewer", SpaceRole::Viewer).await;
    let mut initial = input();
    initial.checks = vec![initial.checks[0].clone(); 3];
    set(f, &f.person, SPACE, initial).await.unwrap();
    change(
        f,
        &f.person,
        GoalChanges {
            version: 1,
            remove: vec!["C-3".into()],
            ..GoalChanges::default()
        },
    )
    .await
    .unwrap();
    for (changes, code, field) in change_errors(viewer.person_id()) {
        let problem = change(f, &f.person, changes)
            .await
            .unwrap_err()
            .problem()
            .unwrap();
        assert_eq!(problem.code.code, code);
        if let Some(field) = field {
            assert_eq!(problem.errors[0].field, field);
        }
        assert_eq!(read(f).await.terms.version, 2);
    }
    assert_kind_changes(f).await;
}

fn edit(check: &str) -> GoalCheckChange {
    GoalCheckChange {
        check: Some(check.into()),
        ..GoalCheckChange::default()
    }
}
fn checks(check: GoalCheckChange) -> GoalChanges {
    GoalChanges {
        version: 2,
        checks: vec![check],
        ..GoalChanges::default()
    }
}
fn change_errors(viewer: &str) -> Vec<(GoalChanges, &'static str, Option<&'static str>)> {
    let mut rows = vec![
        (title_change(1), "goal.version_changed", None),
        (
            GoalChanges {
                version: 2,
                ..GoalChanges::default()
            },
            "validation.failed",
            Some("version"),
        ),
        (
            GoalChanges {
                version: 2,
                remove: vec!["C-1".into(), "C-2".into()],
                ..GoalChanges::default()
            },
            "validation.failed",
            Some("remove"),
        ),
        (
            GoalChanges {
                due: Some("2000-01-01".into()),
                ..title_change(2)
            },
            "validation.failed",
            Some("due"),
        ),
    ];
    rows.extend(reference_errors());
    rows.extend(kind_errors(viewer));
    rows
}
fn reference_errors() -> Vec<(GoalChanges, &'static str, Option<&'static str>)> {
    vec![
        (
            checks(GoalCheckChange {
                wording: Some("Gone".into()),
                ..edit("C-3")
            }),
            "validation.failed",
            Some("checks.check"),
        ),
        (
            GoalChanges {
                remove: vec!["C-2".into()],
                checks: vec![GoalCheckChange {
                    wording: Some("Twice".into()),
                    ..edit("C-2")
                }],
                ..title_change(2)
            },
            "validation.failed",
            Some("remove"),
        ),
        (checks(edit("C-2")), "validation.failed", Some("checks")),
    ]
}
fn kind_errors(viewer: &str) -> Vec<(GoalChanges, &'static str, Option<&'static str>)> {
    vec![
        (
            checks(GoalCheckChange {
                kind: Some(GoalCheckKind::Target),
                ..edit("C-2")
            }),
            "validation.failed",
            Some("checks.target"),
        ),
        (
            checks(GoalCheckChange {
                kind: Some(GoalCheckKind::Target),
                target: target_check(Some("s")).target,
                ..edit("C-2")
            }),
            "goal.unit_mismatch",
            None,
        ),
        (
            checks(GoalCheckChange {
                kind: Some(GoalCheckKind::Judgment),
                decider: Some(viewer.into()),
                ..edit("C-2")
            }),
            "goal.decider_not_allowed",
            None,
        ),
    ]
}

#[tokio::test]
async fn goal_owner_writes_refuse_everyone_but_the_owner() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let other = member(f, "other", SpaceRole::Contributor).await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let detail = format!("G-1 is not changed. Only {} can edit G-1.", goal.owner.name);
        for (caller, code) in [
            (&other, "access.role_not_allowed"),
            (&viewer, "access.role_not_allowed"),
            (&f.agent, "caller.person_only"),
        ] {
            let problem = change(f, caller, title_change(1))
                .await
                .unwrap_err()
                .problem()
                .unwrap();
            assert_eq!(problem.code.code, code);
            assert_eq!(problem.detail, detail);
        }
        for operation in [
            WriteOperation::ChangeGoalGates,
            WriteOperation::DropGoal,
            WriteOperation::ReopenGoal,
        ] {
            let error = f
                .state
                .run_write(async |write| match operation {
                    WriteOperation::ChangeGoalGates => {
                        change_goal_gates(write, &other, SPACE, "G-1", GoalGateChanges::default())
                            .await
                    }
                    WriteOperation::DropGoal => {
                        drop_goal(
                            write,
                            &other,
                            SPACE,
                            "G-1",
                            GoalDrop {
                                reason: "Done".into(),
                                confirm: true,
                            },
                        )
                        .await
                    }
                    _ => reopen_goal(write, &other, SPACE, "G-1").await,
                })
                .await
                .unwrap_err()
                .problem()
                .unwrap();
            assert_eq!(error.detail, detail);
        }
        assert_former_owner_repeat(f).await;
        assert_goal_outsiders(f).await;
    })
    .await;
}

async fn assert_former_owner_repeat(f: &Fixture) {
    let ana = member(f, "ana", SpaceRole::Contributor).await;
    let goal = set(f, &ana, SPACE, input()).await.unwrap();
    f.state
        .run_write(async |write| change_goal(write, &ana, SPACE, &goal.key, title_change(1)).await)
        .await
        .unwrap();
    change_space_member_role(&f.state, &f.person, SPACE, "ana", SpaceRole::Viewer)
        .await
        .unwrap();
    let goal = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    let problem = authorize_repeat(
        &f.state,
        &ana,
        WriteOperation::ChangeGoal,
        CallTarget::Object(TargetKind::Goal, &goal.id.to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(problem.code(), "access.role_not_allowed");
    assert_eq!(
        problem.to_string(),
        format!("G-2 is not changed. Only {} can edit G-2.", goal.owner.name)
    );
}

async fn assert_goal_outsiders(f: &Fixture) {
    let (outsider, _) = org_member(
        &f.state,
        &TestCallerResolver::default(),
        &f.person,
        "outside",
        &[],
    )
    .await;
    let agent = Caller {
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
    f.join_agent(&agent, "elsewhere").await;
    for caller in [&outsider, &agent] {
        assert_eq!(
            change(f, caller, title_change(1))
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "not_found.generic"
        );
    }
}

#[tokio::test]
async fn change_goal_gates_adds_edits_and_removes_gates() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let added = gates(
            f,
            GoalGateChanges {
                add: Some(NewGoalGate {
                    wording: "Ask before refunds".into(),
                    person: dana.person_id().into(),
                }),
                ..GoalGateChanges::default()
            },
        )
        .await
        .unwrap();
        let id = added.terms.gates[0].id;
        assert_eq!(added.terms.version, 2);
        assert_eq!(added.terms.gates[0].person.id.to_string(), dana.person_id());
        let edited = gates(
            f,
            GoalGateChanges {
                edit: Some(GoalGateEdit {
                    gate: "1".into(),
                    wording: Some("Ask before large refunds".into()),
                    person: None,
                }),
                ..GoalGateChanges::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(edited.terms.version, 3);
        assert_eq!(edited.terms.gates[0].id, id);
        assert_gate_errors(f).await;
        let removed = gates(
            f,
            GoalGateChanges {
                remove: Some(id.to_string()),
                ..GoalGateChanges::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(removed.terms.version, 4);
        assert!(removed.terms.gates.is_empty());
        let events = wait_for_events(&f.database, 3, |event| event.kind == "goal.terms_changed")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.terms_changed")
                .count(),
            3
        );
    })
    .await;
}

async fn assert_gate_errors(f: &Fixture) {
    let viewer = member(f, "viewer", SpaceRole::Viewer).await;
    let edit = GoalGateEdit {
        gate: "1".into(),
        wording: Some("Changed".into()),
        person: None,
    };
    for (changes, field) in [
        (GoalGateChanges::default(), "gates"),
        (
            GoalGateChanges {
                remove: Some("4".into()),
                ..GoalGateChanges::default()
            },
            "remove",
        ),
        (
            GoalGateChanges {
                edit: Some(GoalGateEdit {
                    wording: None,
                    ..edit.clone()
                }),
                ..GoalGateChanges::default()
            },
            "edit",
        ),
        (
            GoalGateChanges {
                edit: Some(edit),
                remove: Some("1".into()),
                ..GoalGateChanges::default()
            },
            "remove",
        ),
        (
            GoalGateChanges {
                add: Some(NewGoalGate {
                    wording: "Ask first".into(),
                    person: viewer.person_id().into(),
                }),
                ..GoalGateChanges::default()
            },
            "add.person",
        ),
    ] {
        let error = gates(f, changes).await.unwrap_err().problem().unwrap();
        assert_eq!(error.code.code, "validation.failed");
        assert_eq!(error.errors[0].field, field);
        assert_eq!(read(f).await.terms.version, 3);
    }
}

#[tokio::test]
async fn drop_goal_previews_then_drops_and_reopen_makes_it_active() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let preview = f
            .state
            .run_write(async |write| {
                drop_goal(
                    write,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalDrop {
                        reason: "Partner pulled out".into(),
                        confirm: false,
                    },
                )
                .await
            })
            .await
            .unwrap_err()
            .problem()
            .unwrap();
        assert_eq!(preview.code.code, "validation.failed");
        let items = preview.document(ExitCodes::Omit).preview;
        assert_eq!(serde_json::to_value(items).unwrap(), json!([]));
        assert_eq!(preview.detail, "Confirm dropping G-1.");
        assert_eq!(preview.errors[0].field, "confirm");
        assert_eq!(preview.errors[0].code, "required");
        assert_eq!(read(f).await.state, GoalState::Active);
        let empty = f
            .state
            .run_write(async |write| {
                drop_goal(
                    write,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalDrop {
                        reason: String::new(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap_err()
            .problem()
            .unwrap();
        assert_eq!(empty.errors[0].field, "reason");
        assert_drop_and_reopen(f).await;
    })
    .await;
}

pub(super) async fn drop_on(state: &lorebay_core::LibraryState, caller: &Caller) -> Goal {
    state
        .run_write(async |write| {
            drop_goal(
                write,
                caller,
                SPACE,
                "G-1",
                GoalDrop {
                    reason: "Partner pulled out".into(),
                    confirm: true,
                },
            )
            .await
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn list_goals_ends_finished_goals_after_thirty_days() {
    databases(async |f| {
        f.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        for _ in 0..2 {
            state
                .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
                .await
                .unwrap();
        }
        drop_on(&state, &f.person).await;
        assert_finished_pages(&state, &f.person).await;
        clock.advance(31 * 24 * 3600);
        for query in [
            GoalQuery::default(),
            GoalQuery {
                view: Some("finished".into()),
                ..GoalQuery::default()
            },
            GoalQuery {
                state: Some("dropped".into()),
                ..GoalQuery::default()
            },
        ] {
            let page = list_goals(&state, &f.person, SPACE, query, page())
                .await
                .unwrap();
            assert!(page.items.iter().all(|goal| goal.key != "G-1"));
        }
        assert_eq!(
            get_goal(&state, &f.person, SPACE, "G-1", None)
                .await
                .unwrap()
                .goal
                .state,
            GoalState::Dropped
        );
    })
    .await;
}

async fn assert_changed_terms(f: &Fixture, first: Goal, changed: Goal) {
    assert_eq!(changed.terms.version, 2);
    assert_eq!(changed.title, "Changed launch");
    assert_eq!(changed.terms.deadline.as_deref(), Some("2099-12-30"));
    assert_eq!(changed.terms.made.channel, "cli");
    assert_eq!(changed.terms.made.by.id, first.owner.id);
    assert_eq!(changed.checks_passed, "Checks 0 of 3");
    assert!(changed.revision > first.revision);
    let checks = &changed.terms.checks;
    assert_eq!(
        checks
            .iter()
            .map(|check| check.key.as_str())
            .collect::<Vec<_>>(),
        ["C-1", "C-2", "C-4"]
    );
    assert_eq!(
        checks
            .iter()
            .map(|check| check.wording_version)
            .collect::<Vec<_>>(),
        [1, 2, 2]
    );
    let earlier = get_goal(&f.state, &f.person, SPACE, "G-1", Some(1))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(earlier.goal.terms).unwrap(),
        serde_json::to_value(first.terms).unwrap()
    );
    assert_eq!(earlier.goal.title, first.title);
    let events = wait_for_events(&f.database, 1, |event| event.kind == "goal.terms_changed")
        .await
        .unwrap();
    let event = events
        .iter()
        .find(|event| event.kind == "goal.terms_changed")
        .unwrap();
    assert_eq!(event.metadata["from_version"], 1);
    assert_eq!(event.metadata["to_version"], 2);
}

async fn assert_kind_changes(f: &Fixture) {
    let goal = set(f, &f.person, SPACE, input()).await.unwrap();
    for (version, kind) in [(1, GoalCheckKind::Judgment), (2, GoalCheckKind::PassFail)] {
        let check = GoalCheckChange {
            check: Some("C-1".into()),
            kind: Some(kind),
            ..GoalCheckChange::default()
        };
        let changed = f
            .state
            .run_write(async |write| {
                change_goal(
                    write,
                    &f.person,
                    SPACE,
                    &goal.key,
                    GoalChanges {
                        version,
                        checks: vec![check],
                        ..GoalChanges::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(changed.terms.version, version + 1);
        let decider = changed.terms.checks[0]
            .decider
            .as_ref()
            .map(|person| person.id.to_string());
        assert_eq!(
            decider.as_deref(),
            if kind == GoalCheckKind::Judgment {
                Some(f.person.person_id())
            } else {
                None
            }
        );
    }
}

async fn assert_drop_and_reopen(f: &Fixture) {
    let dropped = drop_on(&f.state, &f.person).await;
    assert_eq!(dropped.state, GoalState::Dropped);
    assert_eq!(
        dropped.finished.unwrap().reason.as_deref(),
        Some("Partner pulled out")
    );
    assert_eq!(dropped.health.reason, "Dropped: 'Partner pulled out'");
    let readback = get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    assert!(readback.no_agent.is_none());
    for error in [
        change(f, &f.person, title_change(1)).await.unwrap_err(),
        f.state
            .run_write(async |write| {
                drop_goal(
                    write,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalDrop {
                        reason: "Again".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap_err(),
    ] {
        assert_eq!(
            error.problem().unwrap().detail,
            "G-1 is dropped. Reopen it to change it."
        );
    }
    assert_reopened(f).await;
}

async fn assert_reopened(f: &Fixture) {
    let reopened = f
        .state
        .run_write(async |write| reopen_goal(write, &f.person, SPACE, "G-1").await)
        .await
        .unwrap();
    assert_eq!(reopened.state, GoalState::Active);
    assert_eq!(reopened.terms.version, 2);
    assert!(reopened.finished.is_none());
    assert!(
        get_goal(&f.state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .no_agent
            .is_some()
    );
    assert_eq!(
        f.state
            .run_write(async |write| reopen_goal(write, &f.person, SPACE, "G-1").await)
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "goal.state_invalid"
    );
    let events = wait_for_events(&f.database, 1, |event| event.kind == "goal.reopened")
        .await
        .unwrap();
    assert!(events.iter().any(|event| event.kind == "goal.dropped"));
    for kind in ["goal.dropped", "goal.reopened"] {
        let event = events.iter().find(|event| event.kind == kind).unwrap();
        assert_eq!(
            event.recipients,
            [f.person.person_id().parse::<Uuid>().unwrap()]
        );
        assert!(!event.metadata.contains_key("recipients"));
    }
}

async fn assert_finished_pages(state: &lorebay_core::LibraryState, caller: &Caller) {
    let first = list_goals(
        state,
        caller,
        SPACE,
        GoalQuery::default(),
        PageOptions {
            page_size: 1,
            cursor: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(first.items[0].key, "G-2");
    let second = list_goals(
        state,
        caller,
        SPACE,
        GoalQuery::default(),
        PageOptions {
            page_size: 1,
            cursor: first.next_cursor,
        },
    )
    .await
    .unwrap();
    assert_eq!(second.items[0].key, "G-1");
    assert!(second.next_cursor.is_none());
}

#[tokio::test]
async fn change_goal_keeps_unchanged_text_after_limits_drop() {
    databases(async |f| {
        f.space().await;
        let long = "x".repeat(1_000);
        let mut initial = input();
        initial.title = "t".repeat(150);
        initial.outcome = long.clone();
        initial.checks[0].wording = Some(long.clone());
        initial.checks[0].evidence_needed = Some(long.clone());
        set(f, &f.person, SPACE, initial).await.unwrap();
        let state = f.state_with(Gates {
            texts: Some(lorebay_core::TextSettings {
                title: 20,
                reason: 200,
                ..Default::default()
            }),
            ..Default::default()
        });
        let changes = GoalChanges {
            version: 1,
            title: Some("t".repeat(150)),
            outcome: Some(long.clone()),
            checks: vec![GoalCheckChange {
                check: Some("C-1".into()),
                wording: Some("Changed".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        state
            .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        let goal = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        let value = serde_json::to_value(goal).unwrap();
        assert_eq!(value["title"], "t".repeat(150));
        assert_eq!(
            value["terms"]["checks"][0]["wording"]["parts"][0]["quoted"],
            "Changed"
        );
        assert_eq!(
            value["terms"]["checks"][0]["evidence_needed"]["parts"][0]["quoted"],
            long
        );
    })
    .await;
}
