use std::num::NonZeroU32;
use std::sync::Arc;

use lorebay_core::{
    AgentFileError, Caller, Goal, GoalChanges, GoalCheck, GoalCheckChange, GoalCheckKind,
    GoalDirection, GoalError, GoalHealthValue, GoalQuery, GoalVerdict, LibraryState, NewFinding,
    NewGoalCheck, NewGoalReading, RecordedFinding, RemovalConfirmation, Settings, SpaceRole,
    add_finding, add_space_member, change_goal, list_goals, read_space, remove_space_member,
    set_goal,
};

use super::pursuit::{assert_refused, at, clocked, drop_key, pursue, read};
use super::*;
use crate::agent_file_stores::{support::StoreFixture, uploaded_as};
use crate::helpers::{
    Gates, change_space_member_role, delete, file_short_link, new_space, new_task_in_space, page,
    preview_delete, target, with_blob_stores,
};
use crate::task_claims::StepClock;

const DAY: u64 = 24 * 3600;
const EVIDENCE: &str = "https://ci.example.com/runs/4821";

/// A space where Quill works for Sam, beside Dana and Ana.
pub(super) struct Team {
    pub(super) state: LibraryState,
    pub(super) clock: Arc<StepClock>,
    pub(super) ana: Caller,
    pub(super) dana: Caller,
    pub(super) quill: Caller,
    pub(super) sam: Caller,
}

pub(super) async fn team(f: &Fixture) -> Team {
    f.space().await;
    let sam = member(f, "sam", SpaceRole::Contributor).await;
    let quill = f.agent_named(&sam, "Quill").await;
    let (state, clock) = clocked(f);
    Team {
        state,
        clock,
        ana: member(f, "ana", SpaceRole::Contributor).await,
        dana: member(f, "dana", SpaceRole::Contributor).await,
        quill,
        sam,
    }
}

/// Sets G-1 with these checks and puts Quill to work on it.
pub(super) async fn start(f: &Fixture, t: &Team, checks: Vec<NewGoalCheck>) {
    let mut terms = input();
    terms.checks = checks;
    t.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    pursue(&t.state, &t.quill, "G-1").await.unwrap();
}

pub(super) fn pass_fail(wording: &str) -> NewGoalCheck {
    NewGoalCheck {
        wording: Some(wording.into()),
        evidence_needed: None,
        kind: None,
        target: None,
        decider: None,
    }
}

fn judgment(decider: &Caller) -> NewGoalCheck {
    NewGoalCheck {
        kind: Some(GoalCheckKind::Judgment),
        decider: Some(decider.person_id().into()),
        ..pass_fail("People can use it")
    }
}

fn evidenced() -> NewFinding {
    NewFinding {
        evidence: Some(EVIDENCE.into()),
        wording_version: Some(1),
        ..NewFinding::default()
    }
}

pub(super) fn pass() -> NewFinding {
    NewFinding {
        verdict: Some(GoalVerdict::Pass),
        ..evidenced()
    }
}

pub(super) fn fail() -> NewFinding {
    NewFinding {
        verdict: Some(GoalVerdict::Fail),
        ..evidenced()
    }
}

pub(super) fn reading(value: f64) -> NewFinding {
    NewFinding {
        reading: Some(NewGoalReading {
            value: Some(value),
            unit: Some("ms".into()),
        }),
        ..evidenced()
    }
}

pub(super) async fn try_record(
    t: &Team,
    caller: &Caller,
    check: &str,
    input: NewFinding,
) -> Result<RecordedFinding, GoalError> {
    t.state
        .run_write(async |write| add_finding(write, caller, at("G-1"), check, input.clone()).await)
        .await
}

pub(super) async fn record(
    t: &Team,
    caller: &Caller,
    check: &str,
    input: NewFinding,
) -> RecordedFinding {
    try_record(t, caller, check, input).await.unwrap()
}

pub(super) async fn goal(f: &Fixture, t: &Team) -> Goal {
    read(&t.state, &f.person, "G-1").await
}

pub(super) async fn check(f: &Fixture, t: &Team, number: usize) -> GoalCheck {
    goal(f, t).await.terms.checks.remove(number - 1)
}

pub(super) async fn change(f: &Fixture, t: &Team, check: &str, wording: &str) {
    let changes = GoalChanges {
        version: goal(f, t).await.terms.version,
        checks: vec![GoalCheckChange {
            check: Some(check.into()),
            wording: Some(wording.into()),
            ..GoalCheckChange::default()
        }],
        ..GoalChanges::default()
    };
    t.state
        .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn add_finding_sets_check_state_count_and_health() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let mut revision = goal(f, &t).await.revision;
        let failed = ("failed", "failure reported by Quill", "Checks 0 of 1");
        for (days, author, input, (state, line, count)) in [
            (
                0,
                &t.dana,
                pass(),
                ("passed", "dana checked this · Dec 1", "Checks 1 of 1"),
            ),
            (0, &t.quill, fail(), failed),
            (1, &t.quill, pass(), failed),
            (
                0,
                &t.dana,
                pass(),
                ("passed", "dana checked this · Dec 2", "Checks 1 of 1"),
            ),
        ] {
            t.clock.advance(days * DAY);
            record(&t, author, "C-1", input).await;
            let read = goal(f, &t).await;
            let check = &read.terms.checks[0];
            assert_eq!(
                (check.state.as_str(), check.state_line.as_str()),
                (state, line)
            );
            assert_eq!(read.checks_passed, count);
            let listed = list_goals(&t.state, &f.person, SPACE, GoalQuery::default(), page());
            assert_eq!(listed.await.unwrap().items[0].checks_passed, count);
            let off_track = read.health.health == Some(GoalHealthValue::OffTrack);
            assert_eq!(off_track, state == "failed", "{}", read.health.reason);
            if off_track {
                assert_eq!(read.health.reason, "C-1 failed · Dec 1");
            }
            assert!(read.revision > revision);
            revision = read.revision;
        }
        for (kind, minimum) in [("finding.added", 4), ("goal.health_changed", 2)] {
            wait_for_events(&f.database, minimum, |event| event.kind == kind)
                .await
                .unwrap();
        }
        super::health::assert_recipients(f, "AddFinding", &[uid(f.person.person_id())]).await;
    })
    .await;
}

#[tokio::test]
async fn add_finding_keeps_the_pursuing_agents_pass_a_claim() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("One"), pass_fail("Two"), pass_fail("Three")]).await;
        let bare = |input: NewFinding| NewFinding {
            evidence: None,
            ..input
        };
        for (number, input, state, words, say) in [
            (
                1,
                pass(),
                "claimed_pass",
                "Quill says it passes",
                "Recorded: Quill says C-1 passes. It counts once someone else checks it.",
            ),
            (
                2,
                bare(pass()),
                "not_checked",
                "Quill says it passes · no evidence linked",
                "Recorded: Quill says C-2 passes, with no evidence linked, so it counts as no pass. C-2 needs a link.",
            ),
            (
                3,
                bare(fail()),
                "failed",
                "failure reported by Quill · no evidence linked",
                "Recorded: Quill says C-3 fails. G-1 is Off track until someone else passes it. No evidence is linked: C-3 needs a link.",
            ),
        ] {
            let recorded = record(&t, &t.quill, &format!("C-{number}"), input).await;
            assert_eq!(recorded.say, say);
            assert_eq!(recorded.finding.words, words);
            assert_eq!(recorded.check.state, state);
            assert_eq!(check(f, &t, number).await.state, state);
        }
    })
    .await;
}

#[tokio::test]
async fn a_read_keeps_the_finding_that_set_a_checks_state() {
    databases(async |f| {
        let mut t = team(f).await;
        let mut settings = Settings::default();
        settings.check_findings_shown = NonZeroU32::new(2).unwrap();
        t.state = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            personal_context_erasure: Some(f.personal_context_erasure.clone()),
            core: Some(settings),
            ..Gates::default()
        });
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let dana = record(&t, &t.dana, "C-1", pass()).await.finding;
        let recent = check(f, &t, 1).await;
        assert_eq!(recent.state, "passed");
        assert_eq!(recent.state_finding, Some(dana.id));
        assert_eq!(recent.findings.len(), 1);
        let rendered = serde_json::to_value(&recent.findings[0]).unwrap();
        let mut claims = Vec::new();
        for _ in 0..3 {
            claims.push(record(&t, &t.quill, "C-1", pass()).await.finding.id);
        }
        let later = check(f, &t, 1).await;
        assert_eq!(later.state, "passed");
        assert_eq!(later.state_finding, Some(dana.id));
        assert_eq!(
            later
                .findings
                .iter()
                .map(|finding| finding.id)
                .collect::<Vec<_>>(),
            vec![claims[2], claims[1], dana.id]
        );
        assert_eq!(serde_json::to_value(&later.findings[2]).unwrap(), rendered);
    })
    .await;
}

#[tokio::test]
async fn add_finding_takes_readings_against_the_target() {
    databases(async |f| {
        let t = team(f).await;
        let mut at_least = target_check(None);
        if let Some(target) = at_least.target.as_mut() {
            target.direction = GoalDirection::AtLeast;
            target.baseline = 1.0;
        }
        start(f, &t, vec![target_check(None), at_least]).await;
        assert_eq!(
            check(f, &t, 1).await.state_line,
            "No reading yet · at most 120 ms"
        );
        let claim = record(&t, &t.quill, "C-1", reading(118.0)).await;
        assert_eq!(claim.check.state, "claimed_pass");
        assert_eq!(
            claim.check.state_line,
            "Quill reports 118 ms · at most 120 ms"
        );
        assert_eq!(
            claim.say,
            "Recorded: Quill reports 118 ms on C-1. It counts once someone else measures it."
        );
        for (value, state) in [(140.0, "failed"), (117.0, "passed")] {
            let recorded = record(&t, &t.dana, "C-1", reading(value)).await;
            let line = format!("{value} ms · at most 120 ms · dana checked this · Dec 1");
            assert_eq!(recorded.check.state, state);
            assert_eq!(recorded.check.state_line, line);
            assert_eq!(recorded.say, format!("C-1 · {line}"));
        }
        t.clock.advance(DAY);
        let later = record(&t, &t.quill, "C-1", reading(115.0)).await;
        assert_eq!(later.finding.words, "Quill reports 115 ms · Dec 2");
        assert_eq!(
            later.check.state_line,
            "117 ms · at most 120 ms · dana checked this · Dec 1"
        );
        let exact = record(&t, &t.dana, "C-2", reading(120.0)).await;
        assert_eq!(exact.check.state, "passed");
    })
    .await;
}

#[tokio::test]
async fn add_finding_sets_a_judgment_check_only_by_its_decider() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![judgment(&t.ana)]).await;
        assert_eq!(
            check(f, &t, 1).await.state_line,
            "ana decides · not decided yet"
        );
        for (author, input, words, say) in [
            (
                &t.quill,
                pass(),
                "Quill says it's ready",
                "Recorded as evidence: Quill says C-1 is ready. Only ana decides C-1.",
            ),
            (
                &t.sam,
                fail(),
                "sam says it isn't ready",
                "C-1 · sam says it isn't ready · ana decides",
            ),
        ] {
            let recorded = record(&t, author, "C-1", input).await;
            assert!(!recorded.finding.sets_state);
            assert_eq!(recorded.finding.words, words);
            assert_eq!(recorded.say, say);
            assert_eq!(recorded.check.state, "not_checked");
        }
        let again = record(&t, &t.sam, "C-1", fail()).await;
        assert_eq!(again.finding.words, "sam says it isn't ready");
        assert_eq!(check(f, &t, 1).await.findings.len(), 3);
        let decided = record(&t, &t.ana, "C-1", pass()).await;
        assert_eq!(decided.check.state, "passed");
        assert_eq!(decided.say, "C-1 · ana decided it's ready · Dec 1");
    })
    .await;
}

#[tokio::test]
async fn the_owner_decides_a_check_while_its_decider_cannot() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![judgment(&t.ana)]).await;
        let early = record(&t, &f.person, "C-1", fail()).await;
        record(&t, &t.ana, "C-1", pass()).await;
        let space = read_space(&f.state, &f.person, SPACE).await.unwrap().name;
        let owner = goal(f, &t).await.owner.name;
        change_space_member_role(&f.state, &f.person, SPACE, "ana", SpaceRole::Viewer)
            .await
            .unwrap();
        assert_in_place(
            f,
            &t,
            format!("{owner} decides in ana's place · ana became a Viewer of {space}"),
        )
        .await;
        let confirm = RemovalConfirmation::Confirmed;
        remove_space_member(&f.state, &f.person, SPACE, "ana", confirm)
            .await
            .unwrap();
        assert_in_place(
            f,
            &t,
            format!("{owner} decides in ana's place · ana left {space}"),
        )
        .await;
        let kept = check(f, &t, 1).await;
        assert_eq!(kept.state, "passed");
        assert!(
            kept.findings
                .iter()
                .any(|row| row.id == early.finding.id && !row.sets_state)
        );
        let failed = record(&t, &f.person, "C-1", fail()).await;
        assert_eq!(
            failed.check.state_line,
            format!("{owner} decided it isn't ready · Dec 1")
        );
        add_space_member(&f.state, &f.person, SPACE, "ana", SpaceRole::Contributor)
            .await
            .unwrap();
        assert!(check(f, &t, 1).await.decider.unwrap().in_place.is_none());
        let back = record(&t, &t.ana, "C-1", pass()).await;
        assert_eq!(back.check.state, "passed");
        assert_eq!(goal(f, &t).await.terms.version, 1);
    })
    .await;
}

async fn assert_in_place(f: &Fixture, t: &Team, words: String) {
    let goal = goal(f, t).await;
    let decider = goal.terms.checks[0].decider.as_ref().unwrap();
    let in_place = decider.in_place.as_ref().unwrap();
    assert_eq!(in_place.words, words);
    assert_eq!(in_place.by.id, goal.owner.id);
}

#[tokio::test]
async fn add_finding_refuses_callers_and_goals_it_cannot_take() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let resolver = TestCallerResolver::default();
        let (outsider, _) = org_member(&f.state, &resolver, &f.person, "outside", &[]).await;
        for (caller, code) in [
            (&viewer, "access.role_not_allowed"),
            (&outsider, "not_found.generic"),
        ] {
            assert_refused(try_record(&t, caller, "C-1", pass()).await, code, "");
        }
        drop_key(&t.state, &f.person, "G-1").await;
        assert_refused(
            try_record(&t, &t.dana, "C-1", pass()).await,
            "goal.state_invalid",
            "G-1 is dropped, so its checks take no findings.",
        );
    })
    .await;
}

#[tokio::test]
async fn change_goal_clears_a_pass_with_its_reset_mark() {
    databases(async |f| {
        let t = team(f).await;
        let checks = vec![pass_fail("Usable"), target_check(None), pass_fail("Priced")];
        start(f, &t, checks).await;
        record(&t, &t.dana, "C-1", pass()).await;
        record(&t, &t.dana, "C-2", reading(100.0)).await;
        t.clock.advance(DAY);
        record(&t, &t.quill, "C-1", pass()).await;
        change(f, &t, "C-3", "Priced for teams").await;
        assert_eq!(check(f, &t, 1).await.state, "passed");
        change(f, &t, "C-1", "Legal agrees").await;
        let mut latency = target_check(None).target.unwrap();
        latency.target = 90.0;
        let changes = GoalChanges {
            version: 3,
            checks: vec![GoalCheckChange {
                check: Some("C-2".into()),
                target: Some(latency),
                ..GoalCheckChange::default()
            }],
            ..GoalChanges::default()
        };
        t.state
            .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        for number in [1, 2] {
            let cleared = check(f, &t, number).await;
            assert_eq!(cleared.state, "not_checked");
            assert_eq!(cleared.reset.as_deref(), Some("passed Dec 1 on version 1"));
            assert_eq!(cleared.state_line, "passed Dec 1 on version 1");
        }
        let earlier = get_goal(&t.state, &f.person, SPACE, "G-1", Some(1))
            .await
            .unwrap();
        assert_eq!(earlier.checks[0].state, "passed");
        assert_eq!(earlier.checks[1].state, "passed");
    })
    .await;
}

#[tokio::test]
async fn finding_evidence_names_its_version() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Report checked"); 4]).await;
        let task = f.task("Evidence reports").await;
        let file = uploaded_as(store, (&f.agent, SPACE), &task, "report.txt", b"First").await;
        let other = uploaded_as(store, (&f.agent, SPACE), &task, "other.txt", b"Other").await;
        let link = file_short_link(&t.state, &f.person, &file.key).await;
        let recorded = record(
            &t,
            &f.person,
            "C-1",
            NewFinding {
                evidence: Some(link),
                ..pass()
            },
        )
        .await;
        record_file_evidence_round(&t, [("C-4", &other.key), ("C-2", &file.key)]).await;
        uploaded_as(store, (&f.agent, SPACE), &task, "report.txt", b"Second").await;
        let preview = preview_delete(&t.state, &f.person, &file.key, 1).await;
        assert_eq!(
            preview.checks,
            vec![
                serde_json::json!({"goal":"G-1", "check":"C-1"}),
                serde_json::json!({"goal":"G-1", "check":"C-2"})
            ]
        );
        assert!(
            preview_delete(&t.state, &f.person, &file.key, 2)
                .await
                .checks
                .is_empty()
        );
        assert_eq!(
            preview_delete(&t.state, &f.person, &other.key, 1)
                .await
                .checks,
            vec![serde_json::json!({"goal":"G-1", "check":"C-4"})]
        );
        delete(&t.state, &f.person, target(&task), &file.key)
            .await
            .unwrap();
        assert!(
            check(f, &t, 1)
                .await
                .findings
                .iter()
                .any(|row| row.id == recorded.finding.id)
        );
    })
    .await;
}

#[tokio::test]
async fn unavailable_evidence_does_not_refuse_findings() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Report checked")]).await;
        let file = other_space_file(store).await;
        for link in [
            format!("http://localhost/team/other/files/{}?v=1", file.key),
            "http://localhost.example.org/f/foreign".into(),
        ] {
            let found = record(
                &t,
                &f.person,
                "C-1",
                NewFinding {
                    evidence: Some(link),
                    ..pass()
                },
            )
            .await;
            assert!(found.finding.evidence.is_some());
        }
        let at = lorebay_core::FileAt {
            space: "other",
            file: &file.key,
        };
        let input = lorebay_core::FileVersionDeletion {
            version: 1,
            reason: "Outdated".into(),
            confirm: false,
        };
        let error = f
            .state
            .run_write(async |write| {
                lorebay_core::delete_file_version(write, &f.person, at.clone(), input.clone()).await
            })
            .await
            .unwrap_err();
        let AgentFileError::DeleteConfirm(preview) = error else {
            panic!("expected preview")
        };
        assert!(preview.checks.is_empty());
    })
    .await;
}

async fn record_file_evidence_round(t: &Team, files: [(&str, &str); 2]) {
    let findings = files
        .into_iter()
        .map(|(check, key)| lorebay_core::NewRoundFinding {
            check: check.into(),
            finding: NewFinding {
                evidence: Some(format!("http://localhost/team/team/files/{key}?v=1")),
                ..pass()
            },
        })
        .collect();
    let round = lorebay_core::NewRound {
        headline: "Checked reports".into(),
        findings,
        ..Default::default()
    };
    t.state
        .run_write(async |write| {
            lorebay_core::add_round(write, &t.quill, at("G-1"), round.clone()).await
        })
        .await
        .unwrap();
}

async fn other_space_file(store: &StoreFixture) -> lorebay_core::AgentFileStore {
    let f = &store.fixture;
    f.state
        .run_write(async |write| new_space(write, &f.person, "other").await)
        .await
        .unwrap();
    f.join_agent(&f.agent, "other").await;
    let task = new_task_in_space(&f.state, &f.agent, "other", "Other report").await;
    uploaded_as(store, (&f.agent, "other"), &task, "report.txt", b"Other").await
}
