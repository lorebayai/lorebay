use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lorebay_core::{
    Caller, ConfirmGoalOutcome, Goal, GoalConfirm, GoalConfirmation, GoalError, GoalNotYetAnswer,
    GoalQuery, GoalState, LibraryState, NewFinding, NewRound, NewRoundFinding, PersonRequestStatus,
    PersonRequestTarget, RecordedRound, TaskState, WaitingRequestFilters, add_round, archive_space,
    confirm_goal, deliver_ordinary_arrivals, list_arrivals, list_goals, list_waiting_requests,
    not_yet_goal, read_person_request, reopen_goal, restore_space, set_goal,
    withdraw_person_request,
};
use serde_json::{Value, json};

use super::findings::{
    Team, change, check, goal, pass, pass_fail, record, start, team, try_record,
};
use super::health::tick;
use super::pursuit::{arrivals, assert_refused, at, disconnect, pursue, read, release};
use super::tasks::{start as start_task, try_plan};
use super::*;
use crate::helpers::Gates;
use crate::isolation::other_tenant;

const DAY: u64 = 24 * 3600;
const NOT_YET: &str = "the EU page isn't live";

pub(super) async fn confirm(
    t: &Team,
    caller: &Caller,
    input: GoalConfirm,
) -> Result<ConfirmGoalOutcome, GoalError> {
    t.state
        .run_write(async |write| confirm_goal(write, caller, (SPACE, "G-1"), input.clone()).await)
        .await
}

pub(super) async fn preview(t: &Team, caller: &Caller) -> Value {
    let shown = match confirm(t, caller, GoalConfirm::default()).await {
        Err(GoalError::ConfirmPreview { preview, .. }) => Some(preview),
        _ => None,
    };
    serde_json::to_value(shown.unwrap()).unwrap()
}

pub(super) fn confirming(revision: i64) -> GoalConfirm {
    GoalConfirm {
        revision: Some(revision),
        confirm: true,
        ..GoalConfirm::default()
    }
}

async fn achieve(t: &Team, owner: &Caller) -> Goal {
    let revision = preview(t, owner).await["revision"].as_i64().unwrap();
    let done = match confirm(t, owner, confirming(revision)).await.unwrap() {
        ConfirmGoalOutcome::Done(goal) => Some(*goal),
        ConfirmGoalOutcome::Waiting(_) => None,
    };
    done.unwrap()
}

async fn not_yet(t: &Team, caller: &Caller) -> Result<Goal, GoalError> {
    let input = GoalNotYetAnswer {
        request: None,
        reason: NOT_YET.into(),
    };
    t.state
        .run_write(async |write| not_yet_goal(write, caller, (SPACE, "G-1"), input.clone()).await)
        .await
}

/// G-1 with one check Dana passed, so it waits for its owner.
async fn waiting(f: &Fixture) -> Team {
    let t = team(f).await;
    start(f, &t, vec![pass_fail("The release is usable")]).await;
    record(&t, &t.dana, "C-1", pass()).await;
    t
}

/// The same goal with no agent working on it.
async fn unpursued(f: &Fixture) -> Team {
    let t = team(f).await;
    t.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
        .await
        .unwrap();
    record(&t, &t.dana, "C-1", pass()).await;
    t
}

fn request_key(goal: &Goal) -> &str {
    &goal.waiting[0].request.key
}

fn label(goal: &Goal) -> &str {
    let shown = match &goal.confirmation {
        Some(GoalConfirmation::Label { label }) => Some(label.as_str()),
        _ => None,
    };
    shown.unwrap()
}

async fn request(f: &Fixture, t: &Team, key: &str) -> Value {
    let request = read_person_request(&t.state, &f.person, SPACE, key)
        .await
        .unwrap();
    serde_json::to_value(request).unwrap()
}

#[tokio::test]
async fn last_pass_opens_achievement_for_goal_owner() {
    databases(async |f| {
        let t = team(f).await;
        let checks = vec![
            pass_fail("The release is usable"),
            pass_fail("It is documented"),
        ];
        start(f, &t, checks).await;
        record(&t, &t.dana, "C-1", pass()).await;
        assert!(goal(f, &t).await.waiting.is_empty());
        record(&t, &t.dana, "C-2", pass()).await;
        let read_by_owner = goal(f, &t).await;
        let owners = "All 2 checks pass · confirm it's achieved";
        assert_eq!(label(&read_by_owner), owners);
        assert_eq!(read_by_owner.health.reason, owners);
        assert_eq!(read_by_owner.waiting[0].kind, "achievement");
        assert_eq!(
            label(&read(&t.state, &t.dana, "G-1").await),
            format!(
                "All 2 checks pass · waiting for {} to confirm",
                read_by_owner.owner.name
            )
        );
        let asked = request(f, &t, request_key(&read_by_owner)).await;
        assert_eq!(asked["verb"], "decide");
        assert_eq!(asked["words"]["checks"][1]["key"], "C-2");
        assert_eq!(asked["target"]["kind"], "goal");
        assert_eq!(asked["target"]["title"], "Launch plan");
        assert_waits_on_owner(f, &t).await;
    })
    .await;
}

async fn assert_waits_on_owner(f: &Fixture, t: &Team) {
    let filters = WaitingRequestFilters::default();
    let inbox = list_waiting_requests(&t.state, &f.person, page(), filters, Some("UTC"))
        .await
        .unwrap();
    let inbox = serde_json::to_value(inbox).unwrap();
    assert_eq!(inbox["head"]["by_verb"]["decide"], 1);
    let query = GoalQuery {
        view: Some("waiting".into()),
        ..GoalQuery::default()
    };
    let listed = list_goals(&t.state, &f.person, SPACE, query, page())
        .await
        .unwrap();
    assert_eq!(listed.items[0].key, "G-1");
}

#[tokio::test]
async fn confirm_goal_achieves_goal_and_ends_its_work() {
    databases(async |f| {
        let t = waiting(f).await;
        assert!(arrivals_of(&t).await.is_empty());
        let work = start_task(&t.state, &t.quill, SPACE, "Ship it", Some("G-1")).await;
        let parent = work.task_id.expose();
        let planned = try_plan(&t.state, (&t.quill, SPACE), parent, "Announce it", None)
            .await
            .unwrap();
        assert_eq!(
            preview(&t, &f.person).await["effects"],
            json!([
                "Takes sam's Quill off G-1",
                "cancels 1 planned task",
                format!("tells {}'s agent", work.key)
            ])
        );
        let key = request_key(&goal(f, &t).await).to_owned();
        let achieved = achieve(&t, &f.person).await;
        let unconfirmed = GoalConfirm {
            request: Some(key),
            revision: Some(achieved.revision),
            ..GoalConfirm::default()
        };
        assert_refused(
            confirm(&t, &f.person, unconfirmed).await,
            "request.already_decided",
            "Nothing new was recorded.",
        );
        assert_eq!(achieved.state, GoalState::Achieved);
        assert!(achieved.pursuer.is_none() && achieved.waiting.is_empty());
        let words = achieved.finished.unwrap().words;
        assert!(
            words.starts_with("Achieved Dec 1 · confirmed by "),
            "{words}"
        );
        assert_canceled(f, &t, &planned.key).await;
        assert_told_achieved(&t).await;
        assert_refused(
            try_record(&t, &t.dana, "C-1", pass()).await,
            "goal.state_invalid",
            "G-1 is achieved, so its checks take no findings.",
        );
    })
    .await;
}

async fn arrivals_of(t: &Team) -> Vec<String> {
    list_arrivals(&t.state, &t.quill, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.kind)
        .collect()
}

async fn assert_canceled(f: &Fixture, t: &Team, task: &str) {
    let task = lorebay_core::read_task(&t.state, &f.person, SPACE, task, None)
        .await
        .unwrap();
    assert_eq!(task.task.state, TaskState::Canceled);
    assert_eq!(
        task.task.state_reason.as_deref(),
        Some("not needed: G-1 was achieved")
    );
}

async fn assert_told_achieved(t: &Team) {
    let items = deliver_ordinary_arrivals(&t.state, &t.quill)
        .await
        .unwrap()
        .items;
    assert!(
        items.iter().any(|item| item.kind == "goal_achieved"
            && item
                .words
                .as_deref()
                .is_some_and(|words| words.contains("confirmed G-1 achieved."))),
        "{items:?}"
    );
}

#[tokio::test]
async fn confirm_goal_is_only_for_its_owner() {
    databases(async |f| {
        let t = waiting(f).await;
        let owner = goal(f, &t).await.owner.name;
        let detail = format!("G-1 isn't confirmed. Only {owner} can confirm it.");
        let answer = format!("Only {owner} can answer it.");
        for (caller, code) in [
            (&t.dana, "access.role_not_allowed"),
            (&t.quill, "caller.person_only"),
        ] {
            let refused = confirm(&t, caller, GoalConfirm::default()).await;
            assert_refused(refused, code, &detail);
            assert_refused(not_yet(&t, caller).await, code, &answer);
        }
        let stranger = other_tenant(f).await;
        assert_refused(
            confirm(&t, &stranger, GoalConfirm::default()).await,
            "not_found.generic",
            "",
        );
    })
    .await;
}

#[tokio::test]
async fn lost_pass_turns_achievement_stale() {
    databases(async |f| {
        let t = waiting(f).await;
        let key = request_key(&goal(f, &t).await).to_owned();
        record(&t, &t.dana, "C-1", fail()).await;
        assert!(goal(f, &t).await.waiting.is_empty());
        assert_eq!(request(f, &t, &key).await["status"], "stale");
        let named = GoalConfirm {
            request: Some(key.clone()),
            ..GoalConfirm::default()
        };
        assert_refused(
            confirm(&t, &f.person, named).await,
            "request.already_stale",
            &format!("Nothing was recorded. {key} went stale: G-1's C-1 lost its pass."),
        );
    })
    .await;
}

#[tokio::test]
async fn round_finding_opens_achievement_for_goal_owner() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let round = NewRound {
            headline: "Checked the release".into(),
            findings: vec![NewRoundFinding {
                check: "C-1".into(),
                finding: pass(),
            }],
            ..NewRound::default()
        };
        t.state
            .run_write(async |write| add_round(write, &t.quill, at("G-1"), round.clone()).await)
            .await
            .unwrap();
        assert_eq!(goal(f, &t).await.waiting[0].kind, "achievement");
    })
    .await;
}

fn fail() -> lorebay_core::NewFinding {
    lorebay_core::NewFinding {
        verdict: Some(lorebay_core::GoalVerdict::Fail),
        ..pass()
    }
}

#[tokio::test]
async fn not_yet_goal_waits_for_new_finding() {
    databases(async |f| {
        let t = waiting(f).await;
        arrivals(f, &t.quill).await;
        let first = request_key(&goal(f, &t).await).to_owned();
        let answered = not_yet(&t, &f.person).await.unwrap();
        let Some(GoalConfirmation::NotYet { not_yet }) = answered.confirmation else {
            panic!("no Not yet");
        };
        let said = format!("{} said not yet: '{NOT_YET}' · Dec 1", answered.owner.name);
        assert_eq!(not_yet.words, said);
        assert_told_not_yet(&t, &answered.owner.name).await;
        assert_refused(
            confirm(&t, &f.person, GoalConfirm::default()).await,
            "goal.not_ready",
            "G-1 isn't ready to confirm: no finding came since the Not yet.",
        );
        record(&t, &t.dana, "C-1", pass()).await;
        assert_ne!(request_key(&goal(f, &t).await), first);
    })
    .await;
}

async fn assert_told_not_yet(t: &Team, owner: &str) {
    let items = deliver_ordinary_arrivals(&t.state, &t.quill)
        .await
        .unwrap()
        .items;
    let words = format!(
        "{owner} said not yet on G-1: '{NOT_YET}'. Keep working on it and record a finding when it's ready."
    );
    assert!(
        items
            .iter()
            .any(|item| item.words.as_deref() == Some(words.as_str())),
        "{items:?}"
    );
}

#[tokio::test]
async fn confirm_goal_refuses_checks_changed_since_preview() {
    databases(async |f| {
        let t = waiting(f).await;
        let shown = preview(&t, &f.person).await["revision"].as_i64().unwrap();
        record(&t, &t.dana, "C-1", pass()).await;
        let Err(GoalError::ChecksChanged { preview: now, .. }) =
            confirm(&t, &f.person, confirming(shown)).await
        else {
            panic!("confirmed checks that changed");
        };
        let revision = now["revision"].as_i64().unwrap();
        assert!(revision > shown);
        release(&t.state, &t.quill, "G-1", "Wrong goal")
            .await
            .unwrap();
        assert_eq!(preview(&t, &f.person).await["revision"], revision);
        let done = confirm(&t, &f.person, confirming(revision)).await.unwrap();
        assert!(matches!(done, ConfirmGoalOutcome::Done(_)));
    })
    .await;
}

#[tokio::test]
async fn claimed_pass_waits_until_owner_checks_it() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        record(&t, &t.quill, "C-1", pass()).await;
        assert_eq!(
            label(&goal(f, &t).await),
            "sam's Quill says 1 check passes · review it to confirm"
        );
        let ConfirmGoalOutcome::Waiting(wait) =
            confirm(&t, &f.person, GoalConfirm::default()).await.unwrap()
        else {
            panic!("confirmed a claim");
        };
        assert_eq!(
            wait.detail,
            "Only sam's Quill says C-1 passes. This server has no step-up page, so check C-1 yourself, then confirm G-1."
        );
        record(&t, &f.person, "C-1", pass()).await;
        let checked = preview(&t, &f.person).await;
        let wording = &checked["checks"][0]["wording"]["parts"][0];
        assert_eq!(wording["quoted"], "The release is usable", "{checked}");
        assert_eq!(
            checked["checks"][0]["corroboration"],
            "sam's Quill says it passes"
        );
        assert_eq!(achieve(&t, &f.person).await.state, GoalState::Achieved);
    })
    .await;
}

#[tokio::test]
async fn achievement_request_source_names_agent_person_for_another_reader() {
    databases(async |f| {
        let t = team(f).await;
        let mut terms = input();
        terms.checks = vec![pass_fail("The release is usable")];
        t.state
            .run_write(async |write| set_goal(write, &t.sam, SPACE, terms).await)
            .await
            .unwrap();
        pursue(&t.state, &t.quill, "G-1").await.unwrap();
        record(&t, &t.quill, "C-1", pass()).await;
        let key = request_key(&read(&t.state, &t.sam, "G-1").await).to_owned();
        let asked = serde_json::to_value(
            read_person_request(&t.state, &t.dana, SPACE, &key)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(asked["words"]["checks"][0]["source"], "sam's Quill");
        let ConfirmGoalOutcome::Waiting(wait) =
            confirm(&t, &t.sam, GoalConfirm::default()).await.unwrap()
        else {
            panic!("confirmed a claim");
        };
        assert_eq!(
            wait.detail,
            "Only Quill says C-1 passes. This server has no step-up page, so check C-1 yourself, then confirm G-1."
        );
    })
    .await;
}

#[tokio::test]
async fn reopened_goal_counts_only_later_findings() {
    databases(async |f| {
        let t = waiting(f).await;
        achieve(&t, &f.person).await;
        t.state
            .run_write(async |write| reopen_goal(write, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        let reopened = goal(f, &t).await;
        let check = &reopened.terms.checks[0];
        assert_eq!(check.state, "not_checked");
        assert_eq!(
            check.reset.as_deref(),
            Some("passed Dec 1 · before it was reopened")
        );
        assert!(reopened.waiting.is_empty());
        // The pass names the wording read before the reopening.
        record(&t, &t.dana, "C-1", pass()).await;
        assert_eq!(goal(f, &t).await.waiting.len(), 1);
    })
    .await;
}

/// G-1 reopened after it was achieved, with C-3 reworded at version 2, before that.
async fn reopened(f: &Fixture) -> Team {
    let t = team(f).await;
    let checks = ["The release is usable", "It is documented", "It is priced"];
    start(f, &t, checks.map(pass_fail).into()).await;
    change(f, &t, "C-3", "It is priced for teams").await;
    for (check, version) in [("C-1", 1), ("C-2", 1), ("C-3", 2)] {
        record(&t, &t.dana, check, passed_at(version)).await;
    }
    achieve(&t, &f.person).await;
    t.state
        .run_write(async |write| reopen_goal(write, &f.person, SPACE, "G-1").await)
        .await
        .unwrap();
    super::pursuit::pursue(&t.state, &t.quill, "G-1")
        .await
        .unwrap();
    t
}

fn passed_at(version: i64) -> NewFinding {
    NewFinding {
        wording_version: Some(version),
        ..pass()
    }
}

async fn send_passes(
    state: &LibraryState,
    t: &Team,
    passes: &[(&str, i64)],
) -> Result<RecordedRound, GoalError> {
    let findings = passes.iter().map(|&(check, version)| NewRoundFinding {
        check: check.into(),
        finding: passed_at(version),
    });
    let round = NewRound {
        headline: "Checked the release".into(),
        findings: findings.collect(),
        ..NewRound::default()
    };
    state
        .run_write(async |write| add_round(write, &t.quill, at("G-1"), round.clone()).await)
        .await
}

/// A state on the team's clock that counts the statements reading a goal's terms and their checks.
fn counting_terms_reads(f: &Fixture, t: &Team) -> (LibraryState, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let mut database = f.database.clone();
    database.set_metric_callback(move |info| {
        if info.statement.sql.contains("FROM \"space_goal_term") {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    let gates = Gates {
        clock: Some(t.clock.clone()),
        ..Gates::default()
    };
    (f.state_on(&database, gates), reads)
}

#[tokio::test]
async fn round_on_reopened_goal_reads_older_wordings_once_for_all_findings() {
    databases(async |f| {
        let t = reopened(f).await;
        let (state, reads) = counting_terms_reads(f, &t);
        assert_refused(
            send_passes(&state, &t, &[("C-1", 1), ("C-3", 1), ("C-2", 2)]).await,
            "goal.check_changed",
            "C-3 changed since you read it. At version 3 it reads: 'It is priced for teams'.",
        );
        assert_eq!(check(f, &t, 1).await.state, "not_checked");

        reads.store(0, Ordering::Relaxed);
        send_passes(&state, &t, &[("C-1", 1)]).await.unwrap();
        let for_one = reads.swap(0, Ordering::Relaxed);
        send_passes(&state, &t, &[("C-1", 1), ("C-2", 2)])
            .await
            .unwrap();
        assert_eq!(reads.load(Ordering::Relaxed), for_one);
        assert_eq!(check(f, &t, 2).await.state, "claimed_pass");
    })
    .await;
}

#[tokio::test]
async fn waiting_goal_isnt_at_risk_without_an_agent() {
    databases(async |f| {
        let t = unpursued(f).await;
        t.clock.advance(2 * DAY);
        tick(&t.state).await;
        let waits = goal(f, &t).await;
        assert_eq!(waits.health.health, None, "{}", waits.health.reason);
        not_yet(&t, &f.person).await.unwrap();
        t.clock.advance(2 * DAY);
        tick(&t.state).await;
        assert_eq!(
            goal(f, &t).await.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
    })
    .await;
}

#[tokio::test]
async fn achievement_stays_open_when_its_asker_leaves() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        record(&t, &t.quill, "C-1", pass()).await;
        let key = request_key(&goal(f, &t).await).to_owned();
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &key,
        };
        let refused = t
            .state
            .run_write(async |write| withdraw_person_request(write, &t.quill, target, None).await)
            .await
            .unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("Achievement requests cannot be withdrawn."),
            "{refused}"
        );
        disconnect(f, &t.quill.agent_id().unwrap().to_string()).await;
        assert_eq!(request(f, &t, &key).await["status"], "pending");
    })
    .await;
}

#[tokio::test]
async fn owner_confirms_goal_after_its_space_is_restored() {
    databases(async |f| {
        let t = unpursued(f).await;
        let key = request_key(&goal(f, &t).await).to_owned();
        archive_space(&t.state, &f.person, SPACE, true)
            .await
            .unwrap();
        restore_space(&t.state, &f.person, SPACE).await.unwrap();
        assert_eq!(
            request(f, &t, &key).await["status"],
            json!(PersonRequestStatus::Withdrawn)
        );
        t.clock.advance(2 * DAY);
        tick(&t.state).await;
        assert_eq!(
            goal(f, &t).await.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
        assert_eq!(achieve(&t, &f.person).await.state, GoalState::Achieved);
    })
    .await;
}
