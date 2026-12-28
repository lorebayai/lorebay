use std::cmp::max;
use std::ops::Range;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Caller, EventWake, GoalChanges, GoalDigestSpace, GoalHealthValue, LibraryState, LogConsumerJob,
    NewGoalUpdate, RemovalConfirmation, SpaceRole, SpendInput, change_goal, change_index_consumer,
    finish_task, read_goal_changes_in, register_positions, remove_space_member,
};
use lorebay_database::begin_read;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_types::{Clock, Parts, SystemClock};

use super::pursuit::{at, pursue};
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
        remove_space_member(
            &f.state,
            &f.person,
            SPACE,
            reader.person_id(),
            RemovalConfirmation::Confirmed,
        )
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
