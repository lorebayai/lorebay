use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::actions::{ask_words, person_id};
use super::helpers::{body, requests_path};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    connect_personal_agent, create_password_session_for, create_space, list_page, login,
    namespace_path, namespace_space_path, request, two_people_with_personal_spaces,
};
use crate::tasks::helpers::space_member;

async fn setup_team_with_people(
    extra: &[(&str, &str)],
) -> (Server, Value, Value, Vec<(String, Value)>) {
    let mut users = vec![(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    for (name, _) in extra {
        users.push((name, TEST_PASSWORD));
    }
    let server = Server::configured_with_users(&users, |_| {}).await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    space_member(&server, &sam, Method::POST, "contributor").await;
    let mut extras = Vec::new();
    for (name, role) in extra {
        let tokens = login(&server, name).await;
        body(
            request(
                &server,
                &sam,
                Method::POST,
                &format!("{}/members", namespace_space_path("team")),
                json!({"person": name, "role": role}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
        extras.push(((*name).to_owned(), tokens));
    }
    let dana = login(&server, "bob").await;
    (server, sam, dana, extras)
}

async fn ask_question(server: &Server, agent: &Value, to: &str, question: &str) -> Value {
    ask_words(
        server,
        agent,
        "ask",
        json!({"to": to, "question": question}),
    )
    .await
}

fn hand_off_space_path(request_id: &str) -> String {
    format!("{}/{request_id}/hand-off", requests_path())
}

fn hand_off_namespace_path(request_id: &str) -> String {
    namespace_path(&format!("/requests/{request_id}/hand-off"))
}

fn waiting_ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn hand_off_request_moves_request_to_recipient() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["audit"] = json!(true),
    )
    .await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    space_member(&server, &sam, Method::POST, "contributor").await;
    let dana = login(&server, "bob").await;
    let agent = authorize_for(&server, &sam, "Asker").await;
    let sam_id = person_id(&server, &sam, "alice").await;
    let dana_id = person_id(&server, &sam, "bob").await;
    let space_id = server.space_id().to_owned();
    let asked =
        ask_session_question(&server, &agent, &space_id, &sam_id, "Who owns refunds?").await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    let req_key = asked["key"].as_str().unwrap().to_owned();
    assert_before_hand_off(&server, &sam, &dana, &req_id).await;

    let handed = body(
        request(
            &server,
            &sam,
            Method::POST,
            &hand_off_namespace_path(&req_id),
            json!({"to": dana_id, "reason": "Dana owns refunds"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(handed["waits_on"]["id"], dana_id);
    assert_eq!(
        handed["hand_offs"][0],
        json!({
            "kind": "hand_off",
            "from": {"id": sam_id, "name": "alice"},
            "to": {"id": dana_id, "name": "bob"},
            "by": {"id": sam_id, "name": "alice"},
            "reason": "Dana owns refunds",
            "reason_code": null,
            "reason_values": null,
            "at": handed["hand_offs"][0]["at"],
            "not_me": null,
        })
    );
    assert_waiting_and_events_moved(
        &server,
        (&sam, &dana, &agent),
        (&space_id, &req_id, &req_key),
    )
    .await;
    server.stop().await;
}

async fn ask_session_question(
    server: &Server,
    agent: &Value,
    space_id: &str,
    to: &str,
    question: &str,
) -> Value {
    call(
        server,
        agent,
        "ask_question",
        json!({
            "space_id": space_id,
            "to": to,
            "question": question,
            "wait": false,
            "session_id": "ask",
        }),
    )
    .await
}

async fn assert_before_hand_off(server: &Server, sam: &Value, dana: &Value, req_id: &str) {
    assert_eq!(
        waiting_ids(&list_page(server, sam, &namespace_path("/requests"), &[]).await),
        vec![req_id.to_owned()]
    );
    for query in [vec![], vec![("view", "also_decide")]] {
        assert!(
            waiting_ids(&list_page(server, dana, &namespace_path("/requests"), &query).await)
                .is_empty()
        );
    }
}

async fn assert_waiting_and_events_moved(
    server: &Server,
    (sam, dana, agent): (&Value, &Value, &Value),
    (space_id, req_id, req_key): (&str, &str, &str),
) {
    let sam_waiting = list_page(server, sam, &namespace_path("/requests"), &[]).await;
    assert!(waiting_ids(&sam_waiting).is_empty(), "{sam_waiting}");
    assert!(
        sam_waiting["counts"].get(space_id).is_none(),
        "{sam_waiting}"
    );
    let dana_waiting = list_page(server, dana, &namespace_path("/requests"), &[]).await;
    assert_eq!(waiting_ids(&dana_waiting), vec![req_id.to_owned()]);
    assert_eq!(dana_waiting["counts"][space_id], 1);
    let dana_also = list_page(
        server,
        dana,
        &namespace_path("/requests"),
        &[("view", "also_decide")],
    )
    .await;
    assert!(waiting_ids(&dana_also).is_empty(), "{dana_also}");

    let audit = timeout(Duration::from_secs(60), async {
        loop {
            let page = list_page(
                server,
                sam,
                "/v1/namespaces/team/audit-events",
                &[("kind", "request.handed_off")],
            )
            .await;
            if !page["items"].as_array().unwrap().is_empty() {
                break page;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("expected request.handed_off audit event within 60s");
    assert_eq!(audit["items"][0]["kind"], "request.handed_off");

    let arrived = call(server, agent, "list_spaces", json!({"session_id": "ask"})).await;
    let words = arrived["arrived"]["items"][0]["words"].as_str().unwrap();
    assert_eq!(
        words,
        format!("{req_key} was handed to bob by alice: 'Dana owns refunds'.")
    );
}

#[tokio::test]
async fn get_request_lists_deciders_only_for_person_it_waits_on() {
    let (server, sam, dana, _) = setup_team_with_people(&[("carol", "viewer")]).await;
    let agent = authorize_for(&server, &sam, "Asker").await;
    let sam_id = person_id(&server, &sam, "alice").await;
    let dana_id = person_id(&server, &sam, "bob").await;
    let asked = ask_question(&server, &agent, &sam_id, "Which guide?").await;
    let key = asked["key"].as_str().unwrap();
    let path = format!("{}/{key}", requests_path());

    let sam_read = list_page(&server, &sam, &path, &[]).await;
    assert_eq!(
        sam_read["deciders"],
        json!([{"id": dana_id, "name": "bob"}])
    );
    assert!(
        sam_read["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|decision| decision["operation"] == "hand_off_request"
                && decision["required_parts"] == json!(["to", "reason"])
                && decision["bound"] == json!({})
                && decision["requires_step_up"] == false
                && decision["channel_limit"] == "ordinary"),
        "{sam_read}"
    );

    for reader in [&dana, &agent] {
        let read = list_page(&server, reader, &path, &[]).await;
        assert!(read.get("deciders").is_none(), "{read}");
        assert!(
            !read["decisions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|decision| decision["operation"] == "hand_off_request"),
            "{read}"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn hand_off_request_refuses_and_changes_nothing() {
    let (server, sam, dana, extras) = setup_team_with_people(&[("carol", "viewer")]).await;
    let carol = &extras[0].1;
    let agent = authorize_for(&server, &sam, "Asker").await;
    let sam_id = person_id(&server, &sam, "alice").await;
    let dana_id = person_id(&server, &sam, "bob").await;
    let carol_id = person_id(&server, &sam, "carol").await;
    let (open, resolved, withdrawn) = seed_hand_off_cases(&server, &sam, &agent, &sam_id).await;
    for (caller, req, payload, status, code, field) in refusal_cases(
        (&sam, &dana, carol, &agent),
        (&open, &resolved, &withdrawn),
        (&dana_id, &carol_id),
    ) {
        assert_refused_unchanged(
            (&server, &sam),
            caller,
            (req, &dana_id),
            (payload, status, code, field),
        )
        .await;
    }
    server.stop().await;
    assert_personal_namespace_refuses_hand_off().await;
}

async fn seed_hand_off_cases(
    server: &Server,
    sam: &Value,
    agent: &Value,
    sam_id: &str,
) -> (Value, Value, Value) {
    let open = ask_question(server, agent, sam_id, "Open question?").await;
    let resolved = ask_question(server, agent, sam_id, "Resolved question?").await;
    body(
        request(
            server,
            sam,
            Method::POST,
            &format!(
                "{}/{}/answer",
                requests_path(),
                resolved["id"].as_str().unwrap()
            ),
            json!({"text": "Done"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let withdrawn = ask_question(server, agent, sam_id, "Withdrawn question?").await;
    call(
        server,
        agent,
        "withdraw_request",
        json!({"request_id": withdrawn["id"]}),
    )
    .await;
    (open, resolved, withdrawn)
}

type RefusalCase<'a> = (
    &'a Value,
    &'a Value,
    Value,
    StatusCode,
    &'static str,
    Option<&'static str>,
);

fn refusal_cases<'a>(
    people: (&'a Value, &'a Value, &'a Value, &'a Value),
    (open, resolved, withdrawn): (&'a Value, &'a Value, &'a Value),
    ids: (&str, &str),
) -> Vec<RefusalCase<'a>> {
    let sam = people.0;
    let dana_id = ids.0;
    let mut cases = open_refusal_cases(people, open, ids);
    cases.extend([
        (
            sam,
            resolved,
            json!({"to": dana_id, "reason": "Late"}),
            StatusCode::CONFLICT,
            "request.already_decided",
            None,
        ),
        (
            sam,
            withdrawn,
            json!({"to": dana_id, "reason": "Gone"}),
            StatusCode::CONFLICT,
            "request.already_withdrawn",
            None,
        ),
    ]);
    cases
}

fn open_refusal_cases<'a>(
    (sam, dana, carol, agent): (&'a Value, &'a Value, &'a Value, &'a Value),
    open: &'a Value,
    (dana_id, carol_id): (&str, &str),
) -> Vec<RefusalCase<'a>> {
    vec![
        (
            agent,
            open,
            json!({"to": dana_id, "reason": "Agent"}),
            StatusCode::FORBIDDEN,
            "caller.person_only",
            None,
        ),
        (
            sam,
            open,
            json!({"to": dana_id}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("reason"),
        ),
        (
            sam,
            open,
            json!({"to": dana_id, "reason": "   "}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("reason"),
        ),
        (
            sam,
            open,
            json!({"to": carol_id, "reason": "Viewer"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("to"),
        ),
        (
            dana,
            open,
            json!({"to": dana_id, "reason": "Take"}),
            StatusCode::FORBIDDEN,
            "request.not_decider",
            None,
        ),
        (
            carol,
            open,
            json!({"to": dana_id, "reason": "Viewer"}),
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
            None,
        ),
    ]
}

async fn assert_refused_unchanged(
    (server, sam): (&Server, &Value),
    caller: &Value,
    (req, dana_id): (&Value, &str),
    (payload, status, code, field): (Value, StatusCode, &str, Option<&str>),
) {
    let id = req["id"].as_str().unwrap();
    let before = list_page(server, sam, &format!("{}/{id}", requests_path()), &[]).await;
    let problem = assert_problem(
        request(
            server,
            caller,
            Method::POST,
            &hand_off_space_path(id),
            payload,
        )
        .await,
        status,
        code,
    )
    .await;
    if let Some(field) = field {
        assert_eq!(problem["errors"][0]["field"], field, "{problem}");
        if field == "to" {
            assert!(
                problem["errors"][0]["detail"]
                    .as_str()
                    .unwrap()
                    .contains(dana_id),
                "{problem}"
            );
        }
    }
    assert_eq!(
        list_page(server, sam, &format!("{}/{id}", requests_path()), &[]).await,
        before
    );
}

async fn setup_personal_question(question: &str) -> (Server, Value, String, String) {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let people_res = browser_request(
        &server,
        &alice,
        Method::GET,
        &format!("/v1/namespaces/{TEST_USERNAME}/people"),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(people_res.status(), StatusCode::OK);
    let profile: Value = people_res.json().await.unwrap();
    let alice_id = profile["items"][0]["id"].as_str().unwrap().to_owned();
    let agent = connect_personal_agent(&server, &alice, TEST_USERNAME).await;
    let asked = body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("/v1/namespaces/{TEST_USERNAME}/spaces/personal/requests/ask"),
            json!({"to": alice_id, "question": question}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    (server, alice, alice_id, req_id)
}

async fn assert_personal_namespace_refuses_hand_off() {
    let (server, alice, alice_id, req_id) = setup_personal_question("Solo question?").await;
    let read_path = format!("/v1/namespaces/{TEST_USERNAME}/spaces/personal/requests/{req_id}");
    let before = browser_request(&server, &alice, Method::GET, &read_path)
        .send()
        .await
        .unwrap();
    assert_eq!(before.status(), StatusCode::OK);
    let before: Value = before.json().await.unwrap();
    let response = browser_request(
        &server,
        &alice,
        Method::POST,
        &format!("/v1/namespaces/{TEST_USERNAME}/spaces/personal/requests/{req_id}/hand-off"),
    )
    .json(&json!({"to": alice_id, "reason": "Try anyway"}))
    .send()
    .await
    .unwrap();
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "to", "{problem}");
    let after = browser_request(&server, &alice, Method::GET, &read_path)
        .send()
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::OK);
    assert_eq!(after.json::<Value>().await.unwrap(), before);
    server.stop().await;
}

#[tokio::test]
async fn hand_off_request_answers_not_found_from_other_tenant() {
    let (server, _alice, alice_id, req_id) = setup_personal_question("Tenant check?").await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    for path in [
        format!("/v1/namespaces/{TEST_USERNAME}/spaces/personal/requests/{req_id}/hand-off"),
        format!("/v1/namespaces/{TEST_USERNAME}/requests/{req_id}/hand-off"),
        format!("/v1/namespaces/bob/requests/{req_id}/hand-off"),
    ] {
        let response = browser_request(&server, &bob, Method::POST, &path)
            .json(&json!({"to": alice_id, "reason": "Cross tenant"}))
            .send()
            .await
            .unwrap();
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn hand_off_request_refuses_ownership_offer() {
    let (server, sam, dana, _) = setup_team_with_people(&[("carol", "contributor")]).await;
    let carol_id = person_id(&server, &sam, "carol").await;
    let dana_id = person_id(&server, &sam, "bob").await;
    let req_id = create_and_offer_goal(&server, &sam, "bob").await;
    let read_path = format!("{}/{req_id}", requests_path());
    let before = list_page(&server, &dana, &read_path, &[]).await;
    assert!(before.get("deciders").is_none(), "{before}");
    assert!(
        !before["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|decision| decision["operation"] == "hand_off_request"),
        "{before}"
    );
    let problem = assert_problem(
        request(
            &server,
            &dana,
            Method::POST,
            &hand_off_space_path(&req_id),
            json!({"to": carol_id, "reason": "Carol should own it"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "to", "{problem}");
    let after = list_page(&server, &dana, &read_path, &[]).await;
    assert_eq!(after["waits_on"]["id"], dana_id);
    assert_eq!(after, before);
    server.stop().await;
}

async fn create_and_offer_goal(server: &Server, sam: &Value, to: &str) -> String {
    let goals = format!("{}/goals", namespace_space_path("team"));
    let goal_body = json!({
        "title": "Launch plan",
        "outcome": "The team can use the release",
        "checks": [{"wording": "The release is usable"}],
        "due": "2099-12-31",
    });
    body(
        request(server, sam, Method::POST, &goals, goal_body).await,
        StatusCode::CREATED,
    )
    .await;
    let offered = body(
        request(
            server,
            sam,
            Method::POST,
            &format!("{goals}/G-1/offer"),
            json!({"to": to}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    offered["waiting"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "ownership")
        .unwrap()["request"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}
