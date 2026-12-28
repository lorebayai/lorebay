use std::fmt::Debug;
use std::sync::Arc;

use lorebay_core::{
    ActorChannel, AgentDeparture, AgentDepartureInput, AgentMembershipEffect, CallTarget,
    GoalChanges, GoalDrop, LibraryState, NewSpace, NewTask, PursuedGoal, PursuitTarget,
    RemovalConfirmation, SpaceMemberError, SpaceRoleCapError, SpaceVisibility, WriteOperation,
    change_agent_member_role, change_goal, create_space_as_owner, create_task, drop_goal,
    end_agent_work, list_arrivals, preview_person_departure, pursue_goal, release_goal,
    remove_agent, remove_person_as, reopen_goal,
};
use sea_orm::TransactionTrait;

use super::health::{clock, tick};
use super::*;
use crate::helpers::{Gates, change_space_member_role, next_pid, title};
use crate::task_claims::StepClock;

const PERSON_PURSUES: &str = "Only agents pursue goals. Ask your agent to work on G-1.";

pub(super) fn at(key: &str) -> PursuitTarget<'_> {
    PursuitTarget {
        path_space: Some(SPACE),
        goal_id: key,
    }
}

pub(super) fn clocked(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    let clock = clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        ..Gates::default()
    });
    (state, clock)
}

pub(super) async fn pursue(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
) -> Result<Goal, GoalError> {
    pursue_full(state, caller, key)
        .await
        .map(|pursued| pursued.goal)
}

pub(super) async fn pursue_full(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
) -> Result<PursuedGoal, GoalError> {
    state
        .run_write(async |write| pursue_goal(write, caller, at(key)).await)
        .await
}

pub(super) async fn release(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    reason: &str,
) -> Result<Goal, GoalError> {
    state
        .run_write(async |write| release_goal(write, caller, at(key), reason).await)
        .await
}

pub(super) async fn read(state: &LibraryState, caller: &Caller, key: &str) -> Goal {
    get_goal(state, caller, SPACE, key, None)
        .await
        .unwrap()
        .goal
}

pub(super) fn assert_refused<T: Debug>(result: Result<T, GoalError>, code: &str, detail: &str) {
    let problem = result.unwrap_err().problem().unwrap();
    let refused = problem.detail.english();
    assert_eq!(problem.code.code, code, "{refused}");
    assert!(refused.starts_with(detail), "{refused}");
}

async fn sam_and_quill(f: &Fixture) -> (Caller, Caller) {
    f.space().await;
    let sam = member(f, "sam", SpaceRole::Contributor).await;
    let quill = f.agent_named(&sam, "Quill").await;
    set(f, &f.person, SPACE, input()).await.unwrap();
    // The first read opens Quill's session, so later notices reach it.
    assert!(arrivals(f, &quill).await.is_empty());
    (sam, quill)
}

pub(super) async fn arrivals(f: &Fixture, agent: &Caller) -> Vec<(String, String)> {
    list_arrivals(&f.state, agent, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.kind, item.words.unwrap_or_default()))
        .collect()
}

#[tokio::test]
async fn pursue_goal_names_pursuer_on_goal_and_lists() {
    databases(async |f| {
        let (sam, quill) = sam_and_quill(f).await;
        let goal = pursue(&f.state, &quill, "G-1").await.unwrap();
        let pursuer = goal.pursuer.unwrap();
        assert_eq!(pursuer.agent.id, uid(quill.agent().unwrap()));
        assert_eq!(pursuer.sponsor.id, uid(sam.person_id()));
        assert!(
            pursuer.words.starts_with("Quill · working on G-1 since "),
            "{}",
            pursuer.words
        );
        let value = get_goal(&f.state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        let value = serde_json::to_value(value).unwrap();
        assert!(
            value["pursuer"]["words"]
                .as_str()
                .unwrap()
                .starts_with("sam's Quill · working on G-1 since "),
            "{}",
            value["pursuer"]["words"]
        );
        assert_eq!(value["no_agent"], Value::Null);
        assert!(
            value["health"]["reason"]
                .as_str()
                .unwrap()
                .starts_with("New · first update due "),
            "{}",
            value["health"]["reason"]
        );
        assert_pursuer_lists(f, &quill, goal.id).await;
        let again = pursue(&f.state, &quill, "G-1").await.unwrap();
        assert_eq!(again.revision, goal.revision);
        assert_eq!(again.pursuer.unwrap().words, pursuer.words);
    })
    .await;
}

async fn assert_pursuer_lists(f: &Fixture, quill: &Caller, goal: uuid::Uuid) {
    for pursuer in [quill.agent().unwrap(), "Quill"] {
        let query = GoalQuery {
            pursuer: Some(pursuer.into()),
            ..GoalQuery::default()
        };
        let listed = list_goals(&f.state, &f.person, SPACE, query, page())
            .await
            .unwrap();
        assert_eq!(listed.items[0].id, goal);
        assert!(listed.items[0].pursuer.is_some());
    }
    let own = list_namespace_goals(&f.state, quill, None, GoalQuery::default(), page())
        .await
        .unwrap();
    assert_eq!(own.items.iter().map(|g| g.id).collect::<Vec<_>>(), [goal]);
}

#[tokio::test]
async fn pursue_goal_refuses_each_documented_error() {
    databases(async |f| {
        let (sam, quill) = sam_and_quill(f).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        drop_key(&f.state, &f.person, "G-2").await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let lark = f.agent_named(&viewer, "Lark").await;
        let outsider = outside_agent(f).await;
        let held = pursue(&f.state, &quill, "G-1").await.unwrap();
        for (caller, key, code, detail) in [
            (
                &f.agent,
                "G-1",
                "goal.pursued",
                "sam's Quill has been working on G-1 since ",
            ),
            (
                &f.agent,
                "G-2",
                "goal.state_invalid",
                "G-2 is dropped, so no agent can work on it.",
            ),
            (&sam, "G-1", "access.role_not_allowed", PERSON_PURSUES),
            (&sam, "G-9", "not_found.generic", ""),
            (&lark, "G-1", "access.role_not_allowed", ""),
            (&outsider, "G-1", "not_found.generic", ""),
        ] {
            assert_refused(pursue(&f.state, caller, key).await, code, detail);
        }
        let goal = read(&f.state, &f.person, "G-1").await;
        assert_eq!(goal.revision, held.revision);
        assert!(
            goal.pursuer
                .unwrap()
                .words
                .starts_with("sam's Quill · working on G-1 since ")
        );
    })
    .await;
}

// No operation declines a goal, so the row is written directly.
#[tokio::test]
async fn pursue_goal_names_declined_state_when_goal_is_declined() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        f.database
            .execute(
                Query::update()
                    .table(Alias::new("space_goal"))
                    .value(Alias::new("state"), "declined"),
            )
            .await
            .unwrap();
        assert_refused(
            pursue(&f.state, &quill, "G-1").await,
            "goal.state_invalid",
            "G-1 was declined, so no agent can work on it.",
        );
    })
    .await;
}

pub(super) async fn drop_key(state: &LibraryState, person: &Caller, key: &str) {
    let input = GoalDrop {
        reason: "Partner pulled out".into(),
        confirm: true,
    };
    state
        .run_write(async |write| drop_goal(write, person, SPACE, key, input).await)
        .await
        .unwrap();
}

async fn outside_agent(f: &Fixture) -> Caller {
    let (person, _) = org_member(
        &f.state,
        &TestCallerResolver::default(),
        &f.person,
        "outsider",
        &[],
    )
    .await;
    f.state
        .run_write(async |write| new_space(write, &person, "elsewhere").await)
        .await
        .unwrap();
    let agent = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: uuid::Uuid::now_v7().to_string(),
            name: "Outside".into(),
        }),
        ..person
    };
    f.join_agent(&agent, "elsewhere").await;
    agent
}

#[tokio::test]
async fn release_goal_puts_goal_at_risk_a_day_later() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        state
            .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(25 * 3600);
        tick(&state).await;
        assert!(read(&state, &f.person, "G-1").await.health.health.is_none());
        let goal = release(&state, &f.agent, "G-1", "Waiting on the partner")
            .await
            .unwrap();
        assert!(goal.pursuer.is_none());
        let released = goal.released.unwrap();
        assert_eq!(released.reason, "Waiting on the partner");
        assert_eq!(
            released.words,
            "research stopped working on G-1: 'Waiting on the partner'"
        );
        clock.advance(24 * 3600 - 1);
        tick(&state).await;
        assert!(read(&state, &f.person, "G-1").await.health.health.is_none());
        clock.advance(2);
        tick(&state).await;
        assert_eq!(
            read(&state, &f.person, "G-1").await.health.reason,
            "No agent is working on G-1"
        );
        assert_takeover(f, &state).await;
    })
    .await;
}

#[tokio::test]
async fn pursue_goal_keeps_new_pursuer_when_clocks_disagree() {
    databases(async |f| {
        f.space().await;
        let ((ahead, clock), (behind, _)) = (clocked(f), clocked(f));
        clock.advance(1);
        behind
            .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        pursue(&ahead, &f.agent, "G-1").await.unwrap();
        release(&ahead, &f.agent, "G-1", "Handing over")
            .await
            .unwrap();
        let moss = f.agent_named(&f.person, "Moss").await;
        pursue(&behind, &moss, "G-1").await.unwrap();
        let goal = read(&behind, &f.person, "G-1").await;
        assert!(goal.released.is_none());
        let pursuer = goal.pursuer.map(|pursuer| pursuer.agent.id);
        assert_eq!(pursuer, Some(uid(moss.agent().unwrap())));
        let goal = release(&behind, &moss, "G-1", "Done here").await.unwrap();
        assert!(goal.pursuer.is_none());
    })
    .await;
}

async fn assert_takeover(f: &Fixture, state: &LibraryState) {
    let moss = f.agent_named(&f.person, "Moss").await;
    let goal = pursue(state, &moss, "G-1").await.unwrap();
    assert!(goal.released.is_none());
    assert!(goal.health.health.is_none());
    let events = wait_for_events(&f.database, 2, |e| e.kind == "goal.pursuit_started")
        .await
        .unwrap();
    let started: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "goal.pursuit_started")
        .collect();
    assert_eq!(started.len(), 2);
    assert_eq!(started[1].metadata["agent_id"], moss.agent().unwrap());
    assert_eq!(
        started[1].metadata["took_over_from"],
        f.agent.agent().unwrap()
    );
}

#[tokio::test]
async fn release_goal_takes_owner_sponsor_and_pursuer_alone() {
    databases(async |f| {
        let (sam, quill) = sam_and_quill(f).await;
        let other = member(f, "bo", SpaceRole::Contributor).await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let nobody = "No agent is working on G-1.";
        for (caller, code, detail) in [
            (&f.person, "goal.not_pursuer", nobody),
            (&quill, "goal.not_pursuer", nobody),
            (&viewer, "access.role_not_allowed", ""),
        ] {
            assert_refused(release(&f.state, caller, "G-1", "No").await, code, detail);
        }
        pursue(&f.state, &quill, "G-1").await.unwrap();
        for (caller, reason, code, detail) in [
            (
                &other,
                "No",
                "access.role_not_allowed",
                "Only sam or alice can take sam's Quill off G-1.",
            ),
            (
                &f.agent,
                "No",
                "goal.not_pursuer",
                "sam's Quill is working on G-1; no other agent can release it.",
            ),
            (&f.person, "", "validation.failed", ""),
        ] {
            assert_refused(release(&f.state, caller, "G-1", reason).await, code, detail);
        }
        assert_taken_off(f, &quill, &f.person, "alice").await;
        pursue(&f.state, &quill, "G-1").await.unwrap();
        assert_taken_off(f, &quill, &sam, "sam").await;
    })
    .await;
}

async fn assert_taken_off(f: &Fixture, quill: &Caller, person: &Caller, name: &str) {
    let reason = "Quill's session ended.";
    let goal = release(&f.state, person, "G-1", reason).await.unwrap();
    assert!(goal.pursuer.is_none());
    let notice = (
        "pursuit_released".to_owned(),
        format!("{name} took you off G-1: '{reason}'"),
    );
    assert!(arrivals(f, quill).await.contains(&notice));
}

#[tokio::test]
async fn pursuit_ends_when_its_agent_loses_access() {
    databases(async |f| {
        f.space().await;
        let modes = [
            "disconnected",
            "agent_removed",
            "agent_viewer",
            "sponsor_viewer",
            "sponsor_capped",
            "sponsor_left",
            "sponsor_removed",
            "archived",
        ];
        for (number, mode) in modes.into_iter().enumerate() {
            let name = format!("sponsor{number}");
            let sponsor = member(f, &name, SpaceRole::Contributor).await;
            let agent = f.agent_named(&sponsor, &format!("Agent{number}")).await;
            set(f, &f.person, SPACE, input()).await.unwrap();
            let key = format!("G-{}", number + 1);
            pursue(&f.state, &agent, &key).await.unwrap();
            end_access(f, (&sponsor, &agent), (&name, mode)).await;
            let goal = read(&f.state, &f.person, &key).await;
            assert!(goal.pursuer.is_none(), "{mode}");
            assert_eq!(goal.state, GoalState::Active);
            let expected = match mode {
                "agent_viewer" => format!("Agent{number} became a Viewer of Team"),
                "sponsor_viewer" | "sponsor_capped" => format!("{name} became a Viewer of Team"),
                "disconnected" | "agent_removed" => "disconnected by alice".into(),
                _ => "disconnected by Lorebay".into(),
            };
            let released = goal.released.unwrap();
            assert_eq!(released.reason, expected, "{mode}");
            let code = if mode.contains("viewer") || mode == "sponsor_capped" {
                "work_end.became_viewer"
            } else {
                "work_end.disconnected"
            };
            assert_eq!(released.reason_code.as_deref(), Some(code));
            assert!(released.reason_values.unwrap().is_object());
        }
        assert_release_events(f).await;
    })
    .await;
}

async fn assert_release_events(f: &Fixture) {
    let events = wait_for_events(&f.database, 8, |e| e.kind == "goal.pursuit_released")
        .await
        .unwrap();
    let released: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "goal.pursuit_released")
        .collect();
    assert_eq!(
        released
            .iter()
            .map(|event| event.operation.as_str())
            .collect::<Vec<_>>(),
        [
            "RemoveAgent",
            "RemoveAgent",
            "ChangeMember",
            "ChangeMember",
            "ChangeSpaceRoleCap",
            "RemoveMember",
            "RemovePerson",
            "ArchiveSpace"
        ]
    );
    for event in released {
        // A Host changes a role cap with no caller, so that event names no actor.
        let expected = (event.operation != "ChangeSpaceRoleCap").then(|| uid(f.person.person_id()));
        let actor = event.actor.as_ref().map(|actor| actor.person_id);
        assert_eq!(actor, expected, "{}", event.operation);
    }
}

async fn end_access(f: &Fixture, (sponsor, agent): (&Caller, &Caller), (name, mode): (&str, &str)) {
    let id = agent.agent().unwrap();
    let (state, person) = (&f.state, &f.person);
    match mode {
        "disconnected" => disconnect(f, id).await,
        "agent_removed" => {
            remove_agent(state, person, SPACE, id, true).await.unwrap();
        }
        "agent_viewer" => {
            let agent = &agent.agent.as_ref().unwrap().name;
            change_agent_member_role(state, person, SPACE, agent, name, SpaceRole::Viewer)
                .await
                .unwrap();
        }
        "sponsor_viewer" => {
            change_space_member_role(state, person, SPACE, name, SpaceRole::Viewer)
                .await
                .unwrap();
        }
        "sponsor_capped" => cap(f, sponsor, SpaceRole::Viewer).await,
        "sponsor_left" => {
            remove_space_member(state, person, SPACE, name, RemovalConfirmation::Confirmed)
                .await
                .unwrap();
        }
        "sponsor_removed" => {
            state
                .run_write(async |write| remove_person_as(write, person, sponsor.person_id()).await)
                .await
                .unwrap();
        }
        _ => {
            archive_space(state, person, SPACE, true).await.unwrap();
        }
    }
}

pub(super) async fn disconnect(f: &Fixture, agent: &str) {
    let input = AgentDepartureInput::builder()
        .agent_id(agent)
        .space_id(None)
        .cause("agent_disconnected")
        .reason(lorebay_core::agent_work_reason(
            "alice",
            None,
            lorebay_core::TextSettings::default().reason,
        ))
        .actor_id(Some(f.person.person_id().to_owned()))
        .now(chrono::Utc::now().timestamp_millis())
        .membership(AgentMembershipEffect::Remove)
        .build();
    let tenant = &f.person.tenant_id;
    f.state
        .run_write(async |write| {
            write
                .begin_operation(&f.person, WriteOperation::RemoveAgent, CallTarget::None)
                .await??;
            let effects = end_agent_work(write, tenant, &input).await?;
            write.record(WriteOperation::RemoveAgent, tenant, Vec::new());
            write.record_departure(&effects)?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
}

async fn cap(f: &Fixture, person: &Caller, role: SpaceRole) {
    let input = SpaceRoleCapInput::new(Some(role), "Team policy").unwrap();
    let (tenant, id) = (&person.tenant_id, person.person_id());
    f.state
        .run_write(async |write| {
            change_space_role_cap(write, tenant, TenantKind::Org, id, input, true).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn pursuit_ends_keep_each_goals_own_health_time() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        clock.advance(24 * 3600);
        for due in ["2026-12-02", "2026-12-31"] {
            let mut terms = input();
            terms.due = due.into();
            state
                .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
                .await
                .unwrap();
        }
        for key in ["G-1", "G-2"] {
            pursue(&state, &f.agent, key).await.unwrap();
        }
        remove_agent(&state, &f.person, SPACE, f.agent.agent().unwrap(), true)
            .await
            .unwrap();
        clock.advance(12 * 3600 + 1);
        tick(&state).await;
        let first = read(&state, &f.person, "G-1").await.health;
        assert_eq!(first.reason, "1 d past deadline");
        assert!(read(&state, &f.person, "G-2").await.health.health.is_none());
        clock.advance(12 * 3600);
        tick(&state).await;
        assert_eq!(
            read(&state, &f.person, "G-2").await.health.reason,
            "No agent is working on G-2"
        );
    })
    .await;
}

#[tokio::test]
async fn goal_changes_and_drop_tell_the_pursuing_agent() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        pursue(&f.state, &quill, "G-1").await.unwrap();
        let changes = GoalChanges {
            version: 1,
            title: Some("Updated launch".into()),
            ..GoalChanges::default()
        };
        f.state
            .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        let changed = (
            "goal_changed".to_owned(),
            "G-1 is at terms v2 now, changed by alice. Read G-1 before you go on.".to_owned(),
        );
        assert!(arrivals(f, &quill).await.contains(&changed));
        assert_drop_tells(f, &quill).await;
    })
    .await;
}

async fn assert_drop_tells(f: &Fixture, quill: &Caller) {
    let preview = drop_preview(f).await;
    assert_eq!(preview.first().unwrap(), "Takes sam's Quill off G-1");
    let before = read(&f.state, &f.person, "G-1").await.revision;
    let (state, clock) = clocked(f);
    drop_key(&state, &f.person, "G-1").await;
    let dropped = read(&f.state, &f.person, "G-1").await;
    assert_eq!(dropped.revision, before + 1);
    assert!(dropped.pursuer.is_none());
    let notice = (
        "goal_dropped".to_owned(),
        "alice dropped G-1: 'Partner pulled out'. Stop working on it; nothing new is filed under G-1."
            .to_owned(),
    );
    assert!(arrivals(f, quill).await.contains(&notice));
    clock.advance(1);
    let reopened = state
        .run_write(async |write| reopen_goal(write, &f.person, SPACE, "G-1").await)
        .await
        .unwrap();
    assert!(reopened.released.is_none());
}

async fn drop_preview(f: &Fixture) -> Vec<String> {
    let input = GoalDrop {
        reason: "Partner pulled out".into(),
        confirm: false,
    };
    let refused = f
        .state
        .run_write(async |write| drop_goal(write, &f.person, SPACE, "G-1", input).await)
        .await
        .unwrap_err();
    match refused {
        GoalError::DropPreview { preview, .. } => {
            preview.into_iter().map(|line| line.english()).collect()
        }
        other => vec![other.to_string()],
    }
}

#[tokio::test]
async fn goal_drop_tells_the_pursuing_agent_about_its_task_too() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        pursue(&f.state, &quill, "G-1").await.unwrap();
        let task = NewTask::builder()
            .title(title("Goal work"))
            .goal(Some("G-1".to_owned()))
            .build();
        f.state
            .run_write(async |write| create_task(write, &quill, SPACE, task).await)
            .await
            .unwrap();
        arrivals(f, &quill).await;
        drop_key(&f.state, &f.person, "G-1").await;
        let notices: Vec<_> = arrivals(f, &quill)
            .await
            .into_iter()
            .filter(|(kind, _)| kind == "goal_dropped")
            .collect();
        assert_eq!(notices.len(), 2, "{notices:?}");
    })
    .await;
}

#[tokio::test]
async fn pursue_goal_leaves_one_pursuer_when_two_agents_ask() {
    with_postgres(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        let holder = f.database.begin().await.unwrap();
        holder
            .query_one(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("space_goal"))
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
        let mut writing = Vec::new();
        for caller in [quill, f.agent.clone()] {
            let (state, mut pid) = f.state_reporting_pid();
            writing.push(tokio::spawn(
                async move { pursue(&state, &caller, "G-1").await },
            ));
            f.wait_for_lock(next_pid(&mut pid).await).await;
        }
        holder.rollback().await.unwrap();
        let first = writing.remove(0).await.unwrap().unwrap();
        assert_eq!(first.pursuer.unwrap().agent.name, "Quill");
        let second = writing.remove(0).await.unwrap();
        assert_refused(
            second,
            "goal.pursued",
            "sam's Quill has been working on G-1 ",
        );
    })
    .await;
}

fn assert_releases(effects: &AgentDeparture, goal: &Goal) {
    assert_eq!(effects.released_goals, 1);
    let keys: Vec<_> = effects
        .released_goal_keys
        .iter()
        .map(|item| (item.space_id.clone(), item.key.as_str()))
        .collect();
    assert_eq!(keys, [(goal.space.id.to_string(), "G-1")]);
}

#[tokio::test]
async fn remove_agent_and_remove_member_list_goals_that_lose_their_agent() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        let goal = pursue(&f.state, &quill, "G-1").await.unwrap();
        let agent = quill.agent().unwrap();

        let preview = remove_agent(&f.state, &f.person, SPACE, agent, false)
            .await
            .unwrap();
        assert_releases(&preview.effects, &goal);
        let confirm = RemovalConfirmation::Preview;
        let refused = remove_space_member(&f.state, &f.person, SPACE, "sam", confirm).await;
        let Err(SpaceMemberError::ConfirmPreview(member)) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(member.agents[0].goals_released, 1);
        assert!(read(&f.state, &f.person, "G-1").await.pursuer.is_some());

        let removal = remove_agent(&f.state, &f.person, SPACE, agent, true)
            .await
            .unwrap();
        assert_releases(&removal.effects, &goal);
        assert!(read(&f.state, &f.person, "G-1").await.pursuer.is_none());
    })
    .await;
}

/// Quill pursues a goal in Team, and another in a Private space alice isn't in.
async fn pursue_in_two_spaces(f: &Fixture) -> (Caller, String) {
    let (sam, quill) = sam_and_quill(f).await;
    pursue(&f.state, &quill, "G-1").await.unwrap();
    let private = NewSpace::new("Quiet".into(), None)
        .unwrap()
        .with_visibility(SpaceVisibility::Private);
    let slug = create_space_as_owner(&f.state, &sam, private)
        .await
        .unwrap()
        .slug;
    f.join_agent(&quill, &slug).await;
    set(f, &sam, &slug, input()).await.unwrap();
    let target = PursuitTarget {
        path_space: Some(&slug),
        goal_id: "G-1",
    };
    f.state
        .run_write(async |write| pursue_goal(write, &quill, target).await)
        .await
        .unwrap();
    (sam, slug)
}

#[tokio::test]
async fn remove_person_and_role_cap_count_goals_that_lose_their_agent() {
    databases(async |f| {
        let (sam, private) = pursue_in_two_spaces(f).await;

        let transaction = f.database.begin().await.unwrap();
        let removal =
            preview_person_departure(&f.state, &transaction, &f.person, sam.person_id()).await;
        transaction.rollback().await.unwrap();
        let removal = removal.unwrap();
        assert_eq!(removal.agents[0].goals_released, 1);
        assert_eq!(removal.private_work.unwrap().goals_released, 1);

        // Capping sam needs someone to take the goal they hold there.
        add_space_member(&f.state, &sam, &private, "alice", SpaceRole::Admin)
            .await
            .unwrap();
        let cap = SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policy").unwrap();
        let tenant = &f.person.tenant_id;
        let refused = f
            .state
            .run_write(async |write| {
                let person = sam.person_id();
                change_space_role_cap(write, tenant, TenantKind::Org, person, cap, false).await
            })
            .await;
        let Err(SpaceRoleCapError::Preview(preview)) = refused else {
            panic!("{refused:?}");
        };
        let released = preview.spaces.iter().flat_map(|space| &space.agents);
        assert_eq!(released.map(|agent| agent.goals_released).sum::<u64>(), 2);
    })
    .await;
}

#[tokio::test]
async fn release_answers_bare_agent_name_to_another_persons_cli() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        pursue(&f.state, &quill, "G-1").await.unwrap();
        release(&f.state, &quill, "G-1", "Moving on").await.unwrap();
        let cli = Caller {
            channel: Some(ActorChannel::Cli),
            ..f.person.clone()
        };
        let released = read(&f.state, &cli, "G-1").await.released.unwrap();
        assert_eq!(released.agent.name, "Quill");
    })
    .await;
}

#[tokio::test]
async fn changing_terms_and_reopening_tell_verifiers_and_last_pursuer() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        let (state, clock) = clocked(f);
        let checker = f.agent_named(&f.person, "Verifier").await;
        f.join_agent(&checker, SPACE).await;
        assert!(arrivals_in(&state, &checker).await.is_empty());
        pursue(&state, &quill, "G-1").await.unwrap();
        state
            .run_write(async |w| lorebay_core::join_goal(w, &checker, at("G-1")).await)
            .await
            .unwrap();
        let changes = GoalChanges {
            version: 1,
            title: Some("Updated launch".into()),
            ..GoalChanges::default()
        };
        state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        assert!(
            arrivals_in(&state, &checker)
                .await
                .iter()
                .any(|(k, words)| {
                    k == "goal_changed" && words.contains("G-1 is at terms v2 now")
                })
        );
        pass_and_confirm(&state, &f.person, &checker, 2).await;
        clock.advance(1);
        state
            .run_write(async |w| reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        assert!(arrivals_in(&state, &quill).await.iter().any(|(k, words)| {
            k == "goal_reopened"
                && words.contains("alice reopened G-1 at terms v3")
                && words.contains("pursue it again")
        }));
        assert!(
            arrivals_in(&state, &checker)
                .await
                .iter()
                .any(|(k, words)| {
                    k == "goal_reopened"
                        && words.contains("alice reopened G-1 at terms v3")
                        && !words.contains("pursue it again")
                })
        );
    })
    .await;
}

#[tokio::test]
async fn reopening_dropped_goal_tells_last_pursuer() {
    databases(async |f| {
        let (_, quill) = sam_and_quill(f).await;
        let (state, clock) = clocked(f);
        pursue(&state, &quill, "G-1").await.unwrap();
        clock.advance(1);
        drop_key(&state, &f.person, "G-1").await;
        assert!(
            arrivals_in(&state, &quill)
                .await
                .iter()
                .any(|(k, _)| k == "goal_dropped")
        );
        clock.advance(1);
        state
            .run_write(async |w| reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        assert!(arrivals_in(&state, &quill).await.iter().any(|(k, words)| {
            k == "goal_reopened"
                && words.contains("alice reopened G-1 at terms v2")
                && words.contains("pursue it again")
        }));
    })
    .await;
}

async fn pass_and_confirm(state: &LibraryState, owner: &Caller, checker: &Caller, version: i64) {
    let pass = lorebay_core::NewFinding {
        verdict: Some(lorebay_core::GoalVerdict::Pass),
        evidence: Some("https://ci.example.com/1".into()),
        wording_version: Some(version),
        ..Default::default()
    };
    state
        .run_write(async |w| lorebay_core::add_finding(w, checker, at("G-1"), "C-1", pass).await)
        .await
        .unwrap();
    let preview = state
        .run_write(async |w| {
            lorebay_core::confirm_goal(w, owner, at("G-1"), lorebay_core::GoalConfirm::default())
                .await
        })
        .await
        .unwrap_err();
    let rev = match preview {
        GoalError::ConfirmPreview { preview, .. } => preview["revision"].as_i64(),
        _ => None,
    }
    .unwrap();
    state
        .run_write(async |w| {
            let input = lorebay_core::GoalConfirm {
                revision: Some(rev),
                confirm: true,
                ..lorebay_core::GoalConfirm::default()
            };
            lorebay_core::confirm_goal(w, owner, at("G-1"), input).await
        })
        .await
        .unwrap();
}

async fn arrivals_in(state: &LibraryState, caller: &Caller) -> Vec<(String, String)> {
    list_arrivals(state, caller, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.kind, item.words.unwrap_or_default()))
        .collect()
}
