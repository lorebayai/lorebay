use std::fmt::Debug;
use std::sync::Arc;

use lorebay_core::{
    ActorChannel, Caller, DecisionPages, LibraryState, NotMeRequestInput, PersonRequest,
    PersonRequestError, PersonRequestTarget, RelaySignIn, RelayVendor, RequestAnswer, SpaceRole,
    StepUpWait, answer_request, not_me_request, read_person_request, withdraw_person_request,
};
use lorebay_messages::Message;
use serde_json::json;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, change_space_member_role, with_postgres, with_sqlite,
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
        held: None,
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
        held: None,
        confirm: None,
        preview: None,
    };
    let web = with_channel(person, ActorChannel::Web);
    state
        .run_write(async |w| not_me_request(w, &web, PersonRequestTarget::Id(id), input).await)
        .await
        .unwrap();
}
