use crate::helpers;
use std::cmp::max;
use std::ops::Range;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Caller, EventWake, GoalChanges, GoalDigestSpace, GoalHealthValue, LibraryState, LogConsumerJob,
    NewGoalUpdate, SpaceRole, SpendInput, change_goal, change_index_consumer, finish_task,
    read_goal_changes_in, register_positions,
};
use lorebay_database::begin_read;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_types::{Clock, Parts, SystemClock};

use super::pursuit::{at, pursue, release};
use super::tasks::start;
use super::{databases, input, member};
use crate::catch_up::Hints;
use crate::events::harness::{WAIT, eventually};
use crate::helpers::{Fixture, Gates, SPACE, target};
use crate::isolation::other_tenant;
use crate::task_claims::StepClock;

#[tokio::test]
async fn digest_ranks_five_changed_goals_and_keeps_outside_work() {
    databases(async |f| {
        let (state, window) = seed_digest(f).await;
        let jobs = index(f).await;
        caught_up(f, &state, &window).await;
        jobs.stop().await;
        let spaces = read(f, &state, &f.person, window.clone()).await.unwrap();
        let space = &spaces[0];
        assert_eq!(
            (space.goals.len(), space.more, space.done, space.failed),
            (5, 2, 1, 0)
        );
        assert_eq!(space.goals[0].key, "G-7");
        assert_eq!(space.goals[0].results, 1);
        assert!(space.goals[0].update.as_ref().unwrap().at < window.start);
        let updated = space.goals.iter().find(|row| row.key == "G-2").unwrap();
        assert!(updated.update.as_ref().unwrap().at >= window.start);
        assert_eq!(space.goals[0].spend, vec![("usd".into(), 12.5)]);
        assert!(space.goals[2].update.is_none());
        let quiet = window.end..window.end + TimeDelta::days(1);
        assert!(read(f, &state, &f.person, quiet).await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn digest_returns_checks_links_and_orders_off_track_first() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates {
            surfaces: vec![lorebay_core::SHORT_LINKS_SURFACE],
            ..Gates::default()
        });
        for n in 1..=6 {
            state
                .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, input()).await)
                .await
                .unwrap();
            pursue(&state, &f.agent, &format!("G-{n}")).await.unwrap();
        }
        // Make G-1..G-5 busier than G-6, then mark G-6 off track with 0/1 checks.
        change_busy_goals(f, &state).await;
        let finding = super::findings::fail();
        state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &f.person, at("G-6"), "C-1", finding).await
            })
            .await
            .unwrap();
        let window = Utc::now() - TimeDelta::days(1)..Utc::now() + TimeDelta::seconds(1);
        let jobs = index(f).await;
        caught_up(f, &state, &window).await;
        jobs.stop().await;
        let spaces = read(f, &state, &f.person, window).await.unwrap();
        let first = &spaces[0].goals[0];
        assert_eq!(first.key, "G-6");
        assert_eq!(first.health.as_deref(), Some("off_track"));
        assert_eq!((first.checks_passed, first.checks_total), (0, 1));
        assert!(
            first
                .short_link
                .as_deref()
                .is_some_and(|u| u.contains("/g/"))
        );
        assert!(!first.id.is_nil());
    })
    .await;
}

async fn change_busy_goals(f: &Fixture, state: &LibraryState) {
    for n in 1..=5 {
        for version in 1..=2 {
            let changes = GoalChanges {
                version,
                title: Some(format!("Busy {n} v{version}")),
                ..GoalChanges::default()
            };
            state
                .run_write(async |w| {
                    change_goal(w, &f.person, SPACE, &format!("G-{n}"), changes).await
                })
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn digest_hides_goals_from_other_orgs_and_removed_members() {
    databases(async |f| {
        f.space().await;
        let reader = member(f, "reader", SpaceRole::Contributor).await;
        let other = other_tenant(f).await;
        let goal = super::set(f, &f.person, SPACE, input()).await.unwrap();
        let changes = GoalChanges {
            version: 1,
            title: Some("Changed goal".into()),
            ..GoalChanges::default()
        };
        f.state
            .run_write(async |w| change_goal(w, &f.person, SPACE, &goal.key, changes).await)
            .await
            .unwrap();
        let window = Utc::now() - TimeDelta::days(1)..Utc::now() + TimeDelta::seconds(1);
        let error = read(f, &f.state, &reader, window.clone())
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "The catch-up index has not reached the digest window"
        );
        let jobs = index(f).await;
        caught_up(f, &f.state, &window).await;
        assert_eq!(
            read(f, &f.state, &reader, window.clone()).await.unwrap()[0]
                .goals
                .len(),
            1
        );
        assert!(
            read(f, &f.state, &other, window.clone())
                .await
                .unwrap()
                .is_empty()
        );
        helpers::remove_space_member_confirmed(&f.state, &f.person, SPACE, reader.person_id())
            .await
            .unwrap();
        let window = window.start..Utc::now() + TimeDelta::seconds(1);
        caught_up(f, &f.state, &window).await;
        jobs.stop().await;
        super::set(f, &other, SPACE, input()).await.unwrap();
        let window = window.start..Utc::now() + TimeDelta::seconds(1);
        assert!(read(f, &f.state, &reader, window).await.unwrap().is_empty());
    })
    .await;
}

async fn seed_digest(f: &Fixture) -> (LibraryState, Range<DateTime<Utc>>) {
    f.space().await;
    let clock = Arc::new(StepClock::at(
        SystemTime::now() - Duration::from_secs(24 * 3600),
    ));
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    for n in 1..=7 {
        state
            .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, &format!("G-{n}")).await.unwrap();
    }
    update(&state, &f.agent, "G-7", clock.now().into()).await;
    // Ordinary events use wall time; goal-update rows and task facts use the test clock.
    let start_at = Utc::now();
    let forward = (start_at - DateTime::<Utc>::from(clock.now())).num_seconds();
    clock.advance(u64::try_from(forward).unwrap() + 1);
    change_goals(f, &state).await;
    update(&state, &f.agent, "G-2", clock.now().into()).await;
    for goal in [Some("G-7"), None] {
        let task = start(&state, &f.agent, SPACE, "Finished work", goal).await;
        state
            .run_write(async |w| finish_task(w, &f.agent, target(&task), crate::ended()).await)
            .await
            .unwrap();
    }
    let window =
        start_at..max(Utc::now(), DateTime::<Utc>::from(clock.now())) + TimeDelta::seconds(1);
    (state, window)
}

async fn change_goals(f: &Fixture, state: &LibraryState) {
    for n in 1..=7 {
        let changes = GoalChanges {
            version: 1,
            title: Some(format!("Goal {n}")),
            ..GoalChanges::default()
        };
        state
            .run_write(async |w| change_goal(w, &f.person, SPACE, &format!("G-{n}"), changes).await)
            .await
            .unwrap();
    }
    for version in [2, 3] {
        let changes = GoalChanges {
            version,
            title: Some(format!("Busy goal {version}")),
            ..GoalChanges::default()
        };
        state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-7", changes).await)
            .await
            .unwrap();
    }
}

async fn update(state: &LibraryState, caller: &Caller, goal: &str, at_time: DateTime<Utc>) {
    let update = NewGoalUpdate {
        headline: Some("Ready for review".into()),
        health: Some(GoalHealthValue::OnTrack),
        spend: Some(
            SpendInput::builder()
                .amount(Some(12.5))
                .unit(Some("USD".to_owned()))
                .basis(Some("estimated".to_owned()))
                .as_of(Some(at_time.to_rfc3339()))
                .build(),
        ),
        ..NewGoalUpdate::default()
    };
    state
        .run_write(async |w| lorebay_core::add_goal_update(w, caller, at(goal), update).await)
        .await
        .unwrap();
}

async fn read(
    f: &Fixture,
    state: &LibraryState,
    caller: &Caller,
    window: Range<DateTime<Utc>>,
) -> anyhow::Result<Vec<GoalDigestSpace>> {
    let tx = begin_read(&f.database).await?;
    let rows = read_goal_changes_in(&tx, state, caller, window, 5).await;
    tx.commit().await?;
    rows
}

async fn caught_up(f: &Fixture, state: &LibraryState, window: &Range<DateTime<Utc>>) {
    assert!(
        eventually(WAIT, async || read(f, state, &f.person, window.clone())
            .await
            .is_ok())
        .await,
        "the catch-up consumer did not make the goal digest readable"
    );
}

async fn index(f: &Fixture) -> RunningJobs {
    let consumer =
        change_index_consumer(Arc::new(Hints::default()), [], Duration::from_secs(30 * 60));
    register_positions(&f.runtime, from_ref(&consumer))
        .await
        .unwrap();
    let job = LogConsumerJob::new(consumer, EventWake::default(), Arc::new(SystemClock)).unwrap();
    let mut parts = Parts::default();
    parts.insert(f.state.settings().core.clone());
    let settings = RunnerSettings::builder()
        .parts(Arc::new(parts))
        .database(f.runtime.clone())
        .leases(Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>)
        .roles(vec![ProcessRole::Work])
        .build();
    JobRunner::start(settings, vec![Arc::new(job)])
        .await
        .unwrap()
}

#[tokio::test]
async fn digest_and_digest_notifications_hide_muted_goals_and_agents_while_keeping_notices() {
    databases(async |f| {
        let seeded = seed_muted_digest(f).await;
        assert_muted_digest_and_notices(f, &seeded).await;
    })
    .await;
}

struct SeededMutedDigest {
    muted_agent: Caller,
    active_agent: Caller,
    muted_goal: lorebay_core::Goal,
    active_goal: lorebay_core::Goal,
    active_task: lorebay_core::CreatedTask,
    request_id: String,
    window: Range<DateTime<Utc>>,
}

async fn seed_muted_digest(f: &Fixture) -> SeededMutedDigest {
    f.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now() - Duration::from_secs(60)));
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let muted_agent = f.agent_named(&f.person, "muted-agent").await;
    let active_agent = f.agent_named(&f.person, "active-agent").await;
    let muted_goal = super::set(f, &f.person, SPACE, input()).await.unwrap();
    let active_goal = super::set(f, &f.person, SPACE, input()).await.unwrap();
    for (goal, title) in [(&muted_goal, "Muted goal"), (&active_goal, "Active goal")] {
        let changes = GoalChanges {
            version: 1,
            title: Some(title.into()),
            ..GoalChanges::default()
        };
        state
            .run_write(async |w| change_goal(w, &f.person, SPACE, &goal.key, changes).await)
            .await
            .unwrap();
    }
    pursue(&state, &active_agent, &active_goal.key)
        .await
        .unwrap();
    update_headline(&state, &active_agent, &active_goal.key, "Unmuted update").await;
    clock.advance(10);
    release(&state, &f.person, &active_goal.key, "hand off")
        .await
        .unwrap();
    pursue(&state, &muted_agent, &active_goal.key)
        .await
        .unwrap();
    update_headline(&state, &muted_agent, &active_goal.key, "Muted agent update").await;
    let _ = finish_digest_task(f, &muted_agent, "Muted agent task", &active_goal.key).await;
    let active_task =
        finish_digest_task(f, &active_agent, "Active agent task", &muted_goal.key).await;
    let open_task = start(
        &f.state,
        &active_agent,
        SPACE,
        "Goal open question",
        Some(&muted_goal.key),
    )
    .await;
    let request_id = seed_answered_request(f, &active_agent, &open_task.task_id).await;
    let window = Utc::now() - TimeDelta::days(1)..Utc::now() + TimeDelta::seconds(1);
    let jobs = index(f).await;
    caught_up(f, &f.state, &window).await;
    jobs.stop().await;
    SeededMutedDigest {
        muted_agent,
        active_agent,
        muted_goal,
        active_goal,
        active_task,
        request_id,
        window,
    }
}

async fn update_headline(state: &LibraryState, caller: &Caller, goal: &str, headline: &str) {
    let update = NewGoalUpdate {
        headline: Some(headline.into()),
        health: Some(GoalHealthValue::OnTrack),
        ..NewGoalUpdate::default()
    };
    state
        .run_write(async |w| lorebay_core::add_goal_update(w, caller, at(goal), update).await)
        .await
        .unwrap();
}

async fn seed_answered_request(
    f: &Fixture,
    agent: &Caller,
    task_id: &lorebay_types::Secret<String>,
) -> String {
    let q = lorebay_core::AskQuestion::builder()
        .to(f.person.person_id.clone())
        .question("Proceed?".to_owned())
        .task_id(Some(task_id.clone()))
        .wait(false)
        .build();
    let req = f
        .state
        .run_write(async |w| lorebay_core::ask_question(w, agent, SPACE, q).await)
        .await
        .unwrap();
    let answer = lorebay_core::RequestAnswer {
        text: Some("Yes".into()),
        ..lorebay_core::RequestAnswer::default()
    };
    let req_id = req.request.details.id;
    f.state
        .run_write(async |w| {
            lorebay_core::answer_request(w, &f.person, SPACE, &req_id, answer).await
        })
        .await
        .unwrap();
    req_id
}

async fn finish_digest_task(
    f: &Fixture,
    agent: &Caller,
    name: &str,
    goal_key: &str,
) -> lorebay_core::CreatedTask {
    let task = start(&f.state, agent, SPACE, name, Some(goal_key)).await;
    f.state
        .run_write(async |w| finish_task(w, agent, target(&task), crate::ended()).await)
        .await
        .unwrap();
    task
}

async fn assert_muted_digest_and_notices(f: &Fixture, s: &SeededMutedDigest) {
    let mute_state = f.state_with(Gates {
        surfaces: vec![lorebay_core::MUTES_SURFACE],
        ..Gates::default()
    });
    let person = Caller {
        account_id: Some(uuid::Uuid::now_v7().to_string()),
        ..f.person.clone()
    };
    for input in [
        lorebay_core::MuteInput {
            agent: s.muted_agent.agent_id(),
            goal: None,
        },
        lorebay_core::MuteInput {
            agent: None,
            goal: Some(s.muted_goal.id),
        },
    ] {
        mute_state
            .run_write(async |w| lorebay_core::add_mute(w, &person, SPACE, input).await)
            .await
            .unwrap();
    }
    let spaces = read(f, &f.state, &f.person, s.window.clone())
        .await
        .unwrap();
    assert_eq!(spaces.len(), 1);
    assert_eq!(spaces[0].goals.len(), 1);
    assert_eq!(spaces[0].goals[0].key, s.active_goal.key);
    assert_eq!(spaces[0].done, 0);
    let update = spaces[0].goals[0].update.as_ref().unwrap();
    assert_eq!(update.headline, "Unmuted update");
    assert_eq!(update.author, "active-agent");
    assert_muted_notification_reads(f, s).await;
}

async fn assert_muted_notification_reads(f: &Fixture, s: &SeededMutedDigest) {
    use crate::helpers::uid;
    use lorebay_core::{NotificationObjectKind, NotificationReadDecision};

    let muted = muted_digest_candidates(s);
    let active = digest_candidate(
        s,
        NotificationObjectKind::DigestUpdate,
        s.active_agent.agent_id(),
        vec![("goal".into(), s.active_goal.id)],
        "digest.update",
    );
    let notice = digest_candidate(
        s,
        NotificationObjectKind::Notice,
        s.muted_agent.agent_id(),
        vec![
            ("goal".into(), s.muted_goal.id),
            ("request".into(), uid(&s.request_id)),
        ],
        "questions.asked",
    );
    let mut all = muted.to_vec();
    all.extend([active.clone(), notice.clone()]);
    let mut decisions = lorebay_core::read_notifications_in(
        &f.database,
        Some(uid(&f.person.tenant_id)),
        Some(uid(&f.person.person_id)),
        &all,
    )
    .await
    .unwrap();
    for item in &muted {
        assert_eq!(
            decisions.remove(&item.id),
            Some(NotificationReadDecision::Denied)
        );
    }
    assert!(matches!(
        decisions.remove(&active.id),
        Some(NotificationReadDecision::Ready { .. })
    ));
    assert!(matches!(
        decisions.remove(&notice.id),
        Some(NotificationReadDecision::Ready { .. })
    ));
}

fn muted_digest_candidates(s: &SeededMutedDigest) -> [lorebay_core::NotificationReadCandidate; 4] {
    use crate::helpers::uid;
    use lorebay_core::NotificationObjectKind::DigestUpdate as Digest;

    let task_id = lorebay_core::decode_task_id(s.active_task.task_id.expose()).unwrap();
    [
        digest_candidate(
            s,
            Digest,
            None,
            vec![("goal".into(), s.muted_goal.id)],
            "digest.update",
        ),
        digest_candidate(
            s,
            Digest,
            s.active_agent.agent_id(),
            vec![("task".into(), task_id)],
            "digest.update",
        ),
        digest_candidate(
            s,
            Digest,
            s.active_agent.agent_id(),
            vec![("request".into(), uid(&s.request_id))],
            "digest.update",
        ),
        digest_candidate(
            s,
            Digest,
            s.muted_agent.agent_id(),
            vec![("goal".into(), s.active_goal.id)],
            "digest.update",
        ),
    ]
}

fn digest_candidate(
    s: &SeededMutedDigest,
    kind: lorebay_core::NotificationObjectKind,
    agent_id: Option<uuid::Uuid>,
    refs: Vec<(String, uuid::Uuid)>,
    key: &str,
) -> lorebay_core::NotificationReadCandidate {
    lorebay_core::NotificationReadCandidate::builder()
        .id(uuid::Uuid::now_v7())
        .agent_id(agent_id)
        .event_id(None)
        .kind(kind)
        .refs(refs)
        .space_id(Some(s.muted_goal.space.id))
        .type_key(key)
        .build()
}
