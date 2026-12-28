use lorebay_core::{
    ActorChannel, Caller, CheckpointHeadline, CreatedTask, GOAL_HEALTH_CHANGED, Goal, GoalApproval,
    GoalChanges, GoalDecline, GoalDrop, GoalError, GoalGateChanges, GoalHealthValue, GoalState,
    LibraryState, NewCheckpoint, NewGoalGate, NewGoalUpdate, OfferTask, Position, ProposedGoal,
    TaskChanges, TaskFlagKind, TaskGoalChange, TaskState, add_checkpoint, add_goal_update,
    approve_goal, change_goal, change_goal_gates, change_task, claim_task, decline_goal,
    deliver_ordinary_arrivals, drop_goal, get_goal, list_arrivals, offer_task, propose_goal,
    pursue_goal, read_events, read_person_request, read_task, reopen_goal,
};
use serde_json::json;

use super::health::tick;
use super::pursuit::{at, disconnect};
use super::{databases, member};
use crate::helpers::{SPACE, browser, target, title};

fn input() -> ProposedGoal {
    serde_json::from_value(json!({"title":"Launch plan","outcome":{"parts":[{"quoted":"Ship the release"},{"inferred":" for the team"}]},"checks":[{"wording":{"parts":[{"inferred":"The release is usable"}]}}],"due":"2099-12-31"})).unwrap()
}

async fn propose(state: &LibraryState, caller: &Caller) -> Goal {
    state
        .run_write(async |w| propose_goal(w, caller, SPACE, input()).await)
        .await
        .unwrap()
}

async fn approve(
    state: &LibraryState,
    caller: &Caller,
    goal: &Goal,
    quote: Option<&str>,
    version: i64,
) -> Result<Goal, GoalError> {
    let input = GoalApproval {
        from_step_up_page: false,
        request: goal.proposed.as_ref().map(|p| p.request.id.to_string()),
        version,
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| approve_goal(w, caller, at(&goal.id.to_string()), input).await)
        .await
}

#[tokio::test]
async fn agent_proposes_goal_and_owner_approves_it() {
    databases(async |f| {
        f.space().await;
        deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap();
        let listener = f.agent_named(&f.person, "Listener").await;
        deliver_ordinary_arrivals(&f.state, &listener)
            .await
            .unwrap();
        let goal = propose(&f.state, &f.agent).await;
        let proposed = goal.proposed.as_ref().unwrap();
        let read = read_person_request(&f.state, &f.person, SPACE, &proposed.request.key)
            .await
            .unwrap();
        let read = serde_json::to_value(read).unwrap();
        assert_eq!(
            read["words"]["proposals"][0]["goal"]["id"],
            goal.id.to_string()
        );
        assert_eq!(read["decisions"][1]["bound"]["version"], 1);
        assert_eq!(
            serde_json::to_value(&goal).unwrap()["terms"]["outcome"]["parts"][1]["inferred"],
            " for the team"
        );
        let arrivals = deliver_ordinary_arrivals(&f.state, &listener)
            .await
            .unwrap();
        assert!(
            arrivals
                .items
                .iter()
                .any(|arrival| arrival.kind == "request"
                    && arrival.request_id.as_deref() == Some(&proposed.request.id.to_string()))
        );
        let active = approve(&f.state, &f.person, &goal, None, 1).await.unwrap();
        assert_eq!(active.state, GoalState::Active);
        assert_proposer_told(&f.state, &f.agent, &goal.key).await;
        f.state
            .run_write(async |w| pursue_goal(w, &f.agent, at(&goal.key)).await)
            .await
            .unwrap();
        let old = GoalDecline {
            from_step_up_page: false,
            request: Some(proposed.request.id.to_string()),
            version: 1,
            reason: "Later".into(),
            quote: None,
        };
        let refused = f
            .state
            .run_write(async |w| decline_goal(w, &f.person, at(&goal.key), old).await)
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("already approved"));
    })
    .await;
}

#[tokio::test]
async fn proposed_goal_takes_no_pursuit_or_task() {
    databases(async |f| {
        f.space().await;
        let goal = propose(&f.state, &f.agent).await;
        assert!(matches!(
            f.state
                .run_write(async |w| pursue_goal(w, &f.agent, at(&goal.key)).await)
                .await,
            Err(GoalError::StateInvalid(_))
        ));
        let task = lorebay_core::NewTask::builder()
            .title(title("Ship it"))
            .goal(Some(goal.key.clone()))
            .build();
        let refused = f
            .state
            .run_write(async |w| lorebay_core::create_task(w, &f.agent, SPACE, task).await)
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("still proposed"));
    })
    .await;
}

#[tokio::test]
async fn proposal_is_refused_to_viewers_and_its_proposer_cant_relay() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let viewer = member(f, "reader", lorebay_core::SpaceRole::Viewer).await;
        let agent = f.agent_named(&viewer, "Reader").await;
        let refused = f
            .state
            .run_write(async |w| propose_goal(w, &agent, SPACE, input()).await)
            .await
            .unwrap_err();
        assert!(matches!(refused, GoalError::Access(_)));
        let goal = propose(&r.state, &r.quill).await;
        let refused = approve(&r.state, &r.quill, &goal, Some("Approved"), 1)
            .await
            .unwrap_err();
        assert!(matches!(
            refused,
            GoalError::RelayNotAllowed(_) | GoalError::StepUpRelay { .. }
        ));
        assert!(
            refused.to_string().contains("proposed it or works on it"),
            "{refused}"
        );
        assert_eq!(
            get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
                .await
                .unwrap()
                .goal
                .state,
            GoalState::Proposed
        );
    })
    .await;
}

#[tokio::test]
async fn declined_goal_returns_to_proposed_when_taken_back() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        let input = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: 1,
            reason: "Not now".into(),
            quote: Some("Not now".into()),
        };
        let declined = r
            .state
            .run_write(async |w| decline_goal(w, &r.juno, at(&goal.key), input).await)
            .await
            .unwrap();
        assert_eq!(declined.health.reason, "Declined");
        let key = &goal.proposed.as_ref().unwrap().request.key;
        let decision = relayed_decision(&r, key).await;
        deliver_ordinary_arrivals(&r.state, &r.juno).await.unwrap();
        let preview = super::confirming::confirm_not_me(&r, key, decision).await;
        assert_eq!(preview, vec![format!("Returns {} to Proposed.", goal.key)]);
        let juno_arrivals = list_arrivals(&r.state, &r.juno, None).await.unwrap().items;
        assert!(juno_arrivals.iter().any(|item| item.kind == "not_me"));
        let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap();
        assert_eq!(read.goal.state, GoalState::Proposed);
        assert_eq!(read.goal.revision, declined.revision + 1);
        assert_eq!(read.goal.proposed.unwrap().version, 2);
    })
    .await;
}

#[tokio::test]
async fn not_me_returns_goal_to_proposed_with_its_work() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        let approved = approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
            .await
            .unwrap();
        assert_eq!(approved.terms.made.relayed.unwrap().by.name, "Juno");
        r.state
            .run_write(async |w| pursue_goal(w, &r.quill, at(&goal.key)).await)
            .await
            .unwrap();
        let achievement = open_achievement(&r, &goal).await;
        let work = super::tasks::start(&r.state, &r.quill, SPACE, "Ship it", Some(&goal.key)).await;
        let planned = super::tasks::try_plan(
            &r.state,
            (&r.quill, SPACE),
            work.task_id.expose(),
            "Draft post",
            None,
        )
        .await
        .unwrap();
        let key = &goal.proposed.as_ref().unwrap().request.key;
        let decision = relayed_decision(&r, key).await;
        deliver_ordinary_arrivals(&r.state, &r.quill).await.unwrap();
        let preview = super::confirming::confirm_not_me(&r, key, decision).await;
        assert!(preview[0].contains("Proposed"));
        let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(read.state, GoalState::Proposed);
        assert!(read.pursuer.is_none());
        assert!(read.terms.made.relayed.is_none());
        assert_eq!(read.terms.version, 1);
        assert_returned_tasks(&r, (&planned.key, &work.key)).await;
        let achievement = read_person_request(&r.state, &r.sam, SPACE, &achievement)
            .await
            .unwrap();
        let achievement = serde_json::to_value(achievement).unwrap();
        assert_eq!(achievement["status"], "stale");
        assert_eq!(
            achievement["reason_code"],
            "request_stale.goal_returned_to_proposed"
        );
        assert_eq!(achievement["reason_values"], json!({"goal":goal.key}));
        assert_previous_version_refused(&r, &read).await;
        assert_returned_notice(&r, &read).await;
    })
    .await;
}

#[tokio::test]
async fn not_me_approval_tells_verifier() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let checker = f.agent_named(&r.sam, "Verifier").await;
        f.join_agent(&checker, SPACE).await;
        let goal = propose(&r.state, &r.quill).await;
        approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
            .await
            .unwrap();
        r.state
            .run_write(async |w| lorebay_core::join_goal(w, &checker, at(&goal.key)).await)
            .await
            .unwrap();
        deliver_ordinary_arrivals(&r.state, &checker).await.unwrap();
        let key = &goal.proposed.as_ref().unwrap().request.key;
        let decision = relayed_decision(&r, key).await;
        super::confirming::confirm_not_me(&r, key, decision).await;
        let items = deliver_ordinary_arrivals(&r.state, &checker)
            .await
            .unwrap()
            .items;
        assert!(items.iter().any(|a| a.kind == "goal_returned"));
    })
    .await;
}

#[tokio::test]
async fn proposed_goal_still_waits_when_its_agent_leaves() {
    databases(async |f| {
        f.space().await;
        let goal = propose(&f.state, &f.agent).await;
        disconnect(f, f.agent.agent().unwrap()).await;
        let read = read_person_request(
            &f.state,
            &f.person,
            SPACE,
            &goal.proposed.unwrap().request.key,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::to_value(read).unwrap()["status"], "pending");
    })
    .await;
}

async fn relayed_decision(r: &super::confirming::RelayTeam, key: &str) -> uuid::Uuid {
    let read = read_person_request(&r.state, &r.sam, SPACE, key)
        .await
        .unwrap();
    serde_json::to_value(read).unwrap()["resolution"]["not_me"]["decision"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn assert_previous_version_refused(r: &super::confirming::RelayTeam, read: &Goal) {
    assert!(matches!(
        approve(&r.state, &r.sam, read, None, 1).await,
        Err(GoalError::ProposalVersionChanged { .. })
    ));
    let input = GoalDecline {
        from_step_up_page: false,
        request: None,
        version: 1,
        reason: "Later".into(),
        quote: None,
    };
    assert!(matches!(
        r.state
            .run_write(async |w| decline_goal(w, &r.sam, at(&read.key), input).await)
            .await,
        Err(GoalError::ProposalVersionChanged { .. })
    ));
}

async fn assert_proposer_told(state: &LibraryState, agent: &Caller, key: &str) {
    let arrivals = deliver_ordinary_arrivals(state, agent).await.unwrap();
    assert!(arrivals.items.iter().any(|a| {
        a.kind == "answer"
            && a.words.as_deref().is_some_and(|w| {
                w.contains(&format!("approved {key}"))
                    && w.contains("whether you should work on it")
            })
    }));
}

async fn assert_returned_notice(r: &super::confirming::RelayTeam, goal: &Goal) {
    let arrivals = deliver_ordinary_arrivals(&r.state, &r.quill).await.unwrap();
    assert!(arrivals.items.iter().any(|a| {
        a.kind == "goal_returned"
            && a.words
                .as_deref()
                .is_some_and(|w| w.contains(&format!("{} returned to Proposed", goal.key)))
    }));
}

async fn assert_returned_tasks(r: &super::confirming::RelayTeam, (planned, working): (&str, &str)) {
    assert_eq!(
        read_task(&r.state, &r.sam, SPACE, planned, None)
            .await
            .unwrap()
            .task
            .state,
        TaskState::Canceled
    );
    let task = read_task(&r.state, &r.sam, SPACE, working, None)
        .await
        .unwrap()
        .task;
    assert!(
        task.flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::NotInForce)
    );
}

async fn open_achievement(r: &super::confirming::RelayTeam, goal: &Goal) -> String {
    r.state
        .run_write(async |write| {
            lorebay_core::add_finding(write, &r.sam, at(&goal.key), "C-1", super::findings::pass())
                .await
        })
        .await
        .unwrap();
    let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    read.waiting
        .into_iter()
        .find(|waiting| waiting.kind == "achievement")
        .unwrap()
        .request
        .key
}

async fn claimed_proposal_work(
    r: &super::confirming::RelayTeam,
    goal: &Goal,
    holder: &Caller,
) -> CreatedTask {
    let parent = super::tasks::start(
        &r.state,
        &r.quill,
        SPACE,
        "Prepare release",
        Some(&goal.key),
    )
    .await;
    let task = super::tasks::try_plan(
        &r.state,
        (&r.quill, SPACE),
        parent.task_id.expose(),
        "Ship it",
        None,
    )
    .await
    .unwrap();
    r.state
        .run_write(async |w| claim_task(w, holder, target(&task)).await)
        .await
        .unwrap();
    task
}

#[tokio::test]
async fn departure_cancels_claimed_work_with_current_proposal_reason() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release opens")],
            (false, false),
        )
        .await;
        for (decline, reason) in [
            (false, "work_end.goal_returned_to_proposed"),
            (true, "work_end.not_needed"),
        ] {
            let goal = propose(&r.state, &r.quill).await;
            approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
                .await
                .unwrap();
            let holder = f
                .agent_named(
                    &r.sam,
                    if decline {
                        "Later holder"
                    } else {
                        "First holder"
                    },
                )
                .await;
            let task = claimed_proposal_work(&r, &goal, &holder).await;
            let key = &goal.proposed.as_ref().unwrap().request.key;
            let decision = relayed_decision(&r, key).await;
            super::confirming::confirm_not_me(&r, key, decision).await;
            if decline {
                let input = GoalDecline {
                    from_step_up_page: false,
                    request: None,
                    version: 2,
                    reason: "Not now".into(),
                    quote: None,
                };
                let sam_web = Caller {
                    channel: Some(ActorChannel::Web),
                    ..r.sam.clone()
                };
                r.state
                    .run_write(async |w| decline_goal(w, &sam_web, at(&goal.key), input).await)
                    .await
                    .unwrap();
            }
            disconnect(f, holder.agent().unwrap()).await;
            let read = read_task(&r.state, &r.sam, SPACE, &task.key, None)
                .await
                .unwrap()
                .task;
            assert_eq!(read.state, TaskState::Canceled);
            assert_eq!(read.state_reason_code.as_deref(), Some(reason));
        }
    })
    .await;
}

async fn proposal_cancellation_tree(
    r: &super::confirming::RelayTeam,
    goal: &Goal,
    recipient: &Caller,
) -> (CreatedTask, CreatedTask, CreatedTask) {
    let root = claimed_proposal_work(r, goal, &r.quill).await;
    let child = super::tasks::try_plan(
        &r.state,
        (&r.quill, SPACE),
        root.task_id.expose(),
        "Working child",
        None,
    )
    .await
    .unwrap();
    r.state
        .run_write(async |w| claim_task(w, &r.quill, target(&child)).await)
        .await
        .unwrap();
    let change = TaskChanges::builder().goal(TaskGoalChange::Unfiled).build();
    r.state
        .run_write(async |w| change_task(w, &r.quill, target(&child), change).await)
        .await
        .unwrap();
    let grandchild = super::tasks::try_plan(
        &r.state,
        (&r.quill, SPACE),
        child.task_id.expose(),
        "Planned grandchild",
        None,
    )
    .await
    .unwrap();
    let checkpoint = NewCheckpoint::builder()
        .headline(CheckpointHeadline::try_from("Hand off the root".to_owned()).unwrap())
        .body(None)
        .steps(None)
        .build();
    r.state
        .run_write(async |w| add_checkpoint(w, &r.quill, target(&root), checkpoint).await)
        .await
        .unwrap();
    let offer = OfferTask::builder()
        .task_id(root.task_id.clone())
        .to(recipient.person_id())
        .build();
    r.state
        .run_write(async |w| offer_task(w, &r.quill, SPACE, offer).await)
        .await
        .unwrap();
    (root, child, grandchild)
}

#[tokio::test]
async fn not_me_preview_stops_cancellation_at_working_child() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release opens")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
            .await
            .unwrap();
        let (root, child, grandchild) = proposal_cancellation_tree(&r, &goal, &f.person).await;
        let key = &goal.proposed.as_ref().unwrap().request.key;
        let decision = relayed_decision(&r, key).await;
        let preview = super::confirming::confirm_not_me(&r, key, decision).await;
        assert_eq!(
            preview,
            vec![format!(
                "Returns {} to Proposed and cancels 1 planned task.",
                goal.key
            )]
        );
        for (task, state) in [
            (&root, TaskState::Canceled),
            (&child, TaskState::Working),
            (&grandchild, TaskState::Planned),
        ] {
            let read = read_task(&r.state, &r.sam, SPACE, &task.key, None)
                .await
                .unwrap()
                .task;
            assert_eq!(read.state, state);
        }
    })
    .await;
}

#[tokio::test]
async fn owner_versions_do_not_copy_approval_relay_on_change() {
    assert_owner_version("change").await;
}

#[tokio::test]
async fn owner_versions_do_not_copy_approval_relay_on_gates() {
    assert_owner_version("gates").await;
}

#[tokio::test]
async fn owner_versions_do_not_copy_approval_relay_on_reopen() {
    assert_owner_version("reopen").await;
}

async fn assert_owner_version(action: &str) {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        let approved = approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
            .await
            .unwrap();
        assert_eq!(
            approved.terms.made.relayed.as_ref().unwrap().by.name,
            "Juno"
        );
        let changed = owner_version(&r.state, &r.sam, &goal.key, action).await;
        assert_eq!(changed.terms.version, 2);
        assert!(changed.terms.made.relayed.is_none());
        let current = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        assert!(current.terms.made.relayed.is_none());
        let history = get_goal(&r.state, &r.sam, SPACE, &goal.key, Some(1))
            .await
            .unwrap()
            .goal;
        assert_eq!(
            history.terms.made.relayed.as_ref().unwrap().reply,
            "Approved"
        );
    })
    .await;
}

async fn owner_version(state: &LibraryState, owner: &Caller, goal: &str, action: &str) -> Goal {
    let changes = GoalChanges {
        version: 1,
        title: Some("Owner's launch plan".into()),
        ..GoalChanges::default()
    };
    let gates = GoalGateChanges {
        add: Some(NewGoalGate {
            wording: "Ask before spending".into(),
            person: owner.person_id().into(),
        }),
        ..GoalGateChanges::default()
    };
    if action == "reopen" {
        state
            .run_write(async |w| {
                drop_goal(
                    w,
                    owner,
                    SPACE,
                    goal,
                    GoalDrop {
                        reason: "Pause the launch".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
    state
        .run_write(async |w| match action {
            "change" => change_goal(w, owner, SPACE, goal, changes).await,
            "gates" => change_goal_gates(w, owner, SPACE, goal, gates).await,
            _ => reopen_goal(w, owner, SPACE, goal).await,
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn approved_proposal_opens_period_from_active_since_after_refusal_and_decline() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        assert!(
            approve(&r.state, &r.quill, &goal, Some("Approved"), 1)
                .await
                .is_err()
        );
        let decline = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: 1,
            reason: "Not now".into(),
            quote: Some("Not now".into()),
        };
        r.state
            .run_write(async |w| decline_goal(w, &r.juno, at(&goal.key), decline).await)
            .await
            .unwrap();
        let key = &goal.proposed.as_ref().unwrap().request.key;
        super::confirming::confirm_not_me(&r, key, relayed_decision(&r, key).await).await;
        r.clock.advance(2 * 24 * 3600);
        let sam_web = browser(&r.sam);
        let active = approve(&r.state, &sam_web, &goal, None, 2).await.unwrap();
        r.state
            .run_write(async |w| pursue_goal(w, &r.quill, at(&goal.key)).await)
            .await
            .unwrap();
        let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(
            read.next_update_due.unwrap().wire_value(),
            "2026-12-10T23:59:59.999Z"
        );
        assert_eq!(active.state, GoalState::Active);
        assert_eq!(post_on_track_update(&r.state, &r.quill, &goal.key).await, 1);
    })
    .await;
}

async fn post_on_track_update(state: &LibraryState, caller: &Caller, key: &str) -> i64 {
    state
        .run_write(async |w| {
            add_goal_update(
                w,
                caller,
                at(key),
                NewGoalUpdate {
                    headline: Some("Progress update".into()),
                    health: Some(GoalHealthValue::OnTrack),
                    ..NewGoalUpdate::default()
                },
            )
            .await
        })
        .await
        .unwrap()
        .period
}

#[tokio::test]
async fn approval_not_me_from_unhealthy_goal_emits_no_recovery_or_dropped_history() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        for fail_check in [false, true] {
            assert_not_me_no_dropped_history(&r, fail_check).await;
        }
        let events = read_events(&f.database, Position::START, 1_000)
            .await
            .unwrap();
        let to_null_events: Vec<_> = events
            .iter()
            .filter(|e| {
                e.kind == GOAL_HEALTH_CHANGED.name && e.metadata.get("to") == Some(&json!(null))
            })
            .collect();
        assert_eq!(to_null_events.len(), 2);
        assert!(
            to_null_events
                .iter()
                .all(|e| !e.metadata.contains_key("recipients"))
        );
    })
    .await;
}

async fn assert_not_me_no_dropped_history(r: &super::confirming::RelayTeam, fail_check: bool) {
    let goal = propose(&r.state, &r.quill).await;
    approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
        .await
        .unwrap();
    if fail_check {
        r.state
            .run_write(async |w| pursue_goal(w, &r.quill, at(&goal.key)).await)
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.sam, at(&goal.key), "C-1", super::findings::fail())
                    .await
            })
            .await
            .unwrap();
    } else {
        r.clock.advance(24 * 3600 + 1);
        tick(&r.state).await;
    }
    let key = &goal.proposed.as_ref().unwrap().request.key;
    super::confirming::confirm_not_me(r, key, relayed_decision(r, key).await).await;
    let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    assert_eq!(read.state, GoalState::Proposed);
    assert!(read.finished.is_none());
    assert!(read.next_update_due.is_none());
    let decline = GoalDecline {
        from_step_up_page: false,
        request: None,
        version: 2,
        reason: "Later".into(),
        quote: None,
    };
    let sam_web = browser(&r.sam);
    r.state
        .run_write(async |w| decline_goal(w, &sam_web, at(&goal.key), decline).await)
        .await
        .unwrap();
    r.clock.advance(10 * 24 * 3600);
    tick(&r.state).await;
    let after = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    assert!(!after.health.history.is_empty());
    assert!(
        after
            .health
            .history
            .iter()
            .all(|h| h.reason == "Returned to proposed"),
        "{:?}",
        after.health.history
    );
}

#[tokio::test]
async fn reapproval_after_not_me_opens_next_period_without_corrupting_prior_period() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        approve(&r.state, &r.juno, &goal, Some("Approved"), 1)
            .await
            .unwrap();
        let key = &goal.proposed.as_ref().unwrap().request.key;
        super::confirming::confirm_not_me(&r, key, relayed_decision(&r, key).await).await;
        let sam_web = browser(&r.sam);
        approve(&r.state, &sam_web, &goal, None, 2).await.unwrap();
        r.state
            .run_write(async |w| pursue_goal(w, &r.quill, at(&goal.key)).await)
            .await
            .unwrap();
        r.state
            .run_write(async |w| {
                lorebay_core::add_finding(w, &r.sam, at(&goal.key), "C-1", super::findings::fail())
                    .await
            })
            .await
            .unwrap();
        r.clock.advance(10 * 24 * 3600);
        tick(&r.state).await;
        assert_eq!(post_on_track_update(&r.state, &r.quill, &goal.key).await, 3);
        let read = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(read.health.history.len(), 2);
        assert_eq!(read.health.history[0].health, None);
        assert_eq!(read.health.history[0].reason, "Returned to proposed");
        assert_eq!(
            read.health.history[1].health,
            Some(GoalHealthValue::OffTrack)
        );
    })
    .await;
}
