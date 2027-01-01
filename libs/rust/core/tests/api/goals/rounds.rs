use crate::request_reads::RequestReadExt;
use lorebay_core::{
    Caller, CreatedTask, DecisionInput, GoalCheckKind, GoalDirection, GoalError, GoalHealthValue,
    GoalRead, GoalVerdict, LibraryState, NewFinding, NewGoalCheck, NewGoalReading, NewGoalTarget,
    NewRound, NewRoundFinding, NewRoundFound, NewRoundUsed, NewSpace, NewTask, PageOptions,
    RecordedRound, ReviewTaskInput, ReviewerRef, SpaceRole, TaskEnding, TaskFinishInput,
    TaskResultDraft, TaskResultInput, add_round, claim_task, create_space, create_task,
    finish_task, get_goal, plan_task, read_person_request, read_task, read_task_results,
    review_task, set_goal,
};
use lorebay_http::PageSizes;
use serde_json::{Value, json};
use uuid::Uuid;

use super::findings::{Team, pass_fail, start, team};
use super::pursuit::{assert_refused, at, drop_key, pursue, release};
use super::{databases, input, member};
use crate::helpers::{
    Fixture, SPACE, TestCallerResolver, org_member, target, title, wait_for_events,
};
use crate::isolation::other_tenant;

const EVIDENCE: &str = "https://ci.example.com/runs/4821";

async fn read(state: &LibraryState, caller: &Caller, key: &str) -> GoalRead {
    get_goal(state, caller, SPACE, key, None).await.unwrap()
}

pub(super) fn round_input(headline: &str) -> NewRound {
    NewRound {
        headline: headline.to_owned(),
        ..NewRound::default()
    }
}

pub(super) async fn send_round(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    round: NewRound,
) -> Result<RecordedRound, GoalError> {
    state
        .run_write(async |write| add_round(write, caller, at(goal), round.clone()).await)
        .await
}

#[tokio::test]
async fn round_answers_its_number_and_get_goal_gives_doing_now_headline_and_age() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        assert!(read(&t.state, &t.sam, "G-1").await.doing_now.is_none());
        let first = send_round(&t.state, &t.quill, "G-1", round_input("Drafting email"))
            .await
            .unwrap();
        assert_eq!(first.number, 1);
        let goal = read(&t.state, &t.sam, "G-1").await.goal.id;
        assert_eq!(
            round_metadata(f, first.id).await.unwrap()["goal_id"],
            json!(goal)
        );
        assert_eq!(
            round_metadata(f, first.id).await.unwrap()["used_result_ids"],
            json!([])
        );
        let doing = read(&t.state, &t.sam, "G-1").await.doing_now.unwrap();
        assert_eq!(doing.headline, "Drafting email");
        assert_eq!(doing.age, "just now");

        t.clock.advance(75 * 60);
        let line = "Drafting launch email v2 with Legal's notes";
        let second = send_round(&t.state, &t.quill, "G-1", round_input(line))
            .await
            .unwrap();
        assert_eq!(second.number, 2);
        t.clock.advance(25 * 60);
        let doing = read(&t.state, &t.sam, "G-1").await.doing_now.unwrap();
        assert_eq!(doing.headline, line);
        assert_eq!(doing.age, "25 min ago");
    })
    .await;
}

fn target_check(wording: &str) -> NewGoalCheck {
    NewGoalCheck {
        wording: Some(wording.to_owned()),
        evidence_needed: None,
        kind: Some(GoalCheckKind::Target),
        target: Some(NewGoalTarget {
            name: "Load time".into(),
            unit: "ms".into(),
            direction: GoalDirection::AtMost,
            baseline: 180.0,
            baseline_unit: Some("ms".into()),
            target: 120.0,
        }),
        decider: None,
    }
}

#[tokio::test]
async fn round_findings_set_check_states_and_health_atomically() {
    databases(async |f| {
        let t = team(f).await;
        start(
            f,
            &t,
            vec![pass_fail("Email sent"), target_check("Latency")],
        )
        .await;
        let round = NewRound {
            headline: "Initial sweep".into(),
            findings: vec![
                NewRoundFinding {
                    check: "C-1".into(),
                    finding: NewFinding {
                        verdict: Some(GoalVerdict::Pass),
                        evidence: Some(EVIDENCE.into()),
                        ..NewFinding::default()
                    },
                },
                NewRoundFinding {
                    check: "C-2".into(),
                    finding: NewFinding {
                        reading: Some(NewGoalReading {
                            value: Some(150.0),
                            unit: Some("ms".into()),
                        }),
                        ..NewFinding::default()
                    },
                },
            ],
            ..NewRound::default()
        };
        let recorded = send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
        assert_eq!((recorded.number, recorded.findings.len()), (1, 2));
        let goal = read(&t.state, &t.sam, "G-1").await;
        assert_eq!(goal.goal.health.health, Some(GoalHealthValue::OffTrack));
        assert_finding_rollback(&t).await;
        assert_same_check_round_findings(&t).await;
    })
    .await;
}

async fn assert_finding_rollback(t: &Team) {
    let valid_first = NewRoundFinding {
        check: "C-1".into(),
        finding: NewFinding {
            verdict: Some(GoalVerdict::Pass),
            evidence: Some(EVIDENCE.into()),
            ..NewFinding::default()
        },
    };
    let bad = NewRound {
        headline: "Bad round".into(),
        findings: vec![
            valid_first.clone(),
            NewRoundFinding {
                check: "C-9".into(),
                ..NewRoundFinding::default()
            },
        ],
        ..NewRound::default()
    };
    let err = send_round(&t.state, &t.quill, "G-1", bad)
        .await
        .unwrap_err();
    assert!(
        matches!(err, GoalError::Validation { ref field, ref detail } if field == "findings.1.check" && detail == "G-1 has no C-9."),
        "{err:?}"
    );
    let wrong_unit = NewRound {
        headline: "Wrong unit".into(),
        findings: vec![
            valid_first,
            NewRoundFinding {
                check: "C-2".into(),
                finding: NewFinding {
                    reading: Some(NewGoalReading {
                        value: Some(1.0),
                        unit: Some("s".into()),
                    }),
                    ..NewFinding::default()
                },
            },
        ],
        ..NewRound::default()
    };
    let err = send_round(&t.state, &t.quill, "G-1", wrong_unit)
        .await
        .unwrap_err();
    assert!(
        matches!(err, GoalError::RoundFinding { index: 1, .. }),
        "{err:?}"
    );
    let goal = read(&t.state, &t.sam, "G-1").await;
    assert_eq!(goal.doing_now.unwrap().headline, "Initial sweep");
    assert_eq!(goal.goal.terms.checks[0].findings.len(), 1);
    let next = send_round(&t.state, &t.quill, "G-1", round_input("After error"))
        .await
        .unwrap();
    assert_eq!(next.number, 2);
}

async fn assert_same_check_round_findings(t: &Team) {
    let reading = |value| NewRoundFinding {
        check: "C-2".into(),
        finding: NewFinding {
            reading: Some(NewGoalReading {
                value: Some(value),
                unit: Some("ms".into()),
            }),
            ..NewFinding::default()
        },
    };
    let round = NewRound {
        headline: "Retest latency".into(),
        findings: vec![reading(140.0), reading(130.0)],
        ..NewRound::default()
    };
    let recorded = send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
    assert_eq!(recorded.findings.len(), 2);
    assert!(
        recorded.findings[0].finding.words.starts_with("Failed 2×"),
        "{}",
        recorded.findings[0].finding.words
    );
    assert!(
        recorded.findings[1].finding.words.starts_with("Failed 3×"),
        "{}",
        recorded.findings[1].finding.words
    );
    let goal = read(&t.state, &t.sam, "G-1").await;
    assert!(
        goal.goal.terms.checks[1].findings[0]
            .words
            .starts_with("Failed 3×"),
        "{}",
        goal.goal.terms.checks[1].findings[0].words
    );
}

#[tokio::test]
async fn add_round_refuses_invalid_callers_goals_and_limits() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        assert_round_refusals(f, &t).await;
    })
    .await;
}

async fn assert_round_refusals(f: &Fixture, t: &Team) {
    let other_agent = f.agent_named(&t.ana, "Ledger").await;
    let viewer = member(f, "vic", SpaceRole::Viewer).await;
    let (outsider, _) = org_member(
        &f.state,
        &TestCallerResolver::default(),
        &f.person,
        "out",
        &[],
    )
    .await;
    t.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
        .await
        .unwrap();
    drop_key(&t.state, &f.person, "G-2").await;

    for (label, caller, goal, round, check) in refusal_cases(t, &other_agent, &viewer, &outsider) {
        let result = send_round(&t.state, caller, goal, round).await;
        match check {
            "not_pursuer" => {
                assert!(
                    matches!(result, Err(GoalError::NotPursuer(_))),
                    "{label}: {result:?}"
                );
            }
            "state_invalid" => {
                assert!(
                    matches!(result, Err(GoalError::StateInvalid(_))),
                    "{label}: {result:?}"
                );
            }
            "role" => assert_refused(result, "access.role_not_allowed", ""),
            "not_found" => assert_refused(result, "not_found.generic", ""),
            expected => assert!(
                matches!(&result, Err(GoalError::Validation { field, .. }) if field == expected),
                "{label}: expected {expected}, got {result:?}"
            ),
        }
    }
    release(&t.state, &t.quill, "G-1", "Pause").await.unwrap();
    let nobody = send_round(&t.state, &t.quill, "G-1", round_input("Hi"))
        .await
        .unwrap_err();
    assert!(matches!(nobody, GoalError::NotPursuer(_)), "{nobody:?}");
}

fn refusal_cases<'a>(
    t: &'a Team,
    other_agent: &'a Caller,
    viewer: &'a Caller,
    outsider: &'a Caller,
) -> Vec<(
    &'static str,
    &'a Caller,
    &'static str,
    NewRound,
    &'static str,
)> {
    let too_long_round = NewRound {
        headline: "Step".into(),
        decisions: vec![
            DecisionInput::builder()
                .choice("Ship")
                .reason(Some("x".repeat(20_000)))
                .build(),
        ],
        ..NewRound::default()
    };
    let too_long_link = NewRound {
        headline: "Step".into(),
        found: vec![NewRoundFound {
            words: "Link".into(),
            evidence_link: Some(format!("https://example.com/{}", "a".repeat(2040))),
        }],
        ..NewRound::default()
    };
    vec![
        (
            "other agent",
            other_agent,
            "G-1",
            round_input("Hi"),
            "not_pursuer",
        ),
        ("person", &t.sam, "G-1", round_input("Hi"), "not_pursuer"),
        (
            "no headline",
            &t.quill,
            "G-1",
            round_input("   "),
            "headline",
        ),
        (
            "headline > 200",
            &t.quill,
            "G-1",
            round_input(&"h".repeat(201)),
            "headline",
        ),
        (
            "link > 2048",
            &t.quill,
            "G-1",
            too_long_link,
            "found.0.evidence_link",
        ),
        ("round > 20k", &t.quill, "G-1", too_long_round, "round"),
        (
            "dropped goal",
            &t.quill,
            "G-2",
            round_input("Hi"),
            "state_invalid",
        ),
        ("viewer", viewer, "G-1", round_input("Hi"), "role"),
        ("outsider", outsider, "G-1", round_input("Hi"), "not_found"),
    ]
}

pub(crate) async fn goal_parent(state: &LibraryState, caller: &Caller, name: &str) -> CreatedTask {
    let mut item = NewTask::builder().title(title(name)).build();
    item.goal = Some("G-1".to_owned());
    state
        .run_write(async |write| create_task(write, caller, SPACE, item).await)
        .await
        .unwrap()
}

pub(crate) async fn claim_and_finish_task(
    state: &LibraryState,
    planner: &Caller,
    task: &CreatedTask,
    name: &str,
) {
    state
        .run_write(async |write| claim_task(write, planner, target(task)).await)
        .await
        .unwrap();
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(format!("{name} done")))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Task choice")
                    .dead_ends(Some("Task-only dead end".into()))
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(result))
        .build();
    state
        .run_write(async |write| finish_task(write, planner, target(task), finish).await)
        .await
        .unwrap();
}

pub(crate) async fn finish_planned_task(
    state: &LibraryState,
    planner: &Caller,
    parent: &CreatedTask,
    name: &str,
) -> CreatedTask {
    let item = NewTask::builder().title(title(name)).build();
    let created = state
        .run_write(async |write| {
            plan_task(write, planner, SPACE, parent.task_id.expose(), item).await
        })
        .await
        .unwrap();
    claim_and_finish_task(state, planner, &created, name).await;
    created
}

#[tokio::test]
async fn used_results_show_used_by_agent_and_keep_review_request_open() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        let plain = finish_planned_task(&t.state, &t.quill, &parent, "Plain step").await;
        let req_task = finish_planned_task(&t.state, &t.quill, &parent, "Reviewed step").await;
        let rev = ReviewTaskInput::builder()
            .reviewer(ReviewerRef::Id(t.ana.person_id().to_owned()))
            .build();
        let asked = t
            .state
            .run_write(async |write| review_task(write, &t.sam, target(&req_task), rev).await)
            .await
            .unwrap();
        let plain_before = read_task(&t.state, &t.sam, SPACE, &plain.key, None)
            .await
            .unwrap();
        assert_eq!(plain_before.task.review_words.as_deref(), Some("for Quill"));

        let round = NewRound {
            headline: "Used outputs".into(),
            used: vec![
                used_version(&plain.key),
                used_version(&req_task.key),
                used_version(plain.task_id.expose()),
            ],
            ..NewRound::default()
        };
        let first = send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
        let first_id = finished_result_id(f, &plain.key).await.unwrap();
        let second_id = finished_result_id(f, &req_task.key).await.unwrap();
        let metadata = round_metadata(f, first.id).await.unwrap();
        let goal_id = read(&t.state, &t.sam, "G-1").await.goal.id;
        assert_eq!(metadata["goal_id"], json!(goal_id));
        assert_eq!(metadata["used_result_ids"], json!([first_id, second_id]));
        assert_eq!(metadata["used"], json!(3));
        let req_key = asked
            .request
            .unwrap()
            .expect_full()
            .details
            .key
            .clone()
            .unwrap();
        assert_used_task_views(&t, &plain.key, &req_task.key, &req_key).await;
        assert_first_use_preserved(f, &t, &plain.key, first_id)
            .await
            .unwrap();
    })
    .await;
}

pub(crate) fn used_version(task: &str) -> NewRoundUsed {
    NewRoundUsed {
        task: task.to_owned(),
        version: 1,
    }
}

pub(crate) async fn finished_result_id(fixture: &Fixture, key: &str) -> anyhow::Result<Value> {
    let tenant = Uuid::parse_str(&fixture.person.tenant_id)?;
    let matches = |event: &lorebay_core::Event| {
        event.kind == "task.finished"
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_deref())
                == Some(key)
            && event.tenant_id == Some(tenant)
    };
    wait_for_events(&fixture.database, 1, matches)
        .await?
        .into_iter()
        .find(matches)
        .and_then(|mut event| event.metadata.remove("version_id"))
        .ok_or_else(|| anyhow::anyhow!("Missing submitted result for {key}"))
}

async fn round_metadata(f: &Fixture, id: Uuid) -> anyhow::Result<serde_json::Map<String, Value>> {
    let matches = |event: &lorebay_core::Event| {
        event.kind == "round.added" && event.metadata.get("round_id") == Some(&json!(id))
    };
    wait_for_events(&f.database, 1, matches)
        .await?
        .into_iter()
        .find(matches)
        .map(|event| event.metadata)
        .ok_or_else(|| anyhow::anyhow!("Missing round event for {id}"))
}

async fn assert_first_use_preserved(
    f: &Fixture,
    t: &Team,
    plain_key: &str,
    id: Value,
) -> anyhow::Result<()> {
    release(&t.state, &t.quill, "G-1", "Handover").await?;
    let ledger = f.agent_named(&t.ana, "Ledger").await;
    pursue(&t.state, &ledger, "G-1").await?;
    let reuse = NewRound {
        headline: "Re-use".into(),
        used: vec![used_version(plain_key)],
        ..NewRound::default()
    };
    let round = send_round(&t.state, &ledger, "G-1", reuse).await?;
    assert_eq!(
        round_metadata(f, round.id).await?["used_result_ids"],
        json!([id])
    );
    let after = read_task(&t.state, &t.sam, SPACE, plain_key, None).await?;
    assert_eq!(
        after.task.used_by.map(|agent| agent.id),
        t.quill.agent_id().map(|id| id.to_string())
    );
    assert_eq!(after.task.review_words.as_deref(), Some("used by Quill"));
    Ok(())
}

async fn assert_used_task_views(t: &Team, plain_key: &str, req_key: &str, req_ref: &str) {
    let plain_after = read_task(&t.state, &t.sam, SPACE, plain_key, None)
        .await
        .unwrap();
    let req_after = read_task(&t.state, &t.sam, SPACE, req_key, None)
        .await
        .unwrap();
    assert_eq!(
        plain_after.task.review_words.as_deref(),
        Some("used by Quill")
    );
    assert_eq!(
        req_after.task.review_words.as_deref(),
        Some("to review · used by Quill")
    );
    assert_eq!(plain_after.task.used_by.unwrap().name, "Quill");
    assert!(req_after.task.review_request.is_some());

    let goal = read(&t.state, &t.sam, "G-1").await;
    let words: Vec<_> = goal
        .work
        .results
        .iter()
        .map(|r| (r.key.as_str(), r.review.as_str()))
        .collect();
    assert!(words.contains(&(plain_key, "used by Quill")), "{words:?}");
    assert!(
        words.contains(&(req_key, "to review · used by Quill")),
        "{words:?}"
    );

    let versions = read_task_results(
        &t.state,
        &t.sam,
        SPACE,
        req_key,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(versions.items[0].used_by.as_ref().unwrap().name, "Quill");
    let open_req = read_person_request(&t.state, &t.ana, SPACE, req_ref)
        .await
        .unwrap();
    assert!(open_req.decided_at.is_none());
}

#[tokio::test]
async fn used_refuses_version_zero_missing_version_and_non_planned_task_without_recording_round() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Parent").await;
        let planned = finish_planned_task(&t.state, &t.quill, &parent, "Planned").await;
        let standalone = f
            .state
            .run_write(async |write| {
                let mut item = NewTask::builder().title(title("Standalone")).build();
                item.goal = Some("G-1".into());
                create_task(write, &t.quill, SPACE, item).await
            })
            .await
            .unwrap();

        for (task, version, expected_field) in [
            (planned.key.as_str(), 0, "used.0.version"),
            (planned.key.as_str(), 3, "used.0.version"),
            (standalone.key.as_str(), 1, "used.0.task"),
        ] {
            let round = NewRound {
                headline: "Should fail".into(),
                used: vec![NewRoundUsed {
                    task: task.to_owned(),
                    version,
                }],
                ..NewRound::default()
            };
            let err = send_round(&t.state, &t.quill, "G-1", round)
                .await
                .unwrap_err();
            assert!(
                matches!(err, GoalError::Validation { ref field, .. } if field == expected_field),
                "{err:?}"
            );
        }
        assert_cross_scope_used_refused(f, &t).await;
        assert!(read(&t.state, &t.sam, "G-1").await.doing_now.is_none());
        let ok = send_round(&t.state, &t.quill, "G-1", round_input("Clean round"))
            .await
            .unwrap();
        assert_eq!(ok.number, 1);
    })
    .await;
}

pub(crate) async fn create_space_task(
    f: &Fixture,
    sponsor: &Caller,
    slug: &str,
    name: &str,
) -> String {
    f.state
        .run_write(async |write| {
            create_space(
                write,
                sponsor,
                NewSpace::new(name.into(), Some(slug.into())).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let agent = Caller {
        account_id: None,
        agent: Some(lorebay_core::AgentIdentity {
            id: uuid::Uuid::now_v7().to_string(),
            name: format!("{name} agent"),
        }),
        ..sponsor.clone()
    };
    f.join_agent(&agent, slug).await;
    f.state
        .run_write(async |write| {
            create_task(
                write,
                &agent,
                slug,
                NewTask::builder().title(title(name)).build(),
            )
            .await
        })
        .await
        .unwrap()
        .task_id
        .expose()
        .clone()
}

async fn assert_cross_scope_used_refused(f: &Fixture, t: &Team) {
    let side_task = create_space_task(f, &f.person, "side", "Side").await;
    let other = other_tenant(f).await;
    let other_task = create_space_task(f, &other, "other", "Other").await;
    for task_id in [side_task, other_task] {
        let round = NewRound {
            headline: "Cross scope".into(),
            used: vec![NewRoundUsed {
                task: task_id.clone(),
                version: 1,
            }],
            ..NewRound::default()
        };
        let err = send_round(&t.state, &t.quill, "G-1", round)
            .await
            .unwrap_err();
        assert!(
            matches!(err, GoalError::Validation { ref field, .. } if field == "used.0.task"),
            "{task_id}: {err:?}"
        );
    }
}
