use std::collections::HashSet;

use reqwest::header::HeaderMap;
use reqwest::{Method, Response, StatusCode, header};
use serde_json::{Value, json};

use crate::accounts::database_accounts::{restart_on_database_accounts_with, sign_up_outsider};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, authorize_for, call, create_password_session_for, create_password_session_ok,
    create_space, join_agent_in_space, list, list_page, login, namespace_path,
    namespace_space_path, request, two_people, two_people_with_personal_spaces,
};
use crate::knowledge::helpers::{by_key, create as create_knowledge, delete as delete_knowledge};
use crate::space_members::helpers::pending_member_join;
use crate::spaces::{create_with_visibility, seed_cross_ns_items};
use crate::tasks::helpers::tasks_path;

use super::helpers::*;

#[tokio::test]
async fn get_link_resolves_each_kind_of_request() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let space = list_page(&server, &sam, &namespace_space_path("team"), &[]).await;
    let raised = raise_each_kind(&server, &sam, &juno, &harbor, &task).await;
    let mut links = HashSet::new();
    for (kind, id) in raised {
        let request = read(&server, &sam, &id).await;
        assert_eq!(request["kind"], kind);
        let path = link_path(token(&request["short_link"]));
        let mut link = list_page(&server, &sam, &path, &[]).await;
        let address = link.as_object_mut().unwrap().remove("address").unwrap();
        let key = request["key"].as_str().unwrap();
        assert!(
            address
                .as_str()
                .unwrap()
                .ends_with(&format!("/team/team/requests/{key}")),
            "{address}"
        );
        assert_eq!(
            link,
            json!({"kind":"request","id":id,"key":key,"short_link":request["short_link"],
                "namespace":space["namespace"],
                "space":{"id":space["id"],"slug":"team","name":"Team"},"notice":null})
        );
        assert!(links.insert(request["short_link"].to_string()));
    }
    server.stop().await;
}

#[tokio::test]
async fn get_link_opens_request_after_rename_and_decision() {
    let (server, sam, juno, harbor, _) = setup_team().await;
    let asked = ask_sam(&server, &juno, &harbor).await;
    let id = asked["id"].as_str().unwrap();
    let before = read(&server, &sam, id).await;
    let path = link_path(token(&before["short_link"]));
    list_page(&server, &sam, &path, &[]).await;
    assert_eq!(read(&server, &sam, id).await["status"], "pending");
    let renamed = request(
        &server,
        &sam,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"name":"Renamed","slug":"renamed"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    let requests = format!("{}/requests/{id}", namespace_space_path("renamed"));
    let answer = format!("{requests}/answer");
    let answered = request(
        &server,
        &sam,
        Method::POST,
        &answer,
        json!({"text":"North"}),
    );
    assert_eq!(answered.await.status(), StatusCode::OK);
    let link = list_page(&server, &harbor, &path, &[]).await;
    let after = list_page(&server, &sam, &requests, &[]).await;
    assert_eq!(after["short_link"], before["short_link"]);
    assert_eq!(after["status"], "resolved");
    assert_eq!(after["receipts"]["picked_up_at"], Value::Null);
    assert_eq!(link["id"], asked["id"]);
    assert_eq!(link["space"]["slug"], "renamed");
    let address = link["address"].as_str().unwrap();
    assert!(address.ends_with("/team/renamed/requests/R-1"), "{address}");
    server.stop().await;
}

#[tokio::test]
async fn get_link_hides_unreadable_request() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let scout = authorize_for(&server, &alice, "Scout").await;
    create_with_visibility(&server, &alice, "Private", "private").await;
    let hidden = submit_in(&server, &alice, "private", creation("Hidden")).await;
    let link = token(&hidden["short_link"]);
    let bob = login(&server, "bob").await;
    for caller in [&bob, &scout] {
        assert_answers_as_unknown(&server, caller, link).await;
    }
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let unknown = browser_link_answer(
        &server,
        &bob_browser,
        "zzzzzzzz",
        "?expect=r&offer_join=true",
    )
    .await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(
        browser_link_answer(&server, &bob_browser, link, "?expect=r&offer_join=true").await,
        unknown
    );
    let opened = list_page(&server, &alice, &link_path(link), &[]).await;
    assert_eq!(opened["id"], hidden["id"]);
    server.stop().await;
}

#[tokio::test]
async fn get_link_offers_join_for_each_record_link_into_open_space() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let (task, file, entry) = seed_cross_ns_items(&server, &alice).await;
    let space = list_page(&server, &alice, &namespace_space_path("team"), &[]).await;
    let req = submit_in(&server, &alice, "team", creation("Open request")).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let unknown = browser_link_answer(&server, &bob, "zzzzzzzz", "").await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);

    let web = req["short_link"]
        .as_str()
        .unwrap()
        .rsplit_once("/r/")
        .unwrap()
        .0;
    for (letter, record) in [("r", &req), ("t", &task), ("f", &file), ("k", &entry)] {
        let tok = token(&record["short_link"]);
        assert_eq!(
            browser_link_answer(&server, &bob, tok, "").await,
            unknown,
            "{letter}"
        );
        assert_open_join_offer(&server, &bob, &space, web, (letter, tok)).await;
    }
    for (tok, query) in [
        (token(&task["short_link"]), "?expect=r&offer_join=true"),
        (token(&space["short_link"]), "?expect=t&offer_join=true"),
        (token(&req["short_link"]), "?expect=s"),
    ] {
        assert_eq!(
            browser_link_answer(&server, &bob, tok, query).await,
            unknown,
            "{query}"
        );
    }
    server.stop().await;
}

async fn assert_open_join_offer(
    server: &Server,
    bob: &Value,
    space: &Value,
    web: &str,
    (letter, tok): (&str, &str),
) {
    let query = format!("?expect={letter}&offer_join=true");
    let path = format!("{}{query}", link_path(tok));
    let offered = browser_request(server, bob, Method::GET, &path)
        .send()
        .await
        .unwrap();
    assert_eq!(offered.status(), StatusCode::OK, "{letter}");
    let body: Value = offered.json().await.unwrap();
    assert_eq!(
        body,
        json!({
            "kind": "space",
            "id": space["id"],
            "short_link": format!("{web}/{letter}/{tok}"),
            "address": format!("{web}/team/team"),
            "namespace": space["namespace"],
            "space": {
                "id": space["id"],
                "slug": "team",
                "name": "Team",
                "visibility": "open",
            },
            "join_offer": true,
            "notice": null,
        }),
        "{letter}"
    );
}

#[tokio::test]
async fn get_link_hides_open_space_offer_from_agent_cli_and_removed_person() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let req = submit_in(&server, &alice, "team", creation("Open request")).await;
    let tok = token(&req["short_link"]);
    let bob_login = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob_login, "Bob agent").await;
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let query = "?expect=r&offer_join=true";
    assert_eq!(
        link_answer_query(&server, &bob_agent, tok, query).await,
        link_answer_query(&server, &bob_agent, "zzzzzzzz", query).await
    );
    assert_eq!(
        link_answer_query(&server, &bob_login, tok, query).await,
        link_answer_query(&server, &bob_login, "zzzzzzzz", query).await
    );
    let join = format!("{}/join", namespace_space_path("team"));
    let joined = request(&server, &bob_login, Method::POST, &join, json!({})).await;
    assert_eq!(joined.status(), StatusCode::OK);
    let remove = format!("{}/members/bob", namespace_space_path("team"));
    let removed = request(
        &server,
        &alice,
        Method::DELETE,
        &remove,
        json!({"confirm": true}),
    )
    .await;
    let status = removed.status();
    let text = removed.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        browser_link_answer(&server, &bob_browser, tok, query).await,
        browser_link_answer(&server, &bob_browser, "zzzzzzzz", query).await
    );
    server.stop().await;
}

#[tokio::test]
async fn get_link_hides_request_of_archived_space_from_its_agent() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let other = create_space(&server, &alice, "Other").await;
    let scout = authorize_for(&server, &alice, "Scout").await;
    join_agent_in_space(&server, &alice, &scout, "other", "Scout").await;
    let hidden = submit_in(&server, &alice, "other", creation("Hidden")).await;
    let archive = format!("{}/archive", namespace_space_path("other"));
    let archived = request(
        &server,
        &alice,
        Method::POST,
        &archive,
        json!({"confirm":true}),
    );
    assert_eq!(archived.await.status(), StatusCode::OK);
    // Delivers any notice that waits for the agent's next read.
    let spaces = namespace_path("/spaces");
    request(&server, &scout, Method::GET, &spaces, Value::Null).await;
    assert_answers_as_unknown(&server, &scout, token(&other["short_link"])).await;
    assert_answers_as_unknown(&server, &scout, token(&hidden["short_link"])).await;
    server.stop().await;
}

async fn setup_agent_join_lead(server: &Server, alice: &Value) -> (String, String) {
    create_space(server, alice, "Team").await;
    let gate = request(
        server,
        alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(gate.status(), StatusCode::OK);
    let add_bob = format!("{}/members", namespace_space_path("team"));
    let added = request(
        server,
        alice,
        Method::POST,
        &add_bob,
        json!({"person":"bob","role":"admin"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    pending_member_join(server, alice, "Newcomer").await;
    let rows = list(server, alice, &requests_path()).await;
    let join = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent_join"].is_object())
        .unwrap();
    (
        join["id"].as_str().unwrap().to_owned(),
        token(&join["short_link"]).to_owned(),
    )
}

#[tokio::test]
async fn get_link_hides_approved_agent_join_from_removed_lead() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let (req_id, tok) = setup_agent_join_lead(&server, &alice).await;
    let bob_login = login(&server, "bob").await;
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let approve = format!("{}/requests/{req_id}/approve", namespace_space_path("team"));
    let approved = browser_request(&server, &bob_browser, Method::POST, &approve)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(approved.status(), StatusCode::OK);
    let remove = format!("{}/members/bob", namespace_space_path("team"));
    let removed = request(
        &server,
        &alice,
        Method::DELETE,
        &remove,
        json!({"confirm":true}),
    )
    .await;
    let status = removed.status();
    let text = removed.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    let renamed = request(
        &server,
        &alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"name":"Renamed","slug":"renamed"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_answers_as_unknown(&server, &bob_login, &tok).await;
    let query = "?expect=r&offer_join=true";
    assert_eq!(
        browser_link_answer(&server, &bob_browser, &tok, query).await,
        browser_link_answer(&server, &bob_browser, "zzzzzzzz", query).await
    );
    server.stop().await;
}

#[tokio::test]
async fn get_link_hides_request_of_another_org() {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop_gracefully().await;
    let server = restart_on_database_accounts_with(directory, &["alice"], |config| {
        config["release"]["personal_spaces"] = json!(true);
    })
    .await;
    let spaces = "/v1/namespaces/team/spaces";
    let created =
        browser_request(&server, &alice, Method::POST, spaces).json(&json!({"name":"OpenOrg"}));
    body(created.send().await.unwrap(), StatusCode::CREATED).await;
    let propose = format!("{spaces}/openorg/knowledge/propose");
    let proposed =
        browser_request(&server, &alice, Method::POST, &propose).json(&batch(creation("Hidden")));
    let hidden = body(proposed.send().await.unwrap(), StatusCode::CREATED).await;
    let link = token(&hidden["short_link"]);
    let ren = sign_up_outsider(&server).await;
    let own = "/v1/namespaces/ren";
    let namespace = browser_request(&server, &ren, Method::GET, own).send();
    assert_eq!(namespace.await.unwrap().status(), StatusCode::OK);
    let unknown = format!("{own}/links/zzzzzzzz?expect=r&offer_join=true");
    let unknown = answer(
        browser_request(&server, &ren, Method::GET, &unknown)
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    let foreign = format!("{own}/links/{link}?expect=r&offer_join=true");
    let foreign = browser_request(&server, &ren, Method::GET, &foreign).send();
    assert_eq!(answer(foreign.await.unwrap()).await, unknown);
    let opened = browser_request(&server, &alice, Method::GET, &link_path(link)).send();
    let opened = opened.await.unwrap();
    assert_eq!(opened.status(), StatusCode::OK);
    assert_eq!(opened.json::<Value>().await.unwrap()["id"], hidden["id"]);
    server.stop().await;
}

fn token(short_link: &Value) -> &str {
    short_link.as_str().unwrap().rsplit_once('/').unwrap().1
}

fn link_path(token: &str) -> String {
    namespace_path(&format!("/links/{token}"))
}

async fn link_answer(
    server: &Server,
    caller: &Value,
    token: &str,
) -> (StatusCode, HeaderMap, String) {
    link_answer_query(server, caller, token, "").await
}

async fn link_answer_query(
    server: &Server,
    caller: &Value,
    token: &str,
    query: &str,
) -> (StatusCode, HeaderMap, String) {
    let path = format!("{}{query}", link_path(token));
    answer(request(server, caller, Method::GET, &path, Value::Null).await).await
}

async fn browser_link_answer(
    server: &Server,
    session: &Value,
    token: &str,
    query: &str,
) -> (StatusCode, HeaderMap, String) {
    let path = format!("{}{query}", link_path(token));
    answer(
        browser_request(server, session, Method::GET, &path)
            .send()
            .await
            .unwrap(),
    )
    .await
}

/// The status, the headers but `date`, and the body of a response.
async fn answer(response: Response) -> (StatusCode, HeaderMap, String) {
    let status = response.status();
    let mut headers = response.headers().clone();
    headers.remove(header::DATE);
    (status, headers, response.text().await.unwrap())
}

async fn assert_answers_as_unknown(server: &Server, caller: &Value, token: &str) {
    let unknown = link_answer(server, caller, "zzzzzzzz").await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(link_answer(server, caller, token).await, unknown);
}

async fn ask_sam(server: &Server, juno: &Value, harbor: &Value) -> Value {
    let sam =
        call(server, juno, "list_spaces", json!({})).await["items"][0]["caller_person_id"].clone();
    let question = json!({"space_id":server.space_id(),"to":sam,"question":"Which road?",
        "wait":false,"session_id":"sess-link"});
    call(server, harbor, "ask_question", question).await
}

/// One request of each kind, as its kind and ID.
async fn raise_each_kind(
    server: &Server,
    sam: &Value,
    juno: &Value,
    harbor: &Value,
    task: &Value,
) -> [(&'static str, String); 5] {
    let question = ask_sam(server, juno, harbor).await;
    let to =
        call(server, juno, "list_spaces", json!({})).await["items"][0]["caller_person_id"].clone();
    let approval = json!({"space_id":server.space_id(),"to":to,"action":"Deploy"});
    let approval = call(server, harbor, "ask_approval", approval).await;
    let mut proposal = creation("Guide");
    proposal["rationale"] = json!("Publish the guide");
    let proposal = submit(server, harbor, proposal).await;
    let finish = format!(
        "{}/{}/finish",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let done = json!({"state":"done","review":true,"result":{"headline":"Ready"}});
    let finished = request(server, harbor, Method::POST, &finish, done).await;
    let finished = body(finished, StatusCode::OK).await;
    let gate = request(
        server,
        sam,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(gate.status(), StatusCode::OK);
    pending_member_join(server, sam, "Newcomer").await;
    let rows = list(server, sam, &requests_path()).await;
    let join = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent_join"].is_object())
        .unwrap();
    [
        ("question", &question["id"]),
        ("approval", &approval["id"]),
        ("proposal", &proposal["id"]),
        ("result", &finished["review_request"]["id"]),
        ("approval", &join["id"]),
    ]
    .map(|(kind, id)| (kind, id.as_str().unwrap().to_owned()))
}

#[tokio::test]
async fn get_link_returns_current_entry_when_version_not_kept() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let browser = create_password_session_for(&server, "alice", DEVICE_A).await;
    let entry = create_knowledge(&server, &alice, "Guide", "Summary", "Current text").await;
    let tok = token(&entry["short_link"]);
    let path = by_key(entry["key"].as_str().unwrap());
    for latest in [1, 2] {
        let notice = format!("Version 99 isn't kept. This is version {latest}.");
        let link = list_page(&server, &alice, &link_path(tok), &[("r", "99")]).await;
        assert_eq!(link["id"], entry["id"]);
        assert_eq!(link["version"], 99);
        assert_eq!(link["latest_version"], latest);
        assert_eq!(link["notice"], notice);
        let nav =
            browser_link_answer(&server, &browser, tok, "?expect=k&offer_join=true&r=99").await;
        assert_eq!(nav.0, StatusCode::OK, "{}", nav.2);
        assert_eq!(serde_json::from_str::<Value>(&nav.2).unwrap(), link);
        let current = list_page(&server, &alice, &path, &[("r", "99")]).await;
        assert_eq!(current["id"], entry["id"]);
        assert_eq!(current["version"], latest);
        assert_eq!(current["not_kept_notice"], notice);
        if latest == 1 {
            assert_eq!(current["content"], "Current text");
            delete_knowledge(&server, &alice, &path).await;
        } else {
            assert!(current["removed"].is_object());
        }
    }
    server.stop().await;
}
