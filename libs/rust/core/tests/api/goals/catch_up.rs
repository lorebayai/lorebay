use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Timelike, Utc};
use lorebay_core::{
    ActorChannel, Caller, FeedCard, FeedFilters, FeedPage, FeedPosition, Goal, LeaveRecipients,
    LibraryState, RemovalConfirmation, SeenMark, SeenObject, SeenRead, SpaceRole,
    get_since_you_looked, leave_space, list_feed, mark_seen,
};
use lorebay_storage::{ErasureCause, Scope as ErasureScope, ScopeKind};
use lorebay_types::Clock;
use serde_json::Value;
use uuid::Uuid;

use super::offers::{accept, offer};
use super::{databases, input, member, set};
use crate::catch_up::{index_change_at, index_feed, mark};
use crate::helpers::{Fixture, Gates, SPACE, TestCallerResolver, org_member, wait_for_events};
use crate::request_reads::RequestReadExt;
use crate::task_claims::StepClock;

#[tokio::test]
async fn list_feed_shows_set_goal_to_readers_until_goal_is_opened() {
    databases(async |f| {
        f.space().await;
        let ana = reader(member(f, "ana", SpaceRole::Contributor).await);
        let (outsider, _) = org_member(
            &f.state,
            &TestCallerResolver::default(),
            &f.person,
            "outsider",
            &[],
        )
        .await;
        let outsider = reader(outsider);
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        index(f, "goal.set", 1).await;
        let (state, _) = seen_state(f);
        let page = feed(&state, &ana, None, None).await;
        assert_eq!((page.total, page.items.len()), (1, 1));
        let card = &page.items[0];
        assert_eq!(card.record.id, goal.id.to_string());
        assert_eq!(card.lines.len(), 1);
        let line = &card.lines[0];
        assert_eq!(line.kind, "goal_state");
        assert_eq!(line.text, "Set this goal");
        assert_eq!(line.counts["goal_set"], 1);
        assert_eq!(
            line.actor.as_ref().unwrap().id.to_string(),
            f.person.person_id()
        );
        let live = live(&state, &ana, &goal.key).await;
        assert_eq!(live["by_subkind"]["goal_set"], 1);
        assert_eq!(counts(&state, &ana).await["by_kind"]["goal_updates"], 1);
        assert!(feed(&state, &outsider, None, None).await.items.is_empty());
        assert_eq!(counts(&state, &outsider).await["total"], 0);
        open(&state, &ana, &goal).await;
        assert_eq!(live_count(&state, &ana, &goal.key).await, 0);
    })
    .await;
}

#[tokio::test]
async fn list_feed_shows_accepted_handover_once_as_goal_update() {
    databases(async |f| {
        f.space().await;
        let ana = reader(member(f, "ana", SpaceRole::Contributor).await);
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let offered = offer(&f.state, &f.person, &dana, None).await.unwrap();
        index(f, "request.created", 1).await;
        let (state, clock) = seen_state(f);
        open(&state, &ana, &offered).await;
        clock.advance(1);
        let since = clock.now().into();
        let accepted = accept(&state, &dana, None).await.unwrap();
        index_at(f, "request.resolved", 1, since).await;
        let page = feed(&state, &ana, Some(since), None).await;
        assert_eq!((page.total, page.items.len()), (1, 1));
        let card = &page.items[0];
        let lines: Vec<_> = card
            .lines
            .iter()
            .filter(|line| line.counts.contains_key("goal_passed_on"))
            .collect();
        assert_eq!(lines.len(), 1);
        assert!(
            !card
                .lines
                .iter()
                .any(|line| line.counts.contains_key("answer"))
        );
        let line = lines[0];
        assert_eq!(line.counts["goal_passed_on"], 1);
        assert_eq!(line.kind, "goal_state");
        assert_eq!(
            line.text,
            format!(
                "G-1 passed to {} · handed over by {}",
                accepted.owner.name, goal.owner.name,
            )
        );
        assert_eq!(live_count(&state, &ana, &goal.key).await, 1);
        assert_eq!(counts(&state, &ana).await["by_kind"]["goal_updates"], 1);
        open(&state, &ana, &goal).await;
        assert_eq!(live_count(&state, &ana, &goal.key).await, 0);
    })
    .await;
}

#[tokio::test]
async fn list_feed_keeps_handover_when_owner_names_are_removed() {
    databases(async |f| {
        f.space().await;
        let ana = reader(member(f, "ana", SpaceRole::Contributor).await);
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        offer(&f.state, &f.person, &dana, None).await.unwrap();
        let (state, clock) = seen_state(f);
        let since = clock.now().into();
        let accepted = accept(&state, &dana, None).await.unwrap();
        index_at(f, "request.resolved", 1, since).await;
        let events = wait_for_events(&f.database, 1, |e| e.kind == "goal.owner_changed")
            .await
            .unwrap();
        for (person, text) in [
            (
                goal.owner.id,
                format!(
                    "G-1 passed to {} · handed over by Removed",
                    accepted.owner.name
                ),
            ),
            (
                accepted.owner.id,
                "G-1 passed to Removed · handed over by Removed".into(),
            ),
        ] {
            mark(
                f,
                &events[0],
                ErasureScope {
                    kind: ScopeKind::Record,
                    id: person,
                },
                ErasureCause::Removal,
            )
            .await;
            let page = feed(&state, &ana, Some(since), None).await;
            assert_eq!((page.total, page.items.len()), (1, 1));
            let card = &page.items[0];
            assert_eq!((card.count, card.lines.len()), (1, 1));
            assert_eq!(card.lines[0].text, text);
            assert_eq!(card.lines[0].counts["goal_passed_on"], 1);
            assert_eq!(live_count(&state, &ana, &goal.key).await, 1);
        }
        open(&state, &ana, &goal).await;
        assert_eq!(live_count(&state, &ana, &goal.key).await, 0);
    })
    .await;
}

#[tokio::test]
async fn list_feed_groups_goals_passed_on_after_owner_leaves_into_one_space_card() {
    databases(async |f| {
        f.space().await;
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let ana = reader(member(f, "ana", SpaceRole::Contributor).await);
        let first = set(f, &bob, SPACE, input()).await.unwrap();
        let second = set(f, &bob, SPACE, input()).await.unwrap();
        index(f, "goal.set", 2).await;
        let (state, clock) = seen_state(f);
        open(&state, &ana, &first).await;
        open(&state, &ana, &second).await;
        clock.advance(1);
        let since = clock.now().into();
        leave_space(
            &state,
            &bob,
            SPACE,
            &LeaveRecipients::default(),
            RemovalConfirmation::Confirmed,
        )
        .await
        .unwrap();
        index_at(f, "goal.owner_changed", 2, since).await;
        let page = feed(&state, &ana, Some(since), None).await;
        assert_eq!((page.total, page.items.len()), (1, 1));
        let card = &page.items[0];
        assert_eq!(card.record.kind, "space");
        assert_eq!((card.count, card.lines.len()), (2, 2));
        let passed = super::get_goal(&state, &ana, SPACE, &first.key, None)
            .await
            .unwrap();
        assert_departure_lines(card, [&first, &second], &passed.goal.owner.name);
        let filtered = feed(&state, &ana, Some(since), Some(&first.key)).await;
        assert_eq!((filtered.total, filtered.items.len()), (1, 1));
        assert_eq!(filtered.items[0].id, card.id);
        assert_eq!(filtered.items[0].lines.len(), 1);
        assert!(
            filtered.items[0].lines[0]
                .records
                .iter()
                .any(|r| r.id == first.id.to_string())
        );
        assert_eq!(live_count(&state, &ana, &first.key).await, 1);
        assert_eq!(live_count(&state, &ana, &second.key).await, 1);
        open(&state, &ana, &first).await;
        assert_eq!(live_count(&state, &ana, &first.key).await, 0);
        assert_eq!(live_count(&state, &ana, &second.key).await, 1);
    })
    .await;
}

fn assert_departure_lines(card: &FeedCard, goals: [&Goal; 2], owner: &str) {
    for goal in goals {
        let line = card
            .lines
            .iter()
            .find(|line| {
                line.records
                    .iter()
                    .any(|record| record.id == goal.id.to_string())
            })
            .unwrap();
        assert_eq!(line.counts["goal_passed_on"], 1);
        assert_eq!(
            line.text,
            format!(
                "{} passed to {} · {} left the space",
                goal.key, owner, goal.owner.name,
            )
        );
    }
}

fn reader(caller: Caller) -> Caller {
    Caller {
        channel: Some(ActorChannel::Web),
        account_id: Some(Uuid::now_v7().to_string()),
        ..caller
    }
}

fn seen_state(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    let at = (Utc::now() + TimeDelta::seconds(1))
        .with_nanosecond(0)
        .unwrap();
    let clock = Arc::new(StepClock::at(at.into()));
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        seen_state: true,
        ..Default::default()
    });
    (state, clock)
}

async fn index(f: &Fixture, kind: &str, minimum: usize) {
    wait_for_events(&f.database, minimum, |event| event.kind == kind)
        .await
        .unwrap();
    index_feed(f, 1, |record| {
        matches!(record.kind.as_str(), "goal" | "request")
    })
    .await;
}

async fn index_at(f: &Fixture, kind: &str, minimum: usize, at: DateTime<Utc>) {
    let events = wait_for_events(&f.database, minimum, |event| event.kind == kind)
        .await
        .unwrap();
    for event in events.iter().filter(|event| {
        matches!(
            event.kind.as_str(),
            "goal.owner_changed" | "request.resolved"
        )
    }) {
        index_change_at(f, event, at).await.unwrap();
    }
}

async fn feed(
    state: &LibraryState,
    caller: &Caller,
    since: Option<DateTime<Utc>>,
    goal: Option<&str>,
) -> FeedPage {
    list_feed(
        state,
        caller,
        "team",
        FeedFilters {
            since,
            goal: goal.map(str::to_owned),
            space: goal.map(|_| SPACE.to_owned()),
            ..Default::default()
        },
        FeedPosition::default(),
    )
    .await
    .unwrap()
}

async fn live(state: &LibraryState, caller: &Caller, goal: &str) -> Value {
    serde_json::to_value(
        get_since_you_looked(
            state,
            caller,
            "team",
            SeenRead::LiveView {
                space: SPACE.into(),
                goal: Some(goal.into()),
                task: None,
            },
        )
        .await
        .unwrap(),
    )
    .unwrap()
}

async fn live_count(state: &LibraryState, caller: &Caller, goal: &str) -> u64 {
    live(state, caller, goal).await["total"].as_u64().unwrap()
}

async fn counts(state: &LibraryState, caller: &Caller) -> Value {
    serde_json::to_value(
        get_since_you_looked(
            state,
            caller,
            "team",
            SeenRead::Counts {
                space: None,
                spaces: Vec::new(),
                kinds: Default::default(),
                bars: None,
            },
        )
        .await
        .unwrap(),
    )
    .unwrap()
}

async fn open(state: &LibraryState, caller: &Caller, goal: &Goal) {
    let request = goal
        .waiting
        .iter()
        .map(RequestReadExt::expect_full)
        .find(|request| request.kind == "ownership")
        .map(|request| request.request.id);
    mark_seen(
        state,
        caller,
        "team",
        Some(SPACE),
        SeenMark::Open {
            object: SeenObject {
                kind: "goal".into(),
                id: goal.key.clone(),
            },
            request,
        },
    )
    .await
    .unwrap();
}
