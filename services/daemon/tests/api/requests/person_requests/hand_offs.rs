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
use crate::knowledge::helpers::seed;
use crate::tasks::helpers::{create as create_task, space_member};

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
        if !role.is_empty() {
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

fn reassign_space_path(request_id: &str) -> String {
    format!("{}/{request_id}/reassign", requests_path())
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

    let audit = wait_for_audit_event(server, sam, "request.handed_off").await;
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

async fn wait_for_audit_event(server: &Server, caller: &Value, kind: &str) -> Value {
    timeout(Duration::from_secs(60), async {
        loop {
            let page = list_page(
                server,
                caller,
                "/v1/namespaces/team/audit-events",
                &[("kind", kind)],
            )
            .await;
            if !page["items"].as_array().unwrap().is_empty() {
                break page;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected {kind} audit event within 60s"))
}

#[tokio::test]
async fn reassign_request_moves_waiting_request_and_records_lead() {
    let server = Server::configured_with_users(
        &[
            (TEST_USERNAME, TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("carol", TEST_PASSWORD),
        ],
        |config| config["audit"] = json!(true),
    )
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    add_space_members(
        &server,
        &alice,
        &[("bob", "contributor"), ("carol", "contributor")],
    )
    .await;
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let (alice_id, bob_id, carol_id) = (
        person_id(&server, &alice, "alice").await,
        person_id(&server, &alice, "bob").await,
        person_id(&server, &alice, "carol").await,
    );
    let space_id = server.space_id().to_owned();
    let asked =
        ask_session_question(&server, &agent, &space_id, &carol_id, "Who owns billing?").await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    let req_key = asked["key"].as_str().unwrap().to_owned();

    let moved = body(
        request(
            &server,
            &alice,
            Method::POST,
            &reassign_space_path(&req_id),
            json!({"to": bob_id, "reason": "Bob owns billing"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_reassigned_counts_and_notices(
        &server,
        (&alice, &carol, &bob, &agent),
        (&alice_id, &bob_id, &carol_id),
        (&space_id, &req_id, &req_key, &moved),
    )
    .await;
    server.stop().await;
}

async fn add_space_members(server: &Server, owner: &Value, members: &[(&str, &str)]) {
    for (name, role) in members {
        body(
            request(
                server,
                owner,
                Method::POST,
                &format!("{}/members", namespace_space_path("team")),
                json!({"person": name, "role": role}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
    }
}

async fn assert_reassigned_counts_and_notices(
    server: &Server,
    (alice, carol, bob, agent): (&Value, &Value, &Value, &Value),
    (alice_id, bob_id, carol_id): (&str, &str, &str),
    (space_id, req_id, req_key, moved): (&str, &str, &str, &Value),
) {
    assert_eq!(moved["waits_on"]["id"], bob_id);
    let hand_off = &moved["hand_offs"][0];
    assert_eq!(hand_off["kind"], "reassigned");
    assert_eq!(hand_off["from"]["id"], carol_id);
    assert_eq!(hand_off["to"]["id"], bob_id);
    assert_eq!(hand_off["by"]["id"], alice_id);
    assert_eq!(hand_off["reason"], "Bob owns billing");
    let carol_waiting = list_page(server, carol, &namespace_path("/requests"), &[]).await;
    assert!(waiting_ids(&carol_waiting).is_empty(), "{carol_waiting}");
    assert!(
        carol_waiting["counts"].get(space_id).is_none(),
        "{carol_waiting}"
    );
    let bob_waiting = list_page(server, bob, &namespace_path("/requests"), &[]).await;
    assert_eq!(waiting_ids(&bob_waiting), vec![req_id.to_owned()]);
    assert_eq!(bob_waiting["counts"][space_id], 1);
    let bob_also = list_page(
        server,
        bob,
        &namespace_path("/requests"),
        &[("view", "also_decide")],
    )
    .await;
    assert!(waiting_ids(&bob_also).is_empty(), "{bob_also}");

    let audit = wait_for_audit_event(server, alice, "request.reassigned").await;
    assert_eq!(audit["items"][0]["kind"], "request.reassigned");

    let arrived = call(server, agent, "list_spaces", json!({"session_id": "ask"})).await;
    let words = arrived["arrived"]["items"][0]["words"].as_str().unwrap();
    assert_eq!(
        words,
        format!("{req_key} was reassigned to bob by alice: 'Bob owns billing'.")
    );
}

#[tokio::test]
async fn get_request_lists_deciders_for_lead() {
    let (server, alice, bob, _) =
        setup_team_with_people(&[("carol", "contributor"), ("dave", "viewer")]).await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let alice_id = person_id(&server, &alice, "alice").await;
    let bob_id = person_id(&server, &alice, "bob").await;
    let carol_id = person_id(&server, &alice, "carol").await;

    let for_carol = ask_question(&server, &agent, &carol_id, "Waiting on Carol?").await;
    let carol_req = format!("{}/{}", requests_path(), for_carol["key"].as_str().unwrap());
    let alice_read = list_page(&server, &alice, &carol_req, &[]).await;
    assert_eq!(
        alice_read["deciders"],
        json!([{"id": alice_id, "name": "alice"}, {"id": bob_id, "name": "bob"}])
    );
    let alice_ops: Vec<&str> = alice_read["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["operation"].as_str())
        .collect();
    assert!(alice_ops.contains(&"reassign_request"), "{alice_read}");
    assert!(!alice_ops.contains(&"hand_off_request"), "{alice_read}");

    let bob_read = list_page(&server, &bob, &carol_req, &[]).await;
    assert!(bob_read.get("deciders").is_none(), "{bob_read}");
    let bob_ops: Vec<&str> = bob_read["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["operation"].as_str())
        .collect();
    assert!(!bob_ops.contains(&"reassign_request"), "{bob_read}");

    let for_alice = ask_question(&server, &agent, &alice_id, "Waiting on Owner?").await;
    let alice_own = list_page(
        &server,
        &alice,
        &format!("{}/{}", requests_path(), for_alice["key"].as_str().unwrap()),
        &[],
    )
    .await;
    let own_ops: Vec<&str> = alice_own["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["operation"].as_str())
        .collect();
    assert!(own_ops.contains(&"hand_off_request"), "{alice_own}");
    assert!(own_ops.contains(&"reassign_request"), "{alice_own}");
    server.stop().await;
}

#[tokio::test]
async fn reassign_request_refuses_and_changes_nothing() {
    let (server, alice, bob, extras) =
        setup_team_with_people(&[("carol", "contributor"), ("dave", "viewer"), ("eve", "")]).await;
    let carol = &extras[0].1;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let bob_id = person_id(&server, &alice, "bob").await;
    let carol_id = person_id(&server, &alice, "carol").await;
    let dave_id = person_id(&server, &alice, "dave").await;
    let (open, resolved, withdrawn) = seed_hand_off_cases(&server, &bob, &agent, &bob_id).await;
    for (caller, req, payload, status, code, field) in reassign_refusal_cases(
        (&alice, carol, &agent),
        (&open, &resolved, &withdrawn),
        (&carol_id, &dave_id),
    ) {
        assert_action_refused_unchanged(
            (&server, &alice),
            caller,
            (
                req,
                &carol_id,
                &reassign_space_path(req["id"].as_str().unwrap()),
            ),
            (payload, status, code, field),
        )
        .await;
    }
    let eve = create_password_session_for(&server, "eve", DEVICE_A).await;
    assert_problem(
        browser_request(
            &server,
            &eve,
            Method::POST,
            &format!("/v1{}", reassign_space_path(open["id"].as_str().unwrap())),
        )
        .json(&json!({"to": carol_id, "reason": "Other tenant"}))
        .send()
        .await
        .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

fn reassign_refusal_cases<'a>(
    (alice, carol, agent): (&'a Value, &'a Value, &'a Value),
    (open, resolved, withdrawn): (&'a Value, &'a Value, &'a Value),
    (carol_id, dave_id): (&str, &str),
) -> Vec<RefusalCase<'a>> {
    vec![
        (
            carol,
            open,
            json!({"to": carol_id, "reason": "Not a lead"}),
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
            None,
        ),
        (
            agent,
            open,
            json!({"to": carol_id, "reason": "Agent"}),
            StatusCode::FORBIDDEN,
            "caller.person_only",
            None,
        ),
        (
            alice,
            open,
            json!({"to": carol_id}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("reason"),
        ),
        (
            alice,
            open,
            json!({"to": carol_id, "reason": "  "}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("reason"),
        ),
        (
            alice,
            open,
            json!({"to": dave_id, "reason": "Viewer"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
            Some("to"),
        ),
        (
            alice,
            resolved,
            json!({"to": carol_id, "reason": "Late"}),
            StatusCode::CONFLICT,
            "request.already_decided",
            None,
        ),
        (
            alice,
            withdrawn,
            json!({"to": carol_id, "reason": "Gone"}),
            StatusCode::CONFLICT,
            "request.already_withdrawn",
            None,
        ),
    ]
}

async fn assert_action_refused_unchanged(
    (server, reader): (&Server, &Value),
    caller: &Value,
    (req, listed_id, path): (&Value, &str, &str),
    (payload, status, code, field): (Value, StatusCode, &str, Option<&str>),
) {
    let id = req["id"].as_str().unwrap();
    let before = list_page(server, reader, &format!("{}/{id}", requests_path()), &[]).await;
    let problem = assert_problem(
        request(server, caller, Method::POST, path, payload).await,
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
                    .contains(listed_id),
                "{problem}"
            );
        }
    }
    assert_eq!(
        list_page(server, reader, &format!("{}/{id}", requests_path()), &[]).await,
        before
    );
}

#[tokio::test]
async fn remove_member_passes_requests_to_named_person() {
    let (server, alice, bob, _) = setup_team_with_people(&[("carol", "contributor")]).await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let alice_id = person_id(&server, &alice, "alice").await;
    let bob_id = person_id(&server, &alice, "bob").await;
    let carol_id = person_id(&server, &alice, "carol").await;
    let space_id = server.space_id().to_owned();
    let asked =
        ask_session_question(&server, &agent, &space_id, &bob_id, "Cover while away?").await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    let req_key = asked["key"].as_str().unwrap().to_owned();
    let offer_id = offer_task_to(&server, &agent, &bob_id).await;
    let achievement_id = pass_goal_for_member(&server, &bob, &agent).await;
    let ownership_id = create_and_offer_goal(&server, &alice, "bob").await;

    assert_named_removal_preview(&server, &alice, &carol_id, &alice_id).await;
    body(
        request(
            &server,
            &alice,
            Method::DELETE,
            &format!("{}/members/bob", namespace_space_path("team")),
            json!({"confirm": true, "requests": carol_id}),
        )
        .await,
        StatusCode::OK,
    )
    .await;

    assert_named_removal_effect(
        &server,
        (&alice, &agent),
        (&alice_id, &carol_id),
        (&req_id, &req_key, &offer_id, &achievement_id, &ownership_id),
    )
    .await;
    let second = ask_question(&server, &agent, &carol_id, "Unnamed removal?").await;
    body(
        request(
            &server,
            &alice,
            Method::DELETE,
            &format!("{}/members/carol", namespace_space_path("team")),
            json!({"confirm": true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let passed = list_page(
        &server,
        &alice,
        &format!("{}/{}", requests_path(), second["id"].as_str().unwrap()),
        &[],
    )
    .await;
    assert_eq!(passed["waits_on"]["id"], alice_id);
    server.stop().await;
}

async fn assert_named_removal_preview(
    server: &Server,
    alice: &Value,
    carol_id: &str,
    alice_id: &str,
) {
    let problem = assert_problem(
        request(
            server,
            alice,
            Method::DELETE,
            &format!("{}/members/bob", namespace_space_path("team")),
            json!({"requests": carol_id}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let items = problem["preview"].as_array().unwrap();
    for recipient in [carol_id, alice_id] {
        assert!(
            items.iter().any(|item| item["kind"] == "requests"
                && item["recipient"]["id"] == recipient
                && item["count"] == 1),
            "{problem}"
        );
    }
    assert!(
        items
            .iter()
            .any(|item| item["kind"] == "withdrawn_requests" && item["count"] == 2),
        "{problem}"
    );
}

async fn offer_task_to(server: &Server, agent: &Value, to: &str) -> String {
    let task = create_task(server, agent, "team", "Takeable task").await;
    let offer_res = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/offer",
            namespace_space_path("team"),
            task["task_id"].as_str().unwrap()
        ),
        json!({"to": to, "note": "Take this?"}),
    )
    .await;
    assert_eq!(offer_res.status(), StatusCode::CREATED);
    let offer: Value = offer_res.json().await.unwrap();
    offer["id"].as_str().unwrap().to_owned()
}

async fn pass_goal_for_member(server: &Server, owner: &Value, agent: &Value) -> String {
    let goal = body(
        request(
            server,
            owner,
            Method::POST,
            &format!("{}/goals", namespace_space_path("team")),
            json!({
                "title": "Confirmable goal",
                "outcome": "Ready for confirmation",
                "checks": [{"wording": "Passed"}],
                "due": "2099-12-31"
            }),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    call(server, agent, "pursue_goal", json!({"goal_id": goal["id"]})).await;
    let findings_res = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/goals/{}/checks/C-1/findings",
            namespace_space_path("team"),
            goal["key"].as_str().unwrap()
        ),
        json!({"verdict": "pass", "evidence": "https://ci.example.com/runs/1", "wording_version": 1}),
    )
    .await;
    assert_eq!(findings_res.status(), StatusCode::CREATED);
    let waiting = list_page(server, owner, &requests_path(), &[("status", "pending")]).await;
    waiting["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "achievement")
        .expect("achievement request")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_named_removal_effect(
    server: &Server,
    (alice, agent): (&Value, &Value),
    (alice_id, carol_id): (&str, &str),
    (req_id, req_key, offer_id, achievement_id, ownership_id): (&str, &str, &str, &str, &str),
) {
    let ownership = list_page(
        server,
        alice,
        &format!("{}/{}", requests_path(), ownership_id),
        &[],
    )
    .await;
    assert_eq!(ownership["status"], "withdrawn");
    assert_eq!(
        ownership["reason_code"],
        "request_withdrawn.offerer_is_next_owner"
    );
    let after = list_page(server, alice, &format!("{}/{req_id}", requests_path()), &[]).await;
    assert_eq!(after["waits_on"]["id"], carol_id);
    assert_eq!(after["hand_offs"][0]["kind"], "reassigned");
    assert_eq!(after["hand_offs"][0]["by"]["id"], alice_id);
    let ach_after = list_page(
        server,
        alice,
        &format!("{}/{achievement_id}", requests_path()),
        &[],
    )
    .await;
    assert_eq!(ach_after["waits_on"]["id"], alice_id);
    let arrived = call(server, agent, "list_spaces", json!({"session_id": "ask"})).await;
    let expected_words =
        format!("{req_key} was reassigned to carol by alice: bob was removed from the space.");
    assert!(
        arrived["arrived"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["words"] == expected_words),
        "{arrived}"
    );
    let withdrawn_offer = list_page(
        server,
        alice,
        &format!("{}/{offer_id}", requests_path()),
        &[],
    )
    .await;
    assert_eq!(withdrawn_offer["status"], "withdrawn");
    assert_eq!(withdrawn_offer["cause"], "member_removed");
    assert_eq!(
        withdrawn_offer["reason_code"],
        "request_withdrawn.member_removed"
    );
}

#[tokio::test]
async fn remove_member_refuses_viewer_or_non_member_recipient() {
    let (server, alice, _bob, _) = setup_team_with_people(&[
        ("carol", "contributor"),
        ("dave", "viewer"),
        ("erin", "admin"),
    ])
    .await;
    let carol_id = person_id(&server, &alice, "carol").await;
    let dave_id = person_id(&server, &alice, "dave").await;
    let erin_id = person_id(&server, &alice, "erin").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let bob_id = person_id(&server, &alice, "bob").await;
    let asked = ask_question(&server, &agent, &bob_id, "Stay put?").await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    let rule_req_id = propose_rule_request(&server, &alice, &agent, &erin_id).await;
    assert_removal_validation_refusals(&server, (&alice, &agent), (&carol_id, &dave_id)).await;
    let pending = list_page(&server, &alice, &requests_path(), &[("status", "pending")]).await;
    assert!(
        !pending["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["kind"] == "approval"),
        "{pending}"
    );
    assert_unchanged_after_removal_refusal(
        &server,
        &alice,
        (&req_id, &bob_id),
        (&rule_req_id, &erin_id),
    )
    .await;
    server.stop().await;
}

async fn assert_removal_validation_refusals(
    server: &Server,
    (alice, agent): (&Value, &Value),
    (carol_id, dave_id): (&str, &str),
) {
    for (caller, target, payload, expected_field) in [
        (
            alice,
            "bob",
            json!({"confirm": true, "requests": dave_id}),
            "requests",
        ),
        (
            alice,
            "bob",
            json!({"confirm": true, "requests": "outsider"}),
            "requests",
        ),
        (
            alice,
            "erin",
            json!({"confirm": true, "requests": carol_id}),
            "requests",
        ),
        (
            alice,
            "erin",
            json!({"confirm": false, "requests": carol_id}),
            "requests",
        ),
        (agent, "bob", json!({"requests": carol_id}), "requests"),
        (agent, "bob", json!({"goals": {}}), "goals"),
        (agent, "bob", json!({"goals": {"G-1": carol_id}}), "goals"),
    ] {
        let problem = assert_problem(
            request(
                server,
                caller,
                Method::DELETE,
                &format!("{}/members/{target}", namespace_space_path("team")),
                payload,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], expected_field, "{problem}");
    }
}

async fn propose_rule_request(
    server: &Server,
    alice: &Value,
    agent: &Value,
    erin_id: &str,
) -> String {
    let entry = seed(server, alice, "Policy").await;
    let rule_batch = body(
        request(
            server,
            agent,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("team")),
            json!({"proposals":[{"action":"change","target_key":entry["key"],"version":1,"rule":true,"rationale":"Add rule"}]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let id = rule_batch["id"].as_str().unwrap().to_owned();
    if rule_batch["waits_on"]["id"] != erin_id {
        body(
            request(
                server,
                alice,
                Method::POST,
                &hand_off_space_path(&id),
                json!({"to": erin_id, "reason": "Erin decides rules"}),
            )
            .await,
            StatusCode::OK,
        )
        .await;
    }
    id
}

async fn assert_unchanged_after_removal_refusal(
    server: &Server,
    alice: &Value,
    (req_id, bob_id): (&str, &str),
    (rule_req_id, erin_id): (&str, &str),
) {
    let bob_req = list_page(server, alice, &format!("{}/{req_id}", requests_path()), &[]).await;
    assert_eq!(bob_req["waits_on"]["id"], bob_id);
    let rule_req = list_page(
        server,
        alice,
        &format!("{}/{rule_req_id}", requests_path()),
        &[],
    )
    .await;
    assert_eq!(rule_req["waits_on"]["id"], erin_id);
    let members = list_page(
        server,
        alice,
        &format!("{}/members", namespace_space_path("team")),
        &[],
    )
    .await;
    let member_names: Vec<&str> = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["person"]["username"].as_str())
        .collect();
    assert!(member_names.contains(&"bob"), "{members}");
    assert!(member_names.contains(&"erin"), "{members}");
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
    let goal = body(
        request(server, sam, Method::POST, &goals, goal_body).await,
        StatusCode::CREATED,
    )
    .await;
    let offered = body(
        request(
            server,
            sam,
            Method::POST,
            &format!("{goals}/{}/offer", goal["key"].as_str().unwrap()),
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
