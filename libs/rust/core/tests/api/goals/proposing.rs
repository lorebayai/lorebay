use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AgentVendorMark, Caller, CallerResolver, Goal, GoalApproval, GoalDecline,
    GoalError, GoalOutlineInput, GoalState, LibraryState, ProposedGoal, RequestRead, TaskFlagKind,
    TaskState, approve_goal, decline_goal, deliver_ordinary_arrivals, get_goal, get_goal_outline,
    list_arrivals, propose_goal, pursue_goal, read_agent_waiting, read_person_request, read_task,
};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use super::confirming::RelayTeam;
use super::pursuit::at;
use super::{databases, member};
use crate::catch_up::shared_channel_state;
use crate::helpers::{Fixture, Gates, PERSON_ID, RefuseRead, SPACE, page, title};
use crate::request_reads::RequestReadExt;

/// Marks every agent with a tool named as the fixture's agent is.
struct ToolNamedAsAgent;

impl CallerResolver for ToolNamedAsAgent {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn agent_vendor_marks_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        agents: &'a [Uuid],
        _: DateTime<Utc>,
    ) -> BoxFuture<'a, anyhow::Result<HashMap<Uuid, AgentVendorMark>>> {
        let mark = AgentVendorMark::builder()
            .vendor_name("research")
            .vendor_code(None)
            .strength(None)
            .sponsor_id(PERSON_ID.parse::<Uuid>().unwrap())
            .build();
        Box::pin(async move { Ok(agents.iter().map(|&id| (id, mark.clone())).collect()) })
    }
}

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
        request: goal
            .proposed
            .as_ref()
            .map(|p| p.expect_full().request.id.to_string()),
        version,
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| {
            match approve_goal(w, caller, at(&goal.id.to_string()), input).await? {
                lorebay_core::ConfirmGoalOutcome::Done(goal) => Ok(*goal),
                lorebay_core::ConfirmGoalOutcome::Waiting(_) => Err(GoalError::NotFound),
            }
        })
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
        assert_shared_proposal(f, &goal).await;
        let proposed = goal.proposed.as_ref().unwrap().expect_full();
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
            version: Some(1),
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
async fn proposed_goal_outline_hides_refused_requests() {
    databases(async |f| {
        f.space().await;
        let goal = propose(&f.state, &f.agent).await;
        let direct = get_goal_outline(
            &f.state,
            &f.agent,
            at(&goal.key),
            GoalOutlineInput::builder().build(),
        )
        .await
        .unwrap();
        let direct = direct.header.unwrap().goal.goal.proposed.unwrap();
        assert_eq!(
            direct.expect_full().request.id,
            goal.proposed.as_ref().unwrap().expect_full().request.id
        );
        let denied = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_request",
                space_id: None,
            })),
            ..Gates::default()
        });
        let hidden = get_goal_outline(
            &denied,
            &f.agent,
            at(&goal.key),
            GoalOutlineInput::builder().build(),
        )
        .await
        .unwrap()
        .header
        .unwrap();
        assert!(hidden.goal.goal.proposed.is_none());
        assert!(hidden.goal.goal.waiting.is_empty());
        assert!(hidden.requests.is_empty());
        let shared = shared_channel_state(f);
        let notice = get_goal_outline(
            &shared,
            &f.agent,
            at(&goal.key),
            GoalOutlineInput::builder().build(),
        )
        .await
        .unwrap()
        .header
        .unwrap();
        assert!(matches!(
            notice.goal.goal.proposed,
            Some(RequestRead::Waiting { .. })
        ));
    })
    .await;
}

#[tokio::test]
async fn waiting_line_says_who_decides_proposed_goal() {
    databases(async |f| {
        f.space().await;
        let listener = f.agent_named(&f.person, "Listener").await;
        let goal = propose(&f.state, &f.agent).await;
        let waiting = read_agent_waiting(&f.state, &listener, false)
            .await
            .unwrap();
        let line = format!(
            "{} decides the proposed goal G-1 Launch plan · asked by research",
            goal.owner.name
        );
        assert!(waiting.text.contains(&line), "{}", waiting.text);
    })
    .await;
}

#[tokio::test]
async fn proposal_credit_names_agent_once_when_its_tool_has_its_name() {
    databases(async |f| {
        f.space().await;
        let state = f.state_with(Gates {
            caller: Some(Arc::new(ToolNamedAsAgent)),
            ..Gates::default()
        });
        let goal = propose(&state, &f.agent).await;
        assert!(
            goal.health.reason.ends_with("'s research"),
            "{}",
            goal.health.reason
        );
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
async fn decline_goal_declines_proposal_when_owner_gives_no_reason() {
    databases(async |f| {
        f.space().await;
        deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap();
        let goal = propose(&f.state, &f.agent).await;
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
        let read = read_person_request(&f.state, &f.person, SPACE, key)
            .await
            .unwrap();
        let read = serde_json::to_value(read).unwrap();
        assert_eq!(read["decisions"][1]["required_parts"], json!([]));
        let input: GoalDecline = serde_json::from_value(json!({"version": 1})).unwrap();
        let declined = f
            .state
            .run_write(async |w| decline_goal(w, &f.person, at(&goal.key), input).await)
            .await
            .unwrap();
        assert_eq!(declined.state, GoalState::Declined);
        let arrivals = deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap();
        let told = format!("declined {}.", goal.key);
        assert!(arrivals.items.iter().any(|arrival| {
            arrival.kind == "answer" && arrival.words.as_deref().is_some_and(|w| w.contains(&told))
        }));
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
            version: Some(1),
            reason: "Not now".into(),
            quote: Some("Not now".into()),
        };
        let declined = r
            .state
            .run_write(async |w| decline_goal(w, &r.juno, at(&goal.key), input).await)
            .await
            .unwrap();
        assert_eq!(declined.health.reason, "Declined");
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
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
        assert_eq!(read.goal.proposed.unwrap().expect_full().version, 2);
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
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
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
        assert_eq!(
            read.health.history.last().map(|p| p.reason.as_str()),
            Some("Returned to proposed")
        );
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
        assert_returned_history(&r, &read).await;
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
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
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

pub(super) async fn relayed_decision(r: &super::confirming::RelayTeam, key: &str) -> uuid::Uuid {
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
        version: Some(1),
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
        .iter()
        .map(RequestReadExt::expect_full)
        .find(|waiting| waiting.kind == "achievement")
        .unwrap()
        .request
        .key
        .clone()
}

async fn assert_shared_proposal(f: &Fixture, goal: &Goal) {
    let state = shared_channel_state(f);
    let read = get_goal(&state, &f.agent, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    let proposed = serde_json::to_value(&read.proposed).unwrap();
    assert_eq!(proposed.as_object().unwrap().len(), 2);
    assert_eq!(serde_json::to_value(&read.waiting[0]).unwrap(), proposed);
    assert_eq!(read.health.reason, proposed["say"].as_str().unwrap());
    let page = lorebay_core::list_goals(
        &state,
        &f.agent,
        SPACE,
        lorebay_core::GoalQuery {
            view: Some("waiting".into()),
            ..Default::default()
        },
        page(),
    )
    .await
    .unwrap();
    assert_eq!(page.items[0].health.reason, read.health.reason);
}

async fn assert_returned_history(r: &RelayTeam, goal: &Goal) {
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        ..r.sam.clone()
    };
    let before = lorebay_core::get_goal_history(
        &r.state,
        &r.sam,
        at(&goal.key),
        lorebay_core::GoalHistoryInput::default(),
    )
    .await
    .unwrap();
    assert!(
        before.items[0]
            .events
            .iter()
            .any(|e| e.kind == "returned_to_proposed")
    );
    approve(
        &r.state,
        &owner,
        goal,
        None,
        goal.proposed.as_ref().unwrap().expect_full().version,
    )
    .await
    .unwrap();
    let after = lorebay_core::get_goal_history(
        &r.state,
        &r.sam,
        at(&goal.key),
        lorebay_core::GoalHistoryInput::default(),
    )
    .await
    .unwrap();
    assert_eq!(after.items[0].heading.number, 2);
    assert!(
        after.items[0]
            .events
            .iter()
            .any(|e| e.kind == "approved_again")
    );
}
