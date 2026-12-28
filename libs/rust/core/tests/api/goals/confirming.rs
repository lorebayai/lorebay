use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use lorebay_core::{
    ActorChannel, CallTarget, Caller, ConfirmGoalOutcome, Goal, GoalConfirm, GoalConfirmation,
    GoalError, GoalHealthValue, GoalNotYetAnswer, GoalQuery, GoalState, LibraryState, NewFinding,
    NewGoalCheck, NewRound, NewRoundFinding, NotMeRequestInput, PersonRequestError,
    PersonRequestFilters, PersonRequestStatus, PersonRequestTarget, RecordedRound, RelaySignIn,
    RelayVendor, SpaceRole, TargetKind, TaskGroupQuery, TaskState, WaitingRequestFilters,
    WriteCall, WriteOperation, Written, add_round, archive_space, confirm_goal,
    deliver_ordinary_arrivals, list_arrivals, list_goals, list_person_requests, list_task_groups,
    list_waiting_requests, not_me_request, not_yet_goal, read_person_request, read_task,
    reopen_goal, restore_space, set_goal, withdraw_person_request, write_once,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, PageSizes,
    RecordedOutcome, RequestDigest, RouteCall,
};
use lorebay_messages::Message;
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use uuid::Uuid;

use super::findings::{
    Team, change, check, goal, pass, pass_fail, record, start, team, try_record,
};
use super::health::{clock as step_clock, tick};
use super::pursuit::{arrivals, assert_refused, at, disconnect, pursue, read, release};
use super::tasks::{start as start_task, try_plan};
use super::*;
use crate::filters;
use crate::helpers::{Gates, Records, TestCallerResolver, next_pid, wait_for_events};
use crate::isolation::other_tenant;
use crate::person_requests::{backdate, settlement_job_with};
use crate::task_claims::StepClock;

const DAY: u64 = 24 * 3600;
const NOT_YET: &str = "the EU page isn't live";

pub(super) async fn confirm(
    t: &Team,
    caller: &Caller,
    input: GoalConfirm,
) -> Result<ConfirmGoalOutcome, GoalError> {
    t.state
        .run_write(async |write| confirm_goal(write, caller, at("G-1"), input.clone()).await)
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
        from_step_up_page: false,
        request: None,
        reason: NOT_YET.into(),
        quote: None,
    };
    t.state
        .run_write(async |write| not_yet_goal(write, caller, at("G-1"), input.clone()).await)
        .await
        .map(|outcome| {
            let done = match outcome {
                ConfirmGoalOutcome::Done(goal) => Some(*goal),
                ConfirmGoalOutcome::Waiting(_) => None,
            };
            done.unwrap()
        })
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
async fn achievement_opened_by_owner_says_waiting_on_owner() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&f.person, "Harbor").await;
        f.join_agent(&harbor, SPACE).await;
        lorebay_core::deliver_ordinary_arrivals(&t.state, &harbor)
            .await
            .unwrap();
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        record(&t, &f.person, "C-1", pass()).await;
        let items = lorebay_core::list_arrivals(&t.state, &harbor, None)
            .await
            .unwrap()
            .items;
        let request = items
            .iter()
            .find(|item| item.kind == "request")
            .expect("achievement arrival");
        let words = request.words.as_deref().unwrap_or_default();
        assert!(words.contains("waiting on alice"), "{words}");
        assert!(!words.contains("asked by alice"), "{words}");
    })
    .await;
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
        let dusk = f.agent_named(&t.dana, "Dusk").await;
        for (caller, code) in [
            (&t.dana, "access.role_not_allowed"),
            (&dusk, "access.role_not_allowed"),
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
        let ConfirmGoalOutcome::Waiting(wait) = confirm(&t, &f.person, GoalConfirm::default())
            .await
            .unwrap()
        else {
            panic!("confirmed a claim");
        };
        assert_eq!(
            wait.detail,
            "Only sam's Quill says C-1 passes, so check C-1 yourself, then confirm G-1."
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
            "Only Quill says C-1 passes, so check C-1 yourself, then confirm G-1."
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

pub(super) struct RelayTeam {
    pub(super) state: LibraryState,
    pub(super) clock: Arc<StepClock>,
    resolver: Arc<TestCallerResolver>,
    pub(super) sam: Caller,
    pub(super) quill: Caller,
    pub(super) juno: Caller,
    dana: Caller,
}

fn sign_in(resolver: &TestCallerResolver, agent: Caller, posts: bool) -> Caller {
    sign_in_with(resolver, agent, (posts, false))
}

fn sign_in_with(
    resolver: &TestCallerResolver,
    agent: Caller,
    (posts, unattended): (bool, bool),
) -> Caller {
    let id = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(
        &id,
        RelaySignIn {
            posts,
            unattended,
            tool_name: "Claude".into(),
            tool_version: None,
            vendor: RelayVendor {
                code: None,
                name: "Claude".into(),
                strength: "self_described".into(),
            },
        },
    );
    Caller {
        agent_sign_in_id: Some(id),
        channel: Some(ActorChannel::Mcp),
        ..agent
    }
}

pub(super) async fn relay_setup(
    f: &Fixture,
    checks: Vec<NewGoalCheck>,
    (pursue_g1, verified): (bool, bool),
) -> RelayTeam {
    f.space().await;
    let resolver = Arc::new(TestCallerResolver::default());
    let sam = member(f, "sam", SpaceRole::Contributor).await;
    let dana = member(f, "dana", SpaceRole::Contributor).await;
    let quill = sign_in(&resolver, f.agent_named(&sam, "Quill").await, false);
    let juno = sign_in(&resolver, f.agent_named(&sam, "Juno").await, false);
    let clock = step_clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        caller: Some(resolver.clone()),
        ..Gates::default()
    });
    let mut terms = input();
    terms.checks = checks;
    terms.due = "2026-12-10".into();
    state
        .run_write(async |write| set_goal(write, &sam, SPACE, terms).await)
        .await
        .unwrap();
    if pursue_g1 {
        pursue(&state, &quill, "G-1").await.unwrap();
    }
    if verified {
        state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &dana, at("G-1"), "C-1", pass()).await
            })
            .await
            .unwrap();
    }
    RelayTeam {
        state,
        clock,
        resolver,
        sam,
        quill,
        juno,
        dana,
    }
}

async fn read_req(state: &LibraryState, caller: &Caller, key: &str) -> Value {
    let req = read_person_request(state, caller, SPACE, key)
        .await
        .unwrap();
    serde_json::to_value(req).unwrap()
}

async fn decision_id(state: &LibraryState, caller: &Caller, key: &str) -> Uuid {
    Uuid::parse_str(
        read_req(state, caller, key).await["resolution"]["not_me"]["decision"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

fn confirm_key(agent: &Caller, goal_id: &str, body: Value) -> KeyedWrite {
    decision_key(agent, "confirm_goal", goal_id, body)
}

fn decision_key(agent: &Caller, route: &str, goal_id: &str, body: Value) -> KeyedWrite {
    let call = RouteCall::builder()
        .method("tools/call")
        .route(route)
        .tenant_id(Some(Uuid::parse_str(&agent.tenant_id).unwrap()))
        .object_ids(vec![Uuid::parse_str(goal_id).unwrap()])
        .build();
    KeyedWrite::builder()
        .caller(IdempotencyCaller::Agent(agent.agent_id().unwrap()))
        .key(IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY).unwrap())
        .digest(RequestDigest::of(&call, &body).unwrap())
        .call(call)
        .received_at(SystemTime::now())
        .build()
}

fn void_input(decision: &str) -> NotMeRequestInput {
    NotMeRequestInput {
        decision: Some(decision.into()),
        quote: None,
        hold: None,
        undo: None,
        confirm: None,
        preview: None,
    }
}

pub(super) async fn confirm_not_me(r: &RelayTeam, req_key: &str, decision: Uuid) -> Vec<String> {
    let target = PersonRequestTarget::Space {
        space: SPACE,
        request: req_key,
    };
    let ask = void_input(&decision.to_string());
    let preview = match r
        .state
        .run_write(async |w| not_me_request(w, &r.sam, target, ask).await)
        .await
    {
        Err(PersonRequestError::ConfirmRequired { preview, .. }) => {
            Some(preview.iter().map(Message::english).collect::<Vec<_>>())
        }
        _ => None,
    }
    .unwrap();
    let confirm = NotMeRequestInput {
        confirm: Some(true),
        preview: Some(preview.clone()),
        ..void_input(&decision.to_string())
    };
    r.state
        .run_write(async |w| not_me_request(w, &r.sam, target, confirm).await)
        .await
        .unwrap();
    preview
}

async fn relay_preview_rev(state: &LibraryState, caller: &Caller) -> i64 {
    let preview = match state
        .run_write(async |w| confirm_goal(w, caller, at("G-1"), GoalConfirm::default()).await)
        .await
    {
        Err(GoalError::ConfirmPreview { preview, .. }) => Some(preview),
        _ => None,
    }
    .unwrap();
    preview["revision"].as_i64().unwrap()
}

async fn relay_confirm(r: &RelayTeam, caller: &Caller, quote: &str) -> (Goal, String, Uuid) {
    let g = read(&r.state, &r.sam, "G-1").await;
    let req_key = g.waiting[0].request.key.clone();
    let revision = relay_preview_rev(&r.state, caller).await;
    let input = GoalConfirm {
        quote: Some(quote.into()),
        ..confirming(revision)
    };
    let goal_id = g.id.to_string();
    let key = confirm_key(
        caller,
        &goal_id,
        json!({"revision": revision, "quote": quote}),
    );
    let write = || async {
        let call = WriteCall {
            caller,
            operation: WriteOperation::ConfirmGoal,
            target: CallTarget::Object(TargetKind::Goal, &goal_id),
            keyed: Some(&key),
        };
        let input = input.clone();
        write_once(&r.state, call, async |w| {
            let outcome = confirm_goal(w, caller, at("G-1"), input).await?;
            Ok::<_, anyhow::Error>((
                outcome,
                RecordedOutcome {
                    status: 200,
                    result_ids: vec![g.id],
                    erasure_entry_id: None,
                },
            ))
        })
        .await
        .unwrap()
    };
    let done = match write().await {
        Written::First(ConfirmGoalOutcome::Done(done)) => Some(done),
        _ => None,
    }
    .unwrap();
    assert!(matches!(write().await, Written::Repeated(_)));
    let decision = decision_id(&r.state, &r.sam, &req_key).await;
    (*done, req_key, decision)
}

#[tokio::test]
async fn relayed_confirmation_quotes_the_owner() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let owner = read(&r.state, &r.sam, "G-1").await.owner.name;
        let rev = relay_preview_rev(&r.state, &r.juno).await;
        let missing = r
            .state
            .run_write(async |w| confirm_goal(w, &r.juno, at("G-1"), confirming(rev)).await)
            .await;
        assert_refused(
            missing,
            "validation.failed",
            &format!("G-1 isn't confirmed yet. A relay needs {owner}'s own words, quoted"),
        );
        let (done, req_key, _) = relay_confirm(&r, &r.juno, "Confirm G-1 achieved.").await;
        assert_eq!(done.state, GoalState::Achieved);
        let asked = read_req(&r.state, &r.sam, &req_key).await;
        assert_eq!(
            asked["resolution"]["relay"]["quote"],
            "Confirm G-1 achieved."
        );
        assert_eq!(asked["resolution"]["relay"]["sponsor"]["name"], owner);
    })
    .await;
}

#[tokio::test]
async fn confirmation_is_kept_from_agents_that_cant_relay_it() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let owner = read(&r.state, &r.sam, "G-1").await.owner.name;
        let dusk = sign_in(&r.resolver, f.agent_named(&r.dana, "Dusk").await, false);
        let res = r.state.run_write(async |w| confirm_goal(w, &r.quill, at("G-1"), GoalConfirm::default()).await).await;
        assert_refused(res, "request.relay_not_allowed", &format!("G-1 isn't confirmed yet. Quill works on it, so {owner} confirms it at "));
        let res = r.state.run_write(async |w| confirm_goal(w, &dusk, at("G-1"), GoalConfirm::default()).await).await;
        assert_refused(res, "access.role_not_allowed", &format!("G-1 isn't confirmed. Only {owner} can confirm it."));

        let mut terms = input();
        terms.checks = vec![pass_fail("The release is usable")];
        r.state.run_write(async |w| set_goal(w, &r.sam, SPACE, terms.clone()).await).await.unwrap();
        let v = sign_in(&r.resolver, f.agent_named(&r.sam, "Verifier").await, false);
        let find = NewFinding { verdict: Some(lorebay_core::GoalVerdict::Pass), evidence: Some("https://ci.example.com/1".into()), wording_version: Some(1), ..NewFinding::default() };
        r.state.run_write(async |w| lorebay_core::join_goal(w, &v, at("G-2")).await).await.unwrap();
        r.state.run_write(async |w| lorebay_core::add_finding(w, &v, at("G-2"), "C-1", find.clone()).await).await.unwrap();
        let res = r.state.run_write(async |w| confirm_goal(w, &v, at("G-2"), GoalConfirm::default()).await).await;
        assert_refused(res, "request.relay_not_allowed", "G-2 isn't confirmed yet. Verifier raised it, so ");

        r.state.run_write(async |w| set_goal(w, &r.sam, SPACE, terms).await).await.unwrap();
        pursue(&r.state, &r.quill, "G-3").await.unwrap();
        r.state.run_write(async |w| lorebay_core::add_finding(w, &r.quill, at("G-3"), "C-1", find).await).await.unwrap();
        let res = r.state.run_write(async |w| confirm_goal(w, &r.juno, at("G-3"), GoalConfirm::default()).await).await;
        assert_refused(res, "request.relay_not_allowed", &format!("G-3 isn't confirmed yet. Only Quill says C-1 passes, so {owner} reviews its checks and confirms it at "));
        assert_viewer_and_disconnected_agent_refusals(f, &r).await;
    })
    .await;
}

async fn assert_viewer_and_disconnected_agent_refusals(f: &Fixture, r: &RelayTeam) {
    let viewer = sign_in(&r.resolver, f.agent_named(&r.sam, "Watch").await, false);
    lorebay_core::change_agent_member_role(
        &r.state,
        &f.person,
        SPACE,
        "Watch",
        "sam",
        SpaceRole::Viewer,
    )
    .await
    .unwrap();
    let res = r
        .state
        .run_write(async |w| confirm_goal(w, &viewer, at("G-1"), GoalConfirm::default()).await)
        .await;
    assert_refused(res, "access.role_not_allowed", "");
    let ny = GoalNotYetAnswer {
        from_step_up_page: false,
        request: None,
        reason: NOT_YET.into(),
        quote: Some("No".into()),
    };
    let res = r
        .state
        .run_write(async |w| not_yet_goal(w, &viewer, at("G-1"), ny).await)
        .await;
    assert_refused(res, "access.role_not_allowed", "");
    assert_viewer_repeat_refusal(f, r).await;
    lorebay_core::remove_agent(
        &r.state,
        &f.person,
        SPACE,
        &viewer.agent_id().unwrap().to_string(),
        true,
    )
    .await
    .unwrap();
    let res = r
        .state
        .run_write(async |w| confirm_goal(w, &viewer, at("G-1"), GoalConfirm::default()).await)
        .await;
    assert_refused(res, "agent.no_space", "");
}

async fn assert_viewer_repeat_refusal(f: &Fixture, r: &RelayTeam) {
    let goal = read(&r.state, &r.sam, "G-1").await;
    let goal_id = goal.id.to_string();
    let body = json!({"revision": goal.revision, "quote": "Confirm G-1."});
    let key = confirm_key(&r.juno, &goal_id, body);
    let call = || WriteCall {
        caller: &r.juno,
        operation: WriteOperation::ConfirmGoal,
        target: CallTarget::Object(TargetKind::Goal, &goal_id),
        keyed: Some(&key),
    };
    let input = GoalConfirm {
        quote: Some("Confirm G-1.".into()),
        ..confirming(goal.revision)
    };
    write_once(&r.state, call(), async |w| {
        let out = confirm_goal(w, &r.juno, at("G-1"), input).await?;
        Ok::<_, anyhow::Error>((
            out,
            RecordedOutcome {
                status: 200,
                result_ids: vec![goal.id],
                erasure_entry_id: None,
            },
        ))
    })
    .await
    .unwrap();
    lorebay_core::change_agent_member_role(
        &r.state,
        &f.person,
        SPACE,
        "Juno",
        "sam",
        SpaceRole::Viewer,
    )
    .await
    .unwrap();
    let err = write_once(&r.state, call(), async |_| {
        Err::<(ConfirmGoalOutcome, RecordedOutcome), _>(anyhow::anyhow!("repeat should not run"))
    })
    .await
    .err()
    .unwrap();
    assert_eq!(
        err.downcast::<lorebay_core::SpaceError>().unwrap().code(),
        "access.role_not_allowed"
    );
}

#[tokio::test]
async fn pursuing_agent_relays_not_yet() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let req_key = read(&r.state, &r.sam, "G-1").await.waiting[0]
            .request
            .key
            .clone();
        let answer = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait for the EU rollout.".into()),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.quill, at("G-1"), answer.clone()).await)
            .await
            .unwrap();
        let decision = decision_id(&r.state, &r.sam, &req_key).await;
        assert_eq!(
            read_req(&r.state, &r.sam, &req_key).await["resolution"]["relay"]["attribution"],
            "relayed by Quill, working on G-1"
        );
        release(&r.state, &r.sam, "G-1", "Switching tasks")
            .await
            .unwrap();
        assert_eq!(
            read_req(&r.state, &r.sam, &req_key).await["resolution"]["relay"]["attribution"],
            "relayed by Quill, working on G-1"
        );
        let voided = void_input(&decision.to_string());
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &req_key,
        };
        r.state
            .run_write(async |w| not_me_request(w, &r.sam, target, voided).await)
            .await
            .unwrap();
        assert_eq!(
            read_req(&r.state, &r.sam, &req_key).await["status"],
            "pending"
        );
    })
    .await;
}

#[tokio::test]
async fn not_me_returns_goal_to_its_agent() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let work = start_task(&r.state, &r.quill, SPACE, "Ship it", Some("G-1")).await;
        let parent = work.task_id.expose();
        let planned = try_plan(&r.state, (&r.quill, SPACE), parent, "Draft post", None)
            .await
            .unwrap();
        let owner = read(&r.state, &r.sam, "G-1").await.owner.name;
        let (_, req_key, decision) = relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        r.clock.advance(15 * DAY);
        let preview = confirm_not_me(&r, &req_key, decision).await;
        assert_eq!(
            preview,
            vec![
                "Makes G-1 active again with its checks as they were".to_owned(),
                format!("Reopens {req_key} waiting on {owner}"),
                "Returns Quill to G-1".to_owned(),
            ]
        );
        let after = read(&r.state, &r.sam, "G-1").await;
        assert_eq!(after.state, GoalState::Active);
        assert_eq!(after.pursuer.unwrap().agent.name, "Quill");
        assert_eq!(after.terms.checks[0].state, "passed");
        assert_eq!(after.health.health, Some(GoalHealthValue::OffTrack));
        assert_eq!(
            read_req(&r.state, &r.sam, &req_key).await["status"],
            "pending"
        );
        let task_after = read_task(&r.state, &r.sam, SPACE, &planned.key, None)
            .await
            .unwrap();
        assert_eq!(task_after.task.state, TaskState::Canceled);
        let mut filter = filters(None);
        filter.goal = Some("G-1".into());
        let listed = list_task_groups(
            &r.state,
            &r.sam,
            SPACE,
            page(),
            TaskGroupQuery {
                filters: filter,
                group: None,
                without_prompt: false,
            },
        )
        .await
        .unwrap();
        assert!(listed.items.iter().any(|item| item.key == planned.key));
    })
    .await;
}

#[tokio::test]
async fn not_me_confirmation_tells_pursuer_and_verifier() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let checker = f.agent_named(&r.sam, "Verifier").await;
        f.join_agent(&checker, SPACE).await;
        r.state
            .run_write(async |w| lorebay_core::join_goal(w, &checker, at("G-1")).await)
            .await
            .unwrap();
        deliver_ordinary_arrivals(&r.state, &r.quill).await.unwrap();
        deliver_ordinary_arrivals(&r.state, &checker).await.unwrap();
        let (_, req_key, decision) = relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        r.clock.advance(15 * DAY);
        confirm_not_me(&r, &req_key, decision).await;
        let quill_items = deliver_ordinary_arrivals(&r.state, &r.quill)
            .await
            .unwrap()
            .items;
        let check_items = deliver_ordinary_arrivals(&r.state, &checker)
            .await
            .unwrap()
            .items;
        assert!(quill_items.iter().any(|a| {
            a.kind == "goal_reopened"
                && !a
                    .words
                    .as_deref()
                    .unwrap_or_default()
                    .contains("pursue it again")
        }));
        assert!(check_items.iter().any(|a| a.kind == "goal_reopened"));
    })
    .await;
}

#[tokio::test]
async fn not_me_keeps_what_the_owner_decided_later() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        let (_, req_key, decision) = relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        r.state
            .run_write(async |w| reopen_goal(w, &r.sam, SPACE, "G-1").await)
            .await
            .unwrap();
        let preview = confirm_not_me(&r, &req_key, decision).await;
        assert_eq!(
            preview,
            vec![
                "Keeps G-1 active".to_owned(),
                format!("Keeps {req_key} resolved"),
            ]
        );
        let after = read(&r.state, &r.sam, "G-1").await;
        assert_eq!(after.state, GoalState::Active);
        assert_eq!(after.terms.version, 2);
        let asked = read_req(&r.state, &r.sam, &req_key).await;
        assert_eq!(asked["status"], "resolved");
        assert_eq!(asked["resolution"]["not_me"]["state"], "voided");
    })
    .await;
}

#[tokio::test]
async fn taken_back_not_yet_clears_the_no_agent_rule() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let waiting_req = &read(&r.state, &r.sam, "G-1").await.waiting[0].request;
        let (req_key, req_id) = (waiting_req.key.clone(), waiting_req.id.to_string());
        let answer = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait for docs.".into()),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.juno, at("G-1"), answer).await)
            .await
            .unwrap();
        r.clock.advance(2 * DAY);
        tick(&r.state).await;
        let at_risk = read(&r.state, &r.sam, "G-1").await.health.health;
        assert_eq!(at_risk, Some(GoalHealthValue::AtRisk));
        hold_and_settle_not_me(f, &r, &req_key, &req_id).await;
        let status = read_req(&r.state, &r.sam, &req_key).await["status"].take();
        assert_eq!(status, "pending");
        assert_eq!(read(&r.state, &r.sam, "G-1").await.health.health, None);
    })
    .await;
}

#[tokio::test]
async fn confirm_goal_shares_member_lock_order() {
    with_postgres(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let space_id = read(&r.state, &r.sam, "G-1").await.space.id;
        let holder = f.database.begin().await.unwrap();
        let lock_member = |agent: Option<Uuid>| {
            let mut query = Query::select();
            query
                .column(Alias::new("id"))
                .from(Alias::new("member"))
                .and_where(Expr::col(Alias::new("space_id")).eq(space_id))
                .and_where(Expr::col(Alias::new("account_id")).eq(uid(r.sam.person_id())));
            match agent {
                Some(id) => query.and_where(Expr::col(Alias::new("agent_id")).eq(id)),
                None => query.and_where(Expr::col(Alias::new("agent_id")).is_null()),
            };
            query.lock(LockType::Update);
            query
        };
        holder.query_one(&lock_member(None)).await.unwrap();
        let (report_pid, mut pid) = unbounded_channel();
        let second = f.state_with(Gates {
            caller: Some(r.resolver.clone()),
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let juno = r.juno.clone();
        let calling = tokio::spawn(async move {
            second
                .run_write(async |w| {
                    confirm_goal(w, &juno, at("G-1"), GoalConfirm::default()).await
                })
                .await
        });
        f.wait_for_lock(next_pid(&mut pid).await).await;
        holder
            .query_one(&lock_member(Some(r.juno.agent_id().unwrap())))
            .await
            .unwrap();
        holder.rollback().await.unwrap();
        assert!(matches!(
            calling.await.unwrap(),
            Err(GoalError::ConfirmPreview { .. })
        ));
    })
    .await;
}

#[tokio::test]
async fn reopen_achievement_refreshes_checks_after_goal_edit() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("One"), pass_fail("Two")], (true, true)).await;
        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.quill, at("G-1"), "C-2", pass()).await
            })
            .await
            .unwrap();
        let req_key = read(&r.state, &r.sam, "G-1").await.waiting[0]
            .request
            .key
            .clone();
        let ny = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait".into()),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.juno, at("G-1"), ny).await)
            .await
            .unwrap();
        let decision = decision_id(&r.state, &r.sam, &req_key).await;
        let remove = lorebay_core::GoalChanges {
            version: 1,
            remove: vec!["C-2".into()],
            ..lorebay_core::GoalChanges::default()
        };
        let edited = r
            .state
            .run_write(async |w| lorebay_core::change_goal(w, &r.sam, SPACE, "G-1", remove).await)
            .await
            .unwrap();
        let void = void_input(&decision.to_string());
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &req_key,
        };
        r.state
            .run_write(async |w| not_me_request(w, &r.sam, target, void).await)
            .await
            .unwrap();
        let req = read_req(&r.state, &r.sam, &req_key).await;
        assert_eq!(req["status"], "pending");
        assert_eq!(req["words"]["checks"].as_array().unwrap().len(), 1);
        assert_eq!(req["decisions"][0]["requires_step_up"], false);
        assert_eq!(req["decisions"][0]["bound"]["revision"], edited.revision);
    })
    .await;
}

#[tokio::test]
async fn not_me_does_not_restore_pursuit_released_at_same_timestamp() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (true, true)).await;
        release(&r.state, &r.sam, "G-1", "Done working")
            .await
            .unwrap();
        let (_, req_key, decision) = relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        confirm_not_me(&r, &req_key, decision).await;
        assert!(read(&r.state, &r.sam, "G-1").await.pursuer.is_none());
    })
    .await;
}

#[tokio::test]
async fn already_answered_still_runs_quote_and_relay_gate() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let req1 = read(&r.state, &r.sam, "G-1").await.waiting[0]
            .request
            .key
            .clone();
        let ny = |req: Option<String>, quote: Option<&str>| GoalNotYetAnswer {
            from_step_up_page: false,
            request: req,
            reason: NOT_YET.into(),
            quote: quote.map(str::to_owned),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.sam, at("G-1"), ny(None, None)).await)
            .await
            .unwrap();
        let res = r
            .state
            .run_write(async |w| {
                not_yet_goal(w, &r.sam, at("G-1"), ny(Some(req1), Some("No"))).await
            })
            .await;
        assert_refused(res, "validation.failed", "quote is only for an agent");

        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.dana, at("G-1"), "C-1", pass()).await
            })
            .await
            .unwrap();
        let g2 = read(&r.state, &r.sam, "G-1").await;
        let confirm = GoalConfirm {
            request: Some(g2.waiting[0].request.key.clone()),
            ..confirming(g2.revision)
        };
        r.state
            .run_write(async |w| confirm_goal(w, &r.sam, at("G-1"), confirm.clone()).await)
            .await
            .unwrap();
        let with_quote = GoalConfirm {
            quote: Some("Yes".into()),
            ..confirm
        };
        let res = r
            .state
            .run_write(async |w| confirm_goal(w, &r.sam, at("G-1"), with_quote.clone()).await)
            .await;
        assert_refused(res, "validation.failed", "quote is only for an agent");
        let posted = sign_in(&r.resolver, f.agent_named(&r.sam, "RelayBot").await, true);
        let res = r
            .state
            .run_write(async |w| confirm_goal(w, &posted, at("G-1"), with_quote).await)
            .await;
        assert_refused(
            res,
            "request.relay_not_allowed",
            "Decide in Lorebay; this sign-in cannot relay.",
        );
    })
    .await;
}

#[tokio::test]
async fn unattended_run_cannot_confirm_or_defer_goal() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let run = sign_in_with(
            &r.resolver,
            f.agent_named(&r.sam, "Nightly").await,
            (false, true),
        );
        let res = r
            .state
            .run_write(async |w| confirm_goal(w, &run, at("G-1"), GoalConfirm::default()).await)
            .await;
        assert_refused(
            res,
            "request.relay_not_allowed",
            "G-1 isn't confirmed yet. An unattended run can't relay",
        );
        let rev = relay_preview_rev(&r.state, &r.juno).await;
        let confirm = GoalConfirm {
            quote: Some("Confirm G-1.".into()),
            ..confirming(rev)
        };
        let res = r
            .state
            .run_write(async |w| confirm_goal(w, &run, at("G-1"), confirm).await)
            .await;
        assert_refused(
            res,
            "request.relay_not_allowed",
            "G-1 isn't confirmed yet. An unattended run can't relay",
        );
        let ny = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait.".into()),
        };
        let res = r
            .state
            .run_write(async |w| not_yet_goal(w, &run, at("G-1"), ny).await)
            .await;
        assert_refused(
            res,
            "request.relay_not_allowed",
            "G-1 isn't answered yet. An unattended run can't relay",
        );
    })
    .await;
}

#[tokio::test]
async fn already_answered_checks_agent_quote_and_asking_agent() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let req1 = read(&r.state, &r.sam, "G-1").await.waiting[0]
            .request
            .key
            .clone();
        let ny = |req: Option<String>, quote: Option<&str>| GoalNotYetAnswer {
            from_step_up_page: false,
            request: req,
            reason: NOT_YET.into(),
            quote: quote.map(str::to_owned),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.juno, at("G-1"), ny(None, Some("No"))).await)
            .await
            .unwrap();
        for blank in [None, Some("   ")] {
            let res = r
                .state
                .run_write(async |w| {
                    not_yet_goal(w, &r.juno, at("G-1"), ny(Some(req1.clone()), blank)).await
                })
                .await;
            assert_refused(
                res,
                "validation.failed",
                "G-1 isn't answered yet. A relay needs",
            );
        }
        assert_already_answered_confirm_checks(f, &r).await;
    })
    .await;
}

async fn assert_already_answered_confirm_checks(f: &Fixture, r: &RelayTeam) {
    let asker = sign_in(&r.resolver, f.agent_named(&r.sam, "Verifier").await, false);
    r.state
        .run_write(async |w| lorebay_core::join_goal(w, &asker, at("G-1")).await)
        .await
        .unwrap();
    r.state
        .run_write(async |w| lorebay_core::add_finding(w, &asker, at("G-1"), "C-1", pass()).await)
        .await
        .unwrap();
    r.state
        .run_write(async |w| lorebay_core::add_finding(w, &r.dana, at("G-1"), "C-1", pass()).await)
        .await
        .unwrap();
    let g2 = read(&r.state, &r.sam, "G-1").await;
    let req2 = g2.waiting[0].request.key.clone();
    let confirm = GoalConfirm {
        request: Some(req2),
        quote: Some("Confirm G-1.".into()),
        ..confirming(g2.revision)
    };
    r.state
        .run_write(async |w| confirm_goal(w, &r.juno, at("G-1"), confirm.clone()).await)
        .await
        .unwrap();
    let no_quote = GoalConfirm {
        quote: None,
        ..confirm.clone()
    };
    let res = r
        .state
        .run_write(async |w| confirm_goal(w, &r.juno, at("G-1"), no_quote).await)
        .await;
    assert_refused(
        res,
        "validation.failed",
        "G-1 isn't confirmed yet. A relay needs",
    );
    let res = r
        .state
        .run_write(async |w| confirm_goal(w, &asker, at("G-1"), confirm).await)
        .await;
    assert_refused(
        res,
        "request.relay_not_allowed",
        "G-1 isn't confirmed yet. Verifier raised it",
    );
}

#[tokio::test]
async fn keyed_repeat_refuses_posts_and_unattended_sign_ins() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let goal = read(&r.state, &r.sam, "G-1").await;
        let goal_id = goal.id.to_string();
        let ny_key = decision_key(
            &r.juno,
            "not_yet_goal",
            &goal_id,
            json!({"reason": NOT_YET}),
        );
        let ny = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait.".into()),
        };
        let ny_call = |caller| WriteCall {
            caller,
            operation: WriteOperation::NotYetGoal,
            target: CallTarget::Object(TargetKind::Goal, goal_id.as_str()),
            keyed: Some(&ny_key),
        };
        write_once(&r.state, ny_call(&r.juno), async |w| {
            let out = not_yet_goal(w, &r.juno, at("G-1"), ny.clone()).await?;
            Ok::<_, anyhow::Error>((
                out,
                RecordedOutcome {
                    status: 200,
                    result_ids: vec![goal.id],
                    erasure_entry_id: None,
                },
            ))
        })
        .await
        .unwrap();
        let posted = sign_in(&r.resolver, r.juno.clone(), true);
        let unattended = sign_in_with(&r.resolver, r.juno.clone(), (false, true));
        for blocked in [&posted, &unattended] {
            let err = write_once(&r.state, ny_call(blocked), async |_| {
                Err::<(Goal, RecordedOutcome), _>(anyhow::anyhow!("repeat should not run"))
            })
            .await
            .err()
            .unwrap();
            assert_eq!(
                err.downcast::<lorebay_core::SpaceError>().unwrap().code(),
                "request.relay_not_allowed"
            );
        }
        assert_keyed_confirm_repeat_refused(&r, &goal_id, goal.id, [&posted, &unattended]).await;
    })
    .await;
}

async fn assert_keyed_confirm_repeat_refused(
    r: &RelayTeam,
    goal_id: &str,
    goal_uuid: Uuid,
    blocked: [&Caller; 2],
) {
    r.state
        .run_write(async |w| lorebay_core::add_finding(w, &r.dana, at("G-1"), "C-1", pass()).await)
        .await
        .unwrap();
    let rev = relay_preview_rev(&r.state, &r.juno).await;
    let c_key = confirm_key(&r.juno, goal_id, json!({"revision": rev, "quote": "Yes"}));
    let confirm = GoalConfirm {
        quote: Some("Yes".into()),
        ..confirming(rev)
    };
    let c_call = |caller| WriteCall {
        caller,
        operation: WriteOperation::ConfirmGoal,
        target: CallTarget::Object(TargetKind::Goal, goal_id),
        keyed: Some(&c_key),
    };
    write_once(&r.state, c_call(&r.juno), async |w| {
        let out = confirm_goal(w, &r.juno, at("G-1"), confirm.clone()).await?;
        Ok::<_, anyhow::Error>((
            out,
            RecordedOutcome {
                status: 200,
                result_ids: vec![goal_uuid],
                erasure_entry_id: None,
            },
        ))
    })
    .await
    .unwrap();
    for caller in blocked {
        let err = write_once(&r.state, c_call(caller), async |_| {
            Err::<(ConfirmGoalOutcome, RecordedOutcome), _>(anyhow::anyhow!(
                "repeat should not run"
            ))
        })
        .await
        .err()
        .unwrap();
        assert_eq!(
            err.downcast::<lorebay_core::SpaceError>().unwrap().code(),
            "request.relay_not_allowed"
        );
    }
}

async fn setup_held_not_yet(f: &Fixture, r: &RelayTeam, extra_keys: &[&str]) {
    let mut terms = input();
    terms.checks = vec![pass_fail("The release is usable")];
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..r.sam.clone()
    };
    for key in extra_keys {
        r.state
            .run_write(async |w| set_goal(w, &r.sam, SPACE, terms.clone()).await)
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.dana, at(key), "C-1", pass()).await
            })
            .await
            .unwrap();
    }
    for key in ["G-1"].into_iter().chain(extra_keys.iter().copied()) {
        let waiting_req = &read(&r.state, &r.sam, key).await.waiting[0].request;
        let (req_key, req_id) = (waiting_req.key.clone(), waiting_req.id.to_string());
        let answer = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Wait.".into()),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.juno, at(key), answer).await)
            .await
            .unwrap();
        let hold = NotMeRequestInput {
            hold: Some(true),
            ..void_input(&decision_id(&r.state, &r.sam, &req_key).await.to_string())
        };
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: &req_key,
        };
        r.state
            .run_write(async |w| not_me_request(w, &web, target, hold).await)
            .await
            .unwrap();
        backdate(f, &req_id).await.unwrap();
    }
}

#[tokio::test]
async fn take_back_lost_holds_refreshes_reopened_goals_in_bulk() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        setup_held_not_yet(f, &r, &["G-2", "G-3"]).await;
        r.clock.advance(2 * DAY);
        tick(&r.state).await;
        let reads = Arc::new(AtomicUsize::new(0));
        let count = reads.clone();
        let mut db = f.database.clone();
        db.set_metric_callback(move |info| {
            if info.statement.sql.contains("FROM \"space_goal_pursuit\"") {
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        let metered = f.state_on(
            &db,
            Gates {
                clock: Some(r.clock.clone()),
                ..Gates::default()
            },
        );
        change_space_member_role(&metered, &f.person, SPACE, "sam", SpaceRole::Viewer)
            .await
            .unwrap();
        assert_eq!(reads.load(Ordering::Relaxed), 3);
        for key in ["G-1", "G-2", "G-3"] {
            let g = read(&r.state, &f.person, key).await;
            assert_eq!(g.health.health, None);
            assert_eq!(
                read_req(&r.state, &f.person, &g.waiting[0].request.key).await["status"],
                "pending"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn relayed_goal_decisions_record_owner_recipients() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("The release is usable")], (false, true)).await;
        let sam_id = Uuid::parse_str(r.sam.person_id()).unwrap();
        let ny = GoalNotYetAnswer {
            from_step_up_page: false,
            request: None,
            reason: NOT_YET.into(),
            quote: Some("Hold.".into()),
        };
        r.state
            .run_write(async |w| not_yet_goal(w, &r.juno, at("G-1"), ny).await)
            .await
            .unwrap();
        let ev1 = wait_for_events(&f.database, 1, |e| e.kind == "request.resolved")
            .await
            .unwrap()
            .into_iter()
            .find(|e| e.kind == "request.resolved")
            .unwrap();
        assert!(ev1.recipients.contains(&sam_id));

        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.dana, at("G-1"), "C-1", pass()).await
            })
            .await
            .unwrap();
        relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        let ev2 = wait_for_events(&f.database, 2, |e| e.kind == "request.resolved")
            .await
            .unwrap()
            .into_iter()
            .rfind(|e| e.kind == "request.resolved")
            .unwrap();
        assert!(ev2.recipients.contains(&sam_id));
    })
    .await;
}

async fn hold_and_settle_not_me(f: &Fixture, r: &RelayTeam, req_key: &str, req_id: &str) {
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..r.sam.clone()
    };
    let hold = NotMeRequestInput {
        hold: Some(true),
        ..void_input(&decision_id(&r.state, &r.sam, req_key).await.to_string())
    };
    let target = PersonRequestTarget::Space {
        space: SPACE,
        request: req_key,
    };
    r.state
        .run_write(async |w| not_me_request(w, &web, target, hold).await)
        .await
        .unwrap();
    backdate(f, req_id).await.unwrap();
    let jobs = settlement_job_with(f, r.state.clone()).await.unwrap();
    wait_for_events(&f.database, 1, |event| {
        event.kind == "request.decision_voided"
    })
    .await
    .unwrap();
    jobs.stop().await;
}

async fn stepped_goal(f: &Fixture) -> (Team, Caller) {
    let mut t = team(f).await;
    t.state = f.state_with(Gates {
        clock: Some(t.clock.clone()),
        decision_pages: lorebay_core::DecisionPages {
            step_up: true,
            ..Default::default()
        },
        ..Gates::default()
    });
    let mut terms = input();
    terms.checks.push(NewGoalCheck {
        kind: Some(GoalCheckKind::Target),
        target: Some(NewGoalTarget {
            name: "Partners".into(),
            unit: "partners".into(),
            direction: GoalDirection::AtLeast,
            baseline: 0.0,
            baseline_unit: None,
            target: 10.0,
        }),
        ..pass_fail("Partners are live")
    });
    t.state
        .run_write(async |write| set_goal(write, &t.sam, SPACE, terms).await)
        .await
        .unwrap();
    pursue(&t.state, &t.quill, "G-1").await.unwrap();
    record(&t, &t.quill, "C-1", pass()).await;
    record(
        &t,
        &t.quill,
        "C-2",
        NewFinding {
            verdict: None,
            reading: Some(lorebay_core::NewGoalReading {
                value: Some(12.0),
                unit: Some("partners".into()),
            }),
            ..pass()
        },
    )
    .await;
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        person_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..t.sam.clone()
    };
    (t, owner)
}

async fn step_up_goal(t: &Team, owner: &Caller, request: Uuid) {
    t.state
        .run_write(async |write| {
            lorebay_core::create_step_up(
                write,
                owner,
                lorebay_core::CreateStepUpInput {
                    request_id: Some(request),
                    goal_id: None,
                    target: lorebay_core::StepUpTarget::Goal,
                },
            )
            .await
        })
        .await
        .unwrap();
}

fn confirmed_claims(revision: i64, request: Uuid, passes: &[&str]) -> GoalConfirm {
    GoalConfirm {
        request: Some(request.to_string()),
        passes: passes.iter().map(|key| (*key).into()).collect(),
        ..confirming(revision)
    }
}

#[tokio::test]
async fn step_up_confirms_claimed_passes_as_the_owners_own() {
    databases(async |f| {
        let (mut t, owner) = stepped_goal(f).await;
        let reviewed = preview(&t, &owner).await;
        let request_id = goal(f, &t).await.waiting[0].request.id;
        step_up_goal(&t, &owner, request_id).await;
        let records = Records::default();
        t.state = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            records: Some(records.clone()),
            decision_pages: lorebay_core::DecisionPages {
                step_up: true,
                ..Default::default()
            },
            ..Gates::default()
        });
        let input = confirmed_claims(
            reviewed["revision"].as_i64().unwrap(),
            request_id,
            &["C-1", "C-2"],
        );
        for _ in 0..2 {
            let ConfirmGoalOutcome::Done(done) = confirm(&t, &owner, input.clone()).await.unwrap()
            else {
                panic!("confirmation still waits")
            };
            assert_eq!(done.state, GoalState::Achieved);
            assert_owner_passes(&done, &t.quill);
        }
        let kinds: Vec<_> = records
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .filter_map(|record| record.event_kind)
            .collect();
        assert_eq!(
            kinds
                .iter()
                .filter(|kind| **kind == lorebay_core::FINDING_ADDED)
                .count(),
            2
        );
        assert!(!kinds.contains(&lorebay_core::REQUEST_REVISED));
        assert!(
            !arrivals_of(&t)
                .await
                .iter()
                .any(|kind| kind == "check_flipped")
        );
    })
    .await;
}

fn assert_owner_passes(done: &Goal, quill: &Caller) {
    let first = &done.terms.checks[0].findings[0];
    assert_eq!(first.source.by.name, "sam");
    assert!(first.words.ends_with("Quill's evidence"), "{}", first.words);
    assert_eq!(
        first.evidence.as_ref().unwrap().by.id.to_string(),
        quill.agent_id().unwrap().to_string()
    );
    assert_eq!(
        done.terms.checks[1].findings[0]
            .reading
            .as_ref()
            .unwrap()
            .value,
        12.0
    );
}

#[tokio::test]
async fn step_up_confirmation_records_nothing_until_every_claim_is_passed() {
    databases(async |f| {
        let (t, owner) = stepped_goal(f).await;
        let revision = preview(&t, &owner).await["revision"].as_i64().unwrap();
        let request_id = goal(f, &t).await.waiting[0].request.id;
        step_up_goal(&t, &owner, request_id).await;
        assert_refused(
            confirm(&t, &owner, confirmed_claims(revision, request_id, &["C-1"])).await,
            "validation.failed",
            "1 to check",
        );
        assert_eq!(check(f, &t, 1).await.state, "claimed_pass");
        assert_eq!(check(f, &t, 2).await.state, "claimed_pass");
        assert!(matches!(
            confirm(
                &t,
                &owner,
                confirmed_claims(revision, request_id, &["C-1", "C-2"])
            )
            .await
            .unwrap(),
            ConfirmGoalOutcome::Done(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn confirmation_refuses_a_pass_on_a_check_no_agent_claims() {
    databases(async |f| {
        let (t, owner) = stepped_goal(f).await;
        let revision = preview(&t, &owner).await["revision"].as_i64().unwrap();
        let request_id = goal(f, &t).await.waiting[0].request.id;
        step_up_goal(&t, &owner, request_id).await;
        assert_refused(
            confirm(
                &t,
                &owner,
                confirmed_claims(revision, request_id, &["C-1", "C-2", "C-9"]),
            )
            .await,
            "validation.failed",
            "C-9 can't be passed here. Pass each claimed check once.",
        );
        assert!(matches!(
            confirm(
                &t,
                &owner,
                confirmed_claims(revision, request_id, &["C-1", "C-2"])
            )
            .await
            .unwrap(),
            ConfirmGoalOutcome::Done(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn changed_checks_leave_the_step_up_unspent() {
    databases(async |f| {
        let (t, owner) = stepped_goal(f).await;
        let revision = preview(&t, &owner).await["revision"].as_i64().unwrap();
        let request_id = goal(f, &t).await.waiting[0].request.id;
        step_up_goal(&t, &owner, request_id).await;
        record(&t, &t.quill, "C-1", pass()).await;
        assert_refused(
            confirm(
                &t,
                &owner,
                confirmed_claims(revision, request_id, &["C-1", "C-2"]),
            )
            .await,
            "goal.check_changed",
            "",
        );
        let current = preview(&t, &owner).await["revision"].as_i64().unwrap();
        assert!(matches!(
            confirm(
                &t,
                &owner,
                confirmed_claims(current, request_id, &["C-1", "C-2"])
            )
            .await
            .unwrap(),
            ConfirmGoalOutcome::Done(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn list_person_requests_finds_achievement_by_current_checks_and_evidence() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Zürich is usable")]).await;
        let finding = |evidence: &str| NewFinding {
            evidence: Some(evidence.into()),
            ..pass()
        };
        record(
            &t,
            &t.dana,
            "C-1",
            finding("https://ci.example.com/oldproof"),
        )
        .await;
        let goal = goal(f, &t).await;
        let key = request_key(&goal);
        for (keyword, expected) in [("ZURICH", Some(key)), ("oldproof", Some(key))] {
            assert_achievement_found(f, &t, keyword, expected).await;
        }
        record(
            &t,
            &t.dana,
            "C-1",
            finding("https://ci.example.com/newproof"),
        )
        .await;
        for (keyword, expected) in [("newproof", Some(key)), ("oldproof", None)] {
            assert_achievement_found(f, &t, keyword, expected).await;
        }
    })
    .await;
}

async fn assert_achievement_found(f: &Fixture, t: &Team, keyword: &str, expected: Option<&str>) {
    let page = list_person_requests(
        &t.state,
        &f.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        PersonRequestFilters::new(None, Some(keyword.into())).unwrap(),
    )
    .await
    .unwrap();
    let keys: Vec<_> = page
        .items
        .iter()
        .filter_map(|row| row.key.as_deref())
        .collect();
    assert_eq!(keys, expected.into_iter().collect::<Vec<_>>());
}

#[tokio::test]
async fn stale_achievement_refusal_follows_reader_language() {
    databases(async |f| {
        let t = waiting(f).await;
        let key = request_key(&goal(f, &t).await).to_owned();
        record(&t, &t.dana, "C-1", fail()).await;
        let read = request(f, &t, &key).await;
        assert_eq!(read["reason_code"], "request_stale.check_lost_pass");
        assert_eq!(
            read["reason_values"],
            json!({"goal": "G-1", "check": "C-1"})
        );
        let input = GoalConfirm {
            request: Some(key.clone()),
            ..GoalConfirm::default()
        };
        let refused = confirm(&t, &f.person, input).await.unwrap_err();
        let locale = t
            .state
            .settings()
            .catalogs
            .negotiate(["qaa"].into_iter(), 1)
            .unwrap();
        assert_eq!(
            refused.message().render(&locale).unwrap(),
            format!("[qaa] Nothing was recorded. {key} went stale: [qaa] G-1's C-1 lost its pass.")
        );
    })
    .await;
}
