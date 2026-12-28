use std::fmt::Debug;
use std::sync::Arc;

use crate::request_reads::RequestReadExt;
use lorebay_core::{
    AcceptTaskInput, ActorChannel, Caller, ConfirmGoalOutcome, DecisionPages, DisplayNameChange,
    GoalApproval, GoalConfirm, GoalDecline, GoalError, GoalNotYetAnswer, GoalVerdict,
    KnowledgeChanges, KnowledgeTarget, LibraryState, NewFinding, NewGoal, NewGoalCheck,
    NewKnowledgeEntry, NotMeKnowledgeInput, NotMeRequestInput, PersonRequest, PersonRequestContent,
    PersonRequestError, PersonRequestRejection, PersonRequestSource, PersonRequestTarget,
    ProposedGoal, PursuitTarget, RelaySignIn, RelayVendor, RequestAnswer, RequestApproval,
    RequestDecline, ReturnTaskInput, SpaceRole, StepUpWait, TaskEnding, TaskError, TaskFinishInput,
    TaskReason, TaskResultDraft, TaskResultInput, TaskTarget, VersionedKnowledgeTarget,
    accept_task, add_finding, answer_request, approve_goal, approve_person_request,
    approve_request, change_knowledge_entry, confirm_goal, create_knowledge_entry, decline_goal,
    decline_request, dismiss_person_request, finish_task, get_goal, not_me_knowledge,
    not_me_request, not_yet_goal, propose_goal, read_person_request, reject_person_request,
    return_task, set_goal, submit_person_request, withdraw_person_request,
};
use lorebay_messages::Message;
use serde_json::json;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, change_space_member_role, new_task, with_postgres,
    with_sqlite,
};
use super::{questions, writes};

const QUOTE: &str = "Please decide this for me.";

struct Agents {
    state: LibraryState,
    person: Caller,
    same: Caller,
    other: Caller,
    cli: Caller,
    token: Caller,
}

fn relay_sign_in(resolver: &TestCallerResolver, tool: &str) -> String {
    let id = Uuid::now_v7().to_string();
    let vendor = RelayVendor {
        code: None,
        name: tool.into(),
        strength: "self_described".into(),
    };
    let sign_in = RelaySignIn {
        posts: false,
        unattended: false,
        tool_name: tool.into(),
        tool_version: None,
        vendor,
    };
    resolver.set_relay_sign_in(&id, sign_in);
    id
}

async fn setup_agents(fixture: &Fixture, pages: DecisionPages) -> Agents {
    fixture.space().await;
    let resolver = Arc::new(TestCallerResolver::default());
    let (s1, s2) = (
        relay_sign_in(&resolver, "Juno"),
        relay_sign_in(&resolver, "Moss"),
    );
    let gates = Gates {
        caller: Some(resolver),
        decision_pages: pages,
        ..Gates::default()
    };
    let state = fixture.state_with(gates);
    let same = as_mcp(&fixture.agent, s1);
    let other = as_mcp(&fixture.agent_named(&fixture.person, "Moss").await, s2);
    let cli = with_channel(&fixture.person, ActorChannel::Cli);
    let token = with_channel(&fixture.person, ActorChannel::WebApi);
    Agents {
        state,
        person: fixture.person.clone(),
        same,
        other,
        cli,
        token,
    }
}

fn as_mcp(caller: &Caller, sign_in: String) -> Caller {
    Caller {
        agent_sign_in_id: Some(sign_in),
        channel: Some(ActorChannel::Mcp),
        ..caller.clone()
    }
}

fn with_channel(caller: &Caller, channel: ActorChannel) -> Caller {
    Caller {
        channel: Some(channel),
        ..caller.clone()
    }
}

async fn expected_sentence(a: &Agents, key: &str) -> String {
    let req = read_person_request(&a.state, &a.person, SPACE, key)
        .await
        .unwrap();
    let name = req.details.waits_on.as_ref().unwrap().name.as_str();
    let base = a.state.settings().web_base.trim_end_matches('/');
    format!(
        "{name} took this answer back. Only {name} can decide it now, \
         in the browser at {base}/team/team/requests/{key}. \
         Give {name} the link; a yes in chat doesn't count."
    )
}

fn assert_refused(code: &str, detail: &str, expected: &str) {
    assert_eq!(code, "request.relay_not_allowed");
    assert_eq!(detail, expected);
}

fn assert_wait(wait: &StepUpWait, key: &str, expected: &str) {
    let dest = wait.destination.as_deref().unwrap();
    assert!(dest.ends_with(&format!("/requests/{key}")), "{dest}");
    assert_eq!(wait.detail.english(), expected);
}

fn assert_needs_click<T: Debug, E: Debug>(
    res: Result<T, E>,
    extract: impl FnOnce(&E) -> Option<&StepUpWait>,
    key: &str,
    expected: &str,
) {
    let wait = res.as_ref().err().and_then(extract);
    assert!(wait.is_some(), "expected NeedsClick, got {res:?}");
    assert_wait(wait.unwrap(), key, expected);
}

fn pr_wait(err: &PersonRequestError) -> Option<&StepUpWait> {
    match err {
        PersonRequestError::NeedsClick(wait) => Some(wait),
        _ => None,
    }
}

fn task_wait(err: &TaskError) -> Option<&StepUpWait> {
    match err {
        TaskError::NeedsClick(wait) => Some(wait),
        _ => None,
    }
}

fn goal_wait(err: &GoalError) -> Option<&StepUpWait> {
    match err {
        GoalError::NeedsClick(wait) => Some(wait),
        _ => None,
    }
}

async fn void_plain(a: &Agents, req_id: &str) {
    let req = read_person_request(&a.state, &a.person, SPACE, req_id)
        .await
        .unwrap();
    let decision = req.details.resolution.unwrap().not_me.unwrap().decision;
    let input = NotMeRequestInput {
        decision,
        quote: None,
        hold: None,
        undo: None,
        confirm: None,
        preview: None,
    };
    let web = with_channel(&a.person, ActorChannel::Web);
    let target = PersonRequestTarget::Id(req_id);
    let res = a
        .state
        .run_write(async |w| not_me_request(w, &web, target, input.clone()).await)
        .await;
    if let Err(PersonRequestError::ConfirmRequired { preview, .. }) = res {
        let lines = preview.iter().map(Message::english).collect();
        let confirmed = NotMeRequestInput {
            confirm: Some(true),
            preview: Some(lines),
            ..input
        };
        a.state
            .run_write(async |w| not_me_request(w, &web, target, confirmed).await)
            .await
            .unwrap();
    } else {
        assert!(res.is_ok(), "unexpected not_me error: {res:?}");
    }
}

fn ans(quote: Option<&str>) -> RequestAnswer {
    RequestAnswer {
        text: Some("Yes".into()),
        quote: quote.map(str::to_owned),
        ..RequestAnswer::default()
    }
}

async fn check_question(f: &Fixture, a: &Agents) {
    let body = json!({"question":"Which?","options":[{"label":"Yes"},{"label":"No"}]});
    let asked = questions::question(f, &a.same, &a.person, body)
        .await
        .unwrap();
    let (id, key) = (asked.request.details.id, asked.request.details.key.unwrap());
    a.state
        .run_write(async |w| answer_request(w, &a.same, SPACE, &id, ans(Some(QUOTE))).await)
        .await
        .unwrap();
    void_plain(a, &id).await;
    let exp = expected_sentence(a, &key).await;
    for agent in [&a.same, &a.other] {
        let e = a
            .state
            .run_write(async |w| answer_request(w, agent, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap_err();
        assert_refused(e.code(), &e.to_string(), &exp);
    }
    for caller in [&a.cli, &a.token] {
        let res = a
            .state
            .run_write(async |w| answer_request(w, caller, SPACE, &id, ans(None)).await)
            .await;
        assert_needs_click(res, pr_wait, &key, &exp);
    }
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| answer_request(w, &web, SPACE, &id, ans(None)).await)
        .await
        .unwrap();
}

async fn check_withdraw(f: &Fixture, a: &Agents) {
    let body = json!({"question":"Drop?","options":[{"label":"A"},{"label":"B"}]});
    let q2 = questions::question(f, &a.same, &a.person, body)
        .await
        .unwrap();
    let id2 = q2.request.details.id;
    a.state
        .run_write(async |w| answer_request(w, &a.same, SPACE, &id2, ans(Some(QUOTE))).await)
        .await
        .unwrap();
    void_plain(a, &id2).await;
    let target = PersonRequestTarget::Id(&id2);
    a.state
        .run_write(async |w| withdraw_person_request(w, &a.same, target, None).await)
        .await
        .unwrap();
}

async fn check_approval(f: &Fixture, a: &Agents) {
    let app = questions::approval(f, &a.same, &a.person, None)
        .await
        .unwrap();
    let (aid, akey) = (app.request.details.id, app.request.details.key.unwrap());
    let dec = |q: Option<&str>| RequestDecline {
        reason: Some("No".into()),
        quote: q.map(str::to_owned),
        ..RequestDecline::default()
    };
    let ap = |q: Option<&str>| RequestApproval {
        version: None,
        quote: q.map(str::to_owned),
    };
    a.state
        .run_write(async |w| decline_request(w, &a.same, SPACE, &aid, dec(Some(QUOTE))).await)
        .await
        .unwrap();
    void_plain(a, &aid).await;
    let exp = expected_sentence(a, &akey).await;
    let e = a
        .state
        .run_write(async |w| decline_request(w, &a.other, SPACE, &aid, dec(Some(QUOTE))).await)
        .await
        .unwrap_err();
    assert_refused(e.code(), &e.to_string(), &exp);
    let e = a
        .state
        .run_write(async |w| approve_request(w, &a.same, SPACE, &aid, ap(Some(QUOTE))).await)
        .await
        .unwrap_err();
    assert_refused(e.code(), &e.to_string(), &exp);
    let res = a
        .state
        .run_write(async |w| approve_request(w, &a.cli, SPACE, &aid, ap(None)).await)
        .await;
    assert_needs_click(res, pr_wait, &akey, &exp);
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| approve_request(w, &web, SPACE, &aid, ap(None)).await)
        .await
        .unwrap();
}

async fn check_verdict(f: &Fixture, a: &Agents) {
    let bob = writes::person(f, "bob").await.unwrap();
    writes::member(f, "bob", SpaceRole::Owner).await.unwrap();
    let bob_agent = f.agent_named(&bob, "Bob worker").await;
    let tid = new_task(&a.state, &bob_agent, "Review me")
        .await
        .task_id
        .expose()
        .to_owned();
    let draft = TaskResultDraft::builder()
        .headline(Some("Done".into()))
        .build();
    let finish = TaskFinishInput::builder()
        .result(TaskResultInput::try_new(draft).unwrap())
        .review(true)
        .ending(TaskEnding::Done)
        .build();
    let target = TaskTarget {
        path_space: None,
        task_id: &tid,
    };
    let done = a
        .state
        .run_write(async |w| finish_task(w, &bob_agent, target, finish).await)
        .await
        .unwrap();
    let review = done
        .read
        .task
        .review_request
        .as_ref()
        .unwrap()
        .expect_full();
    assert_verdict_click_only(a, &tid, &review.id, &review.key).await;
}

async fn assert_verdict_click_only(a: &Agents, tid: &str, rid: &str, rkey: &str) {
    let target = TaskTarget {
        path_space: None,
        task_id: tid,
    };
    let ret = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Fix it.".to_owned()).unwrap())
        .quote(Some(QUOTE.into()))
        .build();
    let acc = |q: Option<&str>| {
        AcceptTaskInput::builder()
            .version(1)
            .quote(q.map(str::to_owned))
            .build()
    };
    a.state
        .run_write(async |w| return_task(w, &a.other, target, ret).await)
        .await
        .unwrap();
    void_plain(a, rid).await;
    let exp = expected_sentence(a, rkey).await;
    for agent in [&a.other, &a.same] {
        let e = a
            .state
            .run_write(async |w| accept_task(w, agent, target, acc(Some(QUOTE))).await)
            .await
            .unwrap_err();
        assert_refused(e.code(), &e.to_string(), &exp);
    }
    for caller in [&a.cli, &a.token] {
        let res = a
            .state
            .run_write(async |w| accept_task(w, caller, target, acc(None)).await)
            .await;
        assert_needs_click(res, task_wait, rkey, &exp);
    }
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| accept_task(w, &web, target, acc(None)).await)
        .await
        .unwrap();
}

async fn submit_change(
    a: &Agents,
    version: i64,
    summary: &str,
) -> (String, String, String, String) {
    let t = KnowledgeTarget::from_reference("notes/k1".to_owned()).unwrap();
    let ch = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some(summary.into()),
        None,
        None,
    )
    .unwrap();
    let content = PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(t, version).unwrap(),
        changes: ch,
        rationale: Some("Update.".into()),
    };
    let source = PersonRequestSource::Space(SPACE);
    let sub = a
        .state
        .run_write(async |w| submit_person_request(w, &a.same, source, content).await)
        .await
        .unwrap();
    let p = &sub.person_request.details.proposals[0];
    (
        sub.person_request.details.id.clone(),
        sub.person_request.details.key.clone().unwrap(),
        p.id.clone(),
        p.hash.clone(),
    )
}

fn rej(hash: &str, quote: Option<&str>) -> PersonRequestRejection {
    let mut r = PersonRequestRejection::new(hash.into(), None, None, None).unwrap();
    r.quote = quote.map(str::to_owned);
    r
}

async fn seed_entry(a: &Agents) {
    let entry =
        NewKnowledgeEntry::new("notes/k1".into(), Some("K1".into()), "S".into(), "B".into())
            .unwrap();
    a.state
        .run_write(async |w| create_knowledge_entry(w, &a.person, SPACE, entry).await)
        .await
        .unwrap();
}

async fn check_knowledge(a: &Agents) {
    seed_entry(a).await;
    let (rid, rkey, pid, hash) = submit_change(a, 1, "S2").await;
    a.state
        .run_write(async |w| {
            reject_person_request(w, &a.same, SPACE, &pid, rej(&hash, Some(QUOTE))).await
        })
        .await
        .unwrap();
    void_plain(a, &rid).await;
    let exp = expected_sentence(a, &rkey).await;
    let e = a
        .state
        .run_write(async |w| {
            reject_person_request(w, &a.other, SPACE, &pid, rej(&hash, Some(QUOTE))).await
        })
        .await
        .unwrap_err();
    assert_refused(e.code(), &e.to_string(), &exp);
    let res = a
        .state
        .run_write(async |w| {
            approve_person_request(w, &a.cli, SPACE, &pid, (hash.clone(), None)).await
        })
        .await;
    assert_needs_click(res, pr_wait, &rkey, &exp);
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| approve_person_request(w, &web, SPACE, &pid, (hash, None)).await)
        .await
        .unwrap();
}

async fn check_knowledge_approval_void(a: &Agents) {
    seed_entry(a).await;
    let (_, rkey, pid, hash) = submit_change(a, 1, "S3").await;
    a.state
        .run_write(async |w| {
            approve_person_request(w, &a.other, SPACE, &pid, (hash.clone(), Some(QUOTE.into())))
                .await
        })
        .await
        .unwrap();
    let t = KnowledgeTarget::from_reference("notes/k1".to_owned()).unwrap();
    let web = with_channel(&a.person, ActorChannel::Web);
    let input = NotMeKnowledgeInput::builder()
        .version(2)
        .confirm(true)
        .build();
    a.state
        .run_write(async |w| not_me_knowledge(w, &web, SPACE, t, input).await)
        .await
        .unwrap();
    let exp = expected_sentence(a, &rkey).await;
    let e = a
        .state
        .run_write(async |w| {
            approve_person_request(w, &a.other, SPACE, &pid, (hash.clone(), Some(QUOTE.into())))
                .await
        })
        .await
        .unwrap_err();
    assert_refused(e.code(), &e.to_string(), &exp);
    let res = a
        .state
        .run_write(async |w| {
            reject_person_request(w, &a.token, SPACE, &pid, rej(&hash, None)).await
        })
        .await;
    assert_needs_click(res, pr_wait, &rkey, &exp);
    a.state
        .run_write(async |w| reject_person_request(w, &web, SPACE, &pid, rej(&hash, None)).await)
        .await
        .unwrap();
}

async fn open_reopened_reversal(a: &Agents) -> (String, String) {
    seed_entry(a).await;
    let (_, _, pid, hash) = submit_change(a, 1, "S4").await;
    a.state
        .run_write(async |w| {
            approve_person_request(w, &a.other, SPACE, &pid, (hash, Some(QUOTE.into()))).await
        })
        .await
        .unwrap();
    let t = KnowledgeTarget::from_reference("notes/k1".to_owned()).unwrap();
    let vt = VersionedKnowledgeTarget::new(t.clone(), 2).unwrap();
    let ch = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Later content.".into()),
        None,
    )
    .unwrap();
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| change_knowledge_entry(w, &web, SPACE, vt, ch).await)
        .await
        .unwrap();
    let rev = a
        .state
        .run_write(async |w| {
            let input = NotMeKnowledgeInput::builder()
                .version(2)
                .confirm(true)
                .build();
            not_me_knowledge(w, &web, SPACE, t.clone(), input).await
        })
        .await
        .unwrap();
    let (rkey, rp) = (
        rev.request.details.key.unwrap(),
        rev.request.details.proposals[0].clone(),
    );
    a.state
        .run_write(async |w| {
            approve_person_request(w, &a.other, SPACE, &rp.id, (rp.hash, Some(QUOTE.into()))).await
        })
        .await
        .unwrap();
    let input = NotMeKnowledgeInput::builder()
        .version(4)
        .confirm(true)
        .build();
    a.state
        .run_write(async |w| not_me_knowledge(w, &web, SPACE, t, input).await)
        .await
        .unwrap();
    (rkey, rp.id)
}

async fn check_knowledge_dismiss(a: &Agents) {
    let (rkey, rpid) = open_reopened_reversal(a).await;
    let exp = expected_sentence(a, &rkey).await;
    for caller in [&a.cli, &a.token] {
        let res = a
            .state
            .run_write(async |w| dismiss_person_request(w, caller, SPACE, &rpid).await)
            .await;
        assert_needs_click(res, pr_wait, &rkey, &exp);
    }
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| dismiss_person_request(w, &web, SPACE, &rpid).await)
        .await
        .unwrap();
}

async fn check_goal_proposal(a: &Agents) {
    let raw = json!({"title":"Launch","outcome":{"parts":[{"quoted":"Ship"}]},"checks":[{"wording":{"parts":[{"inferred":"Works"}]}}],"due":"2099-12-31"});
    let proposed: ProposedGoal = serde_json::from_value(raw).unwrap();
    let goal = a
        .state
        .run_write(async |w| propose_goal(w, &a.same, SPACE, proposed).await)
        .await
        .unwrap();
    let pr = goal.proposed.unwrap().request;
    let (pr_id, gid) = (pr.id.to_string(), goal.id.to_string());
    let pt = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &gid,
    };
    let dec = GoalDecline {
        from_step_up_page: false,
        request: Some(pr_id.clone()),
        version: 1,
        reason: "Not yet".into(),
        quote: Some(QUOTE.into()),
    };
    let app = |q: Option<&str>| GoalApproval {
        from_step_up_page: false,
        request: Some(pr_id.clone()),
        version: 2,
        quote: q.map(str::to_owned),
    };
    a.state
        .run_write(async |w| decline_goal(w, &a.other, pt, dec).await)
        .await
        .unwrap();
    void_plain(a, &pr_id).await;
    let exp = expected_sentence(a, &pr.key).await;
    let e = a
        .state
        .run_write(async |w| approve_goal(w, &a.other, pt, app(Some(QUOTE))).await)
        .await
        .unwrap_err();
    assert_refused(e.problem().unwrap().code.code, &e.to_string(), &exp);
    let res = a
        .state
        .run_write(async |w| approve_goal(w, &a.cli, pt, app(None)).await)
        .await;
    assert_needs_click(res, goal_wait, &pr.key, &exp);
    let web = with_channel(&a.person, ActorChannel::Web);
    a.state
        .run_write(async |w| approve_goal(w, &web, pt, app(None)).await)
        .await
        .unwrap();
}

async fn check_goal_confirm(a: &Agents) {
    let check = NewGoalCheck {
        wording: Some("Check".into()),
        evidence_needed: None,
        kind: None,
        target: None,
        decider: None,
    };
    let terms = NewGoal {
        title: "Hit target".into(),
        outcome: "Done".into(),
        constraints: None,
        checks: vec![check],
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: vec![],
    };
    let g2 = a
        .state
        .run_write(async |w| set_goal(w, &a.person, SPACE, terms).await)
        .await
        .unwrap();
    let gid = g2.id.to_string();
    let pt = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &gid,
    };
    let finding = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some("https://example.test/proof".into()),
        wording_version: Some(1),
        ..NewFinding::default()
    };
    a.state
        .run_write(async |w| add_finding(w, &a.person, pt, "C-1", finding).await)
        .await
        .unwrap();
    let ar = get_goal(&a.state, &a.person, SPACE, &gid, None)
        .await
        .unwrap()
        .goal
        .waiting[0]
        .request
        .clone();
    assert_goal_confirm_click_only(a, &gid, &ar.id.to_string(), &ar.key).await;
}

async fn assert_goal_confirm_click_only(a: &Agents, gid: &str, ar_id: &str, ar_key: &str) {
    let pt = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: gid,
    };
    let ny = |q: Option<&str>| GoalNotYetAnswer {
        from_step_up_page: false,
        request: Some(ar_id.to_owned()),
        reason: "Still checking".into(),
        quote: q.map(str::to_owned),
    };
    a.state
        .run_write(async |w| not_yet_goal(w, &a.same, pt, ny(Some(QUOTE))).await)
        .await
        .unwrap();
    void_plain(a, ar_id).await;
    let exp = expected_sentence(a, ar_key).await;
    let cf = |q: Option<&str>, revision: Option<i64>, confirm: bool| GoalConfirm {
        request: Some(ar_id.to_owned()),
        revision,
        confirm,
        passes: vec![],
        quote: q.map(str::to_owned),
    };
    for agent in [&a.same, &a.other] {
        let e = a
            .state
            .run_write(async |w| confirm_goal(w, agent, pt, cf(Some(QUOTE), Some(1), false)).await)
            .await
            .unwrap_err();
        assert_refused(e.problem().unwrap().code.code, &e.to_string(), &exp);
    }
    let res = a
        .state
        .run_write(async |w| not_yet_goal(w, &a.token, pt, ny(None)).await)
        .await;
    assert_needs_click(res, goal_wait, ar_key, &exp);
    let web = with_channel(&a.person, ActorChannel::Web);
    let prev = a
        .state
        .run_write(async |w| confirm_goal(w, &web, pt, cf(None, None, false)).await)
        .await;
    assert!(
        matches!(prev, Err(GoalError::ConfirmPreview { .. })),
        "expected confirm preview, got {prev:?}"
    );
    let rev = match prev {
        Err(GoalError::ConfirmPreview { preview, .. }) => preview["revision"].as_i64(),
        _ => None,
    }
    .unwrap();
    let ok = a
        .state
        .run_write(async |w| confirm_goal(w, &web, pt, cf(None, Some(rev), true)).await)
        .await;
    assert!(matches!(ok, Ok(ConfirmGoalOutcome::Done(_))), "{ok:?}");
}

#[tokio::test]
async fn question_answer_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_question(f, &a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn question_withdraw_still_allowed_for_asking_agent_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_withdraw(f, &a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn approval_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_approval(f, &a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn task_verdict_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_verdict(f, &a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn knowledge_change_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_knowledge(&a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn knowledge_approval_void_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_knowledge_approval_void(&a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn knowledge_dismiss_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_knowledge_dismiss(&a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn goal_proposal_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_goal_proposal(&a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn goal_confirm_takes_only_a_browser_click_after_not_me() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        check_goal_confirm(&a).await;
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn handed_off_request_allows_new_person_agent_relay() {
    let run = async |f: &Fixture| {
        let a = setup_agents(f, DecisionPages::default()).await;
        let bob = writes::person(f, "bob").await.unwrap();
        writes::member(f, "bob", SpaceRole::Owner).await.unwrap();
        let resolver = Arc::new(TestCallerResolver::default());
        let sid = relay_sign_in(&resolver, "Bram");
        let gates = Gates {
            caller: Some(resolver),
            ..Gates::default()
        };
        let bob_state = f.state_with(gates);
        let bob_agent = as_mcp(&f.agent_named(&bob, "Bram").await, sid);
        let body = json!({"question":"Pick","options":[{"label":"A"},{"label":"B"}]});
        let id = questions::question(f, &a.same, &bob, body)
            .await
            .unwrap()
            .request
            .details
            .id;
        bob_state
            .run_write(async |w| answer_request(w, &bob_agent, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap();
        void_as(&bob_state, &bob, &id).await;
        let err = bob_state
            .run_write(async |w| answer_request(w, &bob_agent, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "request.relay_not_allowed");
        change_space_member_role(&a.state, &a.person, SPACE, "bob", SpaceRole::Viewer)
            .await
            .unwrap();
        let passed: PersonRequest = read_person_request(&a.state, &a.person, SPACE, &id)
            .await
            .unwrap();
        assert_eq!(passed.details.waits_on.unwrap().id, a.person.person_id);
        a.state
            .run_write(async |w| answer_request(w, &a.same, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap();
    };
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(run).await;
}

async fn void_as(state: &LibraryState, person: &Caller, id: &str) {
    let req = read_person_request(state, person, SPACE, id).await.unwrap();
    let input = NotMeRequestInput {
        decision: req.details.resolution.unwrap().not_me.unwrap().decision,
        quote: None,
        hold: None,
        undo: None,
        confirm: None,
        preview: None,
    };
    let web = with_channel(person, ActorChannel::Web);
    state
        .run_write(async |w| not_me_request(w, &web, PersonRequestTarget::Id(id), input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn taken_back_refusal_omits_link_without_decision_pages() {
    with_sqlite(async |f, _| {
        let pages = DecisionPages {
            space: false,
            inbox: false,
            step_up: false,
        };
        let a = setup_agents(f, pages).await;
        let body = json!({"question":"Which?","options":[{"label":"A"},{"label":"B"}]});
        let id = questions::question(f, &a.same, &a.person, body)
            .await
            .unwrap()
            .request
            .details
            .id;
        a.state
            .run_write(async |w| answer_request(w, &a.same, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap();
        void_plain(&a, &id).await;
        let err = a
            .state
            .run_write(async |w| answer_request(w, &a.same, SPACE, &id, ans(Some(QUOTE))).await)
            .await
            .unwrap_err();
        assert_refused(
            err.code(),
            &err.to_string(),
            "alice took this answer back. Only alice can decide it now, \
             in the browser. A yes in chat doesn't count.",
        );
    })
    .await;
}
