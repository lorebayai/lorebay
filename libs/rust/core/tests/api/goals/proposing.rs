use crate::helpers;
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
        edit: Default::default(),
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

pub(super) fn revision(fields: serde_json::Value) -> lorebay_core::PersonRequestRevision {
    lorebay_core::PersonRequestRevision {
        proposal_id: String::new(),
        changes: None,
        rationale: None,
        goal: Some(serde_json::from_value(fields).unwrap()),
    }
}

#[tokio::test]
async fn revision_refuses_decision_on_earlier_version() {
    databases(async |f| {
        f.space().await;
        let goal = propose(&f.state, &f.agent).await;
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
        let other = f.agent_named(&f.person, "Other agent").await;
        let denied = revise(&f.state, &other, key, json!({"title":"Other scope"}))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), "access.role_not_allowed");
        revise(
            &f.state,
            &f.agent,
            key,
            json!({"outcome":{"parts":[{"quoted":"Ship the agreed release"}]}}),
        )
        .await
        .unwrap();
        assert_eq!(
            approve(&f.state, &f.person, &goal, None, 1)
                .await
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "goal.version_changed"
        );
        let current = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        assert_eq!(
            current.proposed.as_ref().unwrap().expect_full().versions,
            vec![2]
        );
        let old = get_goal(&f.state, &f.person, SPACE, &goal.key, Some(1))
            .await
            .unwrap()
            .goal;
        assert_eq!(
            serde_json::to_value(old).unwrap()["terms"]["outcome"]["parts"][1]["inferred"],
            " for the team"
        );
        let saved = approve(&f.state, &f.person, &current, None, 2)
            .await
            .unwrap();
        assert_eq!(saved.terms.version, 1);
        assert_eq!(saved.terms.checks[0].id, goal.terms.checks[0].id);
    })
    .await;
}

#[tokio::test]
async fn owner_edits_then_approves() {
    databases(async |f| {
        f.space().await;
        let goal = propose(&f.state, &f.agent).await;
        let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
        let target_edit: lorebay_core::GoalEditReviewInput = serde_json::from_value(json!({"request":key,"version":1,"checks":[{"check":"C-1","evidence_needed":"Attach benchmark","kind":"target","target":{"name":"Latency","unit":"ms","direction":"at_most","baseline":200,"target":100}}]})).unwrap();
        let review = lorebay_core::review_goal_edits(&f.state, &f.person, SPACE, &goal.key, target_edit).await.unwrap();
        assert!(review.edit_hash.is_some());
        assert!(review.terms.is_some());
        for expected in ["C-1 evidence: Attach benchmark", "C-1 kind: target", "C-1 target: Latency: 200 → 100 ms (at_most)"] {
            assert!(review.difference.iter().any(|l| l == expected), "missing {expected}: {:?}", review.difference);
        }
        let judgment_edit: lorebay_core::GoalEditReviewInput = serde_json::from_value(json!({"request":key,"version":1,"checks":[{"check":"C-1","kind":"judgment","decider":f.person.person_id()}]})).unwrap();
        let review = lorebay_core::review_goal_edits(&f.state, &f.person, SPACE, &goal.key, judgment_edit).await.unwrap();
        assert!(review.edit_hash.is_some());
        assert!(review.difference.iter().any(|l| l == "C-1 kind: judgment"), "{:?}", review.difference);
        assert!(review.difference.iter().any(|l| l.starts_with("C-1 decider:") && l.contains(f.person.person_id())), "{:?}", review.difference);
        let budgeted_input: ProposedGoal = serde_json::from_value(json!({"title":"Budgeted plan","outcome":{"parts":[{"quoted":"Ship the release"}]},"checks":[{"wording":{"parts":[{"inferred":"The release is usable"}]}}],"due":"2099-12-31","budget":{"amount":400,"unit":"USD","words":{"parts":[{"quoted":"400 USD initial"}]}}})).unwrap();
        let budgeted = f
            .state
            .run_write(async |w| propose_goal(w, &f.agent, SPACE, budgeted_input).await)
            .await
            .unwrap();
        let budgeted_key = &budgeted.proposed.as_ref().unwrap().expect_full().request.key;
        let unedited_budget: lorebay_core::GoalEditReviewInput = serde_json::from_value(json!({"request":budgeted_key,"version":1})).unwrap();
        let unedited = lorebay_core::review_goal_edits(&f.state, &f.person, SPACE, &budgeted.key, unedited_budget).await.unwrap();
        assert!(unedited.edit_hash.is_none());
        assert!(unedited.difference.iter().any(|l| l == "Budget words: 400 USD initial"), "{:?}", unedited.difference);
        let budget_words_edit: lorebay_core::GoalEditReviewInput = serde_json::from_value(json!({"request":budgeted_key,"version":1,"budget":{"amount":400,"unit":"USD","words":"400 USD for infra"}})).unwrap();
        let edited = lorebay_core::review_goal_edits(&f.state, &f.person, SPACE, &budgeted.key, budget_words_edit).await.unwrap();
        assert!(edited.edit_hash.is_some());
        assert!(edited.difference.iter().any(|l| l == "Budget: 400 USD"), "{:?}", edited.difference);
        assert!(edited.difference.iter().any(|l| l == "Budget words: 400 USD for infra"), "{:?}", edited.difference);
        assert_ne!(edited.difference, unedited.difference);
        let mut approval: GoalApproval = serde_json::from_value(json!({"request":key,"version":1,"due":"2099-12-30"})).unwrap();
        let saved = f.state.run_write(async |w| lorebay_core::approve_goal(w, &f.person, at(&goal.key), approval.clone()).await).await.unwrap();
        let lorebay_core::ConfirmGoalOutcome::Done(saved) = saved else { panic!("unexpected wait") };
        assert_eq!(saved.terms.deadline.as_deref(), Some("2099-12-30"));
        assert!(saved.terms.made.edited.as_ref().unwrap().contains("before approving"));
        assert_eq!(read_person_request(&f.state, &f.person, SPACE, key).await.unwrap().details.resolution.unwrap().edited, Some(true));
        assert!(matches!(f.state.run_write(async |w| lorebay_core::approve_goal(w, &f.person, at(&goal.key), approval.clone()).await).await.unwrap(), lorebay_core::ConfirmGoalOutcome::Done(_)));
        approval.edit.due = Some("2099-12-29".into());
        for edit in [approval.edit.clone(), Default::default()] {
            approval.edit = edit;
            let refused = f.state.run_write(async |w| lorebay_core::approve_goal(w, &f.person, at(&goal.key), approval.clone()).await).await.unwrap_err();
            assert_eq!(refused.problem().unwrap().code.code, "request.already_decided");
        }
    }).await;
}

#[tokio::test]
async fn revision_after_returned_approval_keeps_approved_terms_history() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (false, false),
        )
        .await;
        let goal = propose(&r.state, &r.quill).await;
        let key = restore_revised_proposal(f, &r, &goal).await;
        let decision = relayed_decision(&r, &key).await;
        super::confirming::confirm_not_me(&r, &key, decision).await;
        let old = get_goal(&r.state, &r.sam, SPACE, &goal.key, Some(1))
            .await
            .unwrap()
            .goal;
        assert_eq!(old.title, goal.title);
        revise(
            &r.state,
            &r.quill,
            &key,
            json!({"outcome":{"parts":[{"quoted":"Ship the agreed release"}]}}),
        )
        .await
        .unwrap();
        let current = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
            .await
            .unwrap()
            .goal;
        let browser = Caller {
            channel: Some(lorebay_core::ActorChannel::Web),
            ..r.sam.clone()
        };
        let saved = approve(&r.state, &browser, &current, None, 4)
            .await
            .unwrap();
        assert_eq!(saved.terms.version, 2);
        let old = get_goal(&r.state, &r.sam, SPACE, &goal.key, Some(1))
            .await
            .unwrap()
            .goal;
        assert_eq!(
            serde_json::to_value(old).unwrap()["terms"]["outcome"]["parts"][1]["inferred"],
            " for the team"
        );
    })
    .await;
}

async fn restore_revised_proposal(
    f: &Fixture,
    r: &super::confirming::RelayTeam,
    goal: &Goal,
) -> String {
    let key = &goal.proposed.as_ref().unwrap().expect_full().request.key;
    revise(&r.state, &r.quill, key, json!({"title":"Partner launch"}))
        .await
        .unwrap();
    helpers::archive_space_confirmed(&r.state, &f.person, SPACE)
        .await
        .unwrap();
    lorebay_core::restore_space(&r.state, &f.person, SPACE)
        .await
        .unwrap();
    for agent in [&r.quill, &r.juno] {
        f.join_agent(agent, SPACE).await;
    }
    let mut restored = get_goal(&r.state, &r.sam, SPACE, &goal.key, None)
        .await
        .unwrap()
        .goal;
    restored.proposed = None;
    approve(&r.state, &r.juno, &restored, Some("Approved"), 2)
        .await
        .unwrap();
    let requests = lorebay_core::list_person_requests(
        &r.state,
        &r.sam,
        SPACE,
        page(),
        lorebay_core::PersonRequestFilters::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    requests
        .items
        .iter()
        .find(|row| row.status == lorebay_core::PersonRequestStatus::Resolved)
        .unwrap()
        .key
        .as_deref()
        .unwrap()
        .to_owned()
}

pub(super) async fn revise(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    fields: serde_json::Value,
) -> Result<lorebay_core::RevisedPersonRequest, lorebay_core::PersonRequestError> {
    state
        .run_write(async |w| {
            lorebay_core::revise_person_request(w, caller, SPACE, key, revision(fields)).await
        })
        .await
}
