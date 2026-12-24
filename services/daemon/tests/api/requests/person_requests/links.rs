use std::collections::HashSet;

use reqwest::header::HeaderMap;
use reqwest::{Method, Response, StatusCode, header};
use serde_json::{Value, json};

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, authorize_for, call, create_password_session_for, create_password_session_ok,
    create_space, join_agent_in_space, list, list_page, login, namespace_path,
    namespace_space_path, request, two_people, two_people_with_personal_spaces,
};
use crate::space_members::helpers::pending_member_join;
use crate::spaces::create_with_visibility;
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
    let opened = list_page(&server, &alice, &link_path(link), &[]).await;
    assert_eq!(opened["id"], hidden["id"]);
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

#[tokio::test]
async fn get_link_hides_request_of_another_org() {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let spaces = "/v1/namespaces/alice/spaces";
    let created =
        browser_request(&server, &alice, Method::POST, spaces).json(&json!({"name":"Own"}));
    body(created.send().await.unwrap(), StatusCode::CREATED).await;
    let propose = format!("{spaces}/own/knowledge/propose");
    let proposed =
        browser_request(&server, &alice, Method::POST, &propose).json(&batch(creation("Hidden")));
    let hidden = body(proposed.send().await.unwrap(), StatusCode::CREATED).await;
    let link = token(&hidden["short_link"]);
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let own = "/v1/namespaces/bob";
    let namespace = browser_request(&server, &bob, Method::GET, own).send();
    assert_eq!(namespace.await.unwrap().status(), StatusCode::OK);
    let unknown = format!("{own}/links/zzzzzzzz");
    let unknown = browser_request(&server, &bob, Method::GET, &unknown).send();
    let unknown = answer(unknown.await.unwrap()).await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    let foreign = format!("{own}/links/{link}");
    let foreign = browser_request(&server, &bob, Method::GET, &foreign).send();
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
    answer(request(server, caller, Method::GET, &link_path(token), Value::Null).await).await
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
