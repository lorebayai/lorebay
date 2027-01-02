use super::actions::person_id;
use super::helpers::*;
use super::relays::{ask, post_web, read_web, relay_answer, sponsor_id};

use crate::helpers::{
    DEVICE_A, Directory, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    call_error, create_password_session_for, create_space, done_result, list_page, login,
    namespace_space_path, request,
};
use crate::requests::answers::post_hold;
use crate::requests::inbox::{get_inbox, wait_for_inbox_update};
use crate::tasks::helpers::{create as create_task, space_member};

use chrono::{DateTime, Duration, Utc};
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};
use tokio::process::Command;
use uuid::Uuid;

const USERS: [(&str, &str); 2] = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];

pub(crate) async fn erase_question_field(directory: &Directory, request_id: &str, field: &str) {
    let config = directory.path().join("server.json");
    for args in [
        vec![
            "record",
            "erase",
            request_id,
            "--field",
            field,
            "--by",
            "ops",
            "--reason",
            "Remove sensitive wording",
        ],
        vec![
            "record",
            "erase",
            request_id,
            "--field",
            field,
            "--by",
            "ops",
            "--reason",
            "Remove sensitive wording",
            "--confirm",
            request_id,
        ],
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
        let out = cmd
            .env_clear()
            .arg("--config")
            .arg(&config)
            .args(&args)
            .output()
            .await
            .unwrap();
        assert!(
            out.status.success(),
            "lorebayd {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

async fn set_hold_deadline(directory: &Directory, hold_id: &str, deadline: DateTime<Utc>) {
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    let database = directory.open_database().await;
    let result = database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(Alias::new("deadline_at"), deadline.fixed_offset())
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(hold_id).unwrap()))
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(
        result.rows_affected(),
        1,
        "expected held row {hold_id} to be updated"
    );
    database.close().await.unwrap();
}

async fn ask_question_with(
    server: &Server,
    asker: &Value,
    to: &str,
    task_id: Option<&str>,
    (question, first_option): (&str, &str),
) -> Value {
    let mut body = json!({
        "to": to,
        "question": question,
        "options": [{"label": first_option}, {"label": "Other"}]
    });
    if let Some(task_id) = task_id {
        body["task_id"] = json!(task_id);
        body["wait"] = json!(true);
    }
    let path = format!("{}/requests/ask", namespace_space_path("team"));
    let res = request(server, asker, Method::POST, &path, body).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    done_result(res.json().await.unwrap())
}

async fn assert_person_words_removed(
    server: &Server,
    caller: &Value,
    (id, key, asker): (&str, &str, &str),
    (action, body): (&str, Value),
) {
    let path = format!("{}/{action}", by_key(id));
    let problem = assert_problem(
        request(server, caller, Method::POST, &path, body).await,
        StatusCode::CONFLICT,
        "request.words_removed",
    )
    .await;
    assert_eq!(problem["title"], "Question removed");
    assert_eq!(
        problem["detail"],
        format!("Question removed · {asker} needs to ask again")
    );
    let current = read(server, caller, id).await;
    assert_eq!(current["id"], id);
    assert_eq!(current["key"], key);
    assert_eq!(current["state"], "open");
    assert!(current["resolution"].is_null(), "{current}");
    assert_eq!(current["words_removed"], json!(true), "{current}");
    assert_eq!(current["decisions"], json!([]), "{current}");
    assert!(current.get("deciders").is_none(), "{current}");
}

#[tokio::test]
async fn person_answer_and_dismissal_refused_after_erasure() {
    let server = Server::configured_with_users(&USERS, |config| {
        config["release"]["web_api"] = json!(true);
    })
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_id = person_id(&server, &alice, "bob").await;

    let first = ask_question_with(&server, &alice, &bob_id, None, ("Which road?", "Coast")).await;
    let first_id = first["id"].as_str().unwrap();
    let first_key = first["key"].as_str().unwrap();
    erase_question_field(&server.directory, first_id, "prompt").await;
    assert_person_words_removed(
        &server,
        &bob,
        (first_id, first_key, "alice"),
        (
            "answer",
            json!({"option": first["words"]["options"][0]["id"]}),
        ),
    )
    .await;

    let harbor = authorize_for(&server, &alice, "Harbor").await;
    let task = create_task(&server, &harbor, "team", "Route check").await;
    let task_id = task["task_id"].as_str().unwrap();
    let second = ask_question_with(
        &server,
        &alice,
        &bob_id,
        Some(task_id),
        ("Dismiss me?", "Keep"),
    )
    .await;
    let finish = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{}/tasks/{task_id}/finish", namespace_space_path("team")),
        json!({"state": "done", "result": {"headline": "Checked"}}),
    )
    .await;
    assert_eq!(finish.status(), StatusCode::OK);
    let second_id = second["id"].as_str().unwrap();
    let second_key = second["key"].as_str().unwrap();
    erase_question_field(&server.directory, second_id, "options.1.label").await;
    assert_person_words_removed(
        &server,
        &bob,
        (second_id, second_key, "alice"),
        ("decline", json!({"reason": "No longer needed"})),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn relayed_answer_refused_with_agent_sentence() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let question = ask(
        &server,
        &harbor,
        &sponsor_id(&server, &juno).await,
        Some(&task),
    )
    .await;
    let id = question["id"].as_str().unwrap();
    let key = question["key"].as_str().unwrap();
    let current = read(&server, &sam, id).await;
    let asker = current["asker"]["name"].as_str().unwrap();
    erase_question_field(&server.directory, id, "prompt").await;
    let error = call_error(
        &server,
        &juno,
        "answer_request",
        json!({
            "request_id": id,
            "option": question["words"]["options"][0]["id"],
            "quote": "Take the coast road."
        }),
    )
    .await;
    assert_eq!(error["code"], "request.words_removed");
    assert_eq!(
        error["detail"],
        format!("Nothing was recorded. {key}'s words were removed, so {asker} needs to ask again.")
    );
    let current = read(&server, &sam, id).await;
    assert_eq!(current["state"], "open");
    assert!(current["resolution"].is_null(), "{current}");
    server.stop().await;
}

async fn assert_erased_resolved_question(
    server: &Server,
    caller: &Value,
    id: &str,
    answered: &Value,
) {
    let read_back = read(server, caller, id).await;
    assert_eq!(read_back["state"], "resolved");
    assert_eq!(read_back["resolution"]["by"]["name"], "alice");
    assert_eq!(read_back["resolution"], answered["resolution"]);
    assert_eq!(read_back["words_removed"], json!(true), "{read_back}");
    assert!(
        read_back["words"]["question"]
            .as_str()
            .is_some_and(|s| s.starts_with("Erased by the server's operator")),
        "{read_back}"
    );
    assert_eq!(read_back["decisions"], json!([]), "{read_back}");
}

#[tokio::test]
async fn decision_during_due_not_me_reopens_erased_question() {
    let (server, sam, juno, harbor, task) =
        setup_team_configured(|config| config["requests"]["undo"] = json!("60s")).await;
    let sam_web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let question = ask(
        &server,
        &harbor,
        &sponsor_id(&server, &juno).await,
        Some(&task),
    )
    .await;
    let id = question["id"].as_str().unwrap();
    let key = question["key"].as_str().unwrap();
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let asker = answered["asker"]["name"].as_str().unwrap();
    erase_question_field(&server.directory, id, "prompt").await;
    assert_erased_resolved_question(&server, &sam, id, &answered).await;

    let not_me = post_web(
        &server,
        &sam_web,
        &format!("{}/not-me", by_key(id)),
        &json!({"decision": answered["resolution"]["not_me"]["decision"], "hold": true}),
    )
    .await;
    assert_eq!(not_me.status(), StatusCode::OK);
    let hold_id = read_web(&server, &sam_web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_hold_deadline(
        &server.directory,
        &hold_id,
        Utc::now() - Duration::seconds(20),
    )
    .await;

    assert_person_words_removed(
        &server,
        &sam,
        (id, key, asker),
        (
            "answer",
            json!({"option": question["words"]["options"][0]["id"]}),
        ),
    )
    .await;
    let relayed = list_page(&server, &juno, &requests_path(), &[("view", "relayed")]).await;
    let item = relayed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["request"]["id"] == id)
        .unwrap();
    assert_eq!(item["not_me"]["state"], "voided", "{item}");
    server.stop().await;
}

fn t4_config(config: &mut Value) {
    config["release"]["web_api"] = json!(true);
    config["requests"]["undo"] = json!("60s");
}

async fn hold_first_option(
    server: &Server,
    bob_web: &Value,
    asked: &Value,
) -> (String, String, String) {
    let id = asked["id"].as_str().unwrap().to_owned();
    let key = asked["key"].as_str().unwrap().to_owned();
    post_hold(
        server,
        "team",
        bob_web,
        &id,
        json!({"option": asked["words"]["options"][0]["id"], "hold": true}),
    )
    .await
    .unwrap();
    let hold_id = read_web(server, bob_web, &id).await["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_hold_deadline(&server.directory, &hold_id, Utc::now() + Duration::hours(1)).await;
    (id, key, hold_id)
}

async fn assert_valid_reply_fence(server: &Server, dana_bearer: &str, valid_key: &str) {
    let matches_reply = |item: &Value| {
        item["kind"] == "answer"
            && item["text"]
                .as_str()
                .is_some_and(|text| text.contains("Keep valid"))
    };
    let reply_inbox = wait_for_inbox_update(
        server,
        dana_bearer,
        "/v1/namespaces/team/inbox?kind=requests",
        matches_reply,
    )
    .await
    .unwrap();
    let reply_id = reply_inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| matches_reply(item))
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let shown = get_inbox(
        server,
        dana_bearer,
        &format!("/v1/namespaces/team/inbox/{reply_id}"),
    )
    .await
    .unwrap();
    assert_eq!(shown["records"][0]["key"], valid_key);
}

#[tokio::test]
async fn erased_held_pick_expires_without_deciding() {
    let server = Server::configured_with_users(&USERS, t4_config).await;
    let dana = login(&server, TEST_USERNAME).await;
    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    create_space(&server, &dana, "Team").await;
    space_member(&server, &dana, Method::POST, "contributor").await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let task = create_task(&server, &harbor, "team", "Blocked route").await;
    let task_id = task["task_id"].as_str().unwrap();
    let bob_id = person_id(&server, &dana, "bob").await;

    let erased = ask(&server, &harbor, &json!(bob_id), Some(&task)).await;
    let (erased_id, erased_key, erased_hold_id) =
        hold_first_option(&server, &bob_web, &erased).await;

    let valid =
        ask_question_with(&server, &dana, &bob_id, None, ("Valid pick?", "Keep valid")).await;
    let (_, valid_key, valid_hold_id) = hold_first_option(&server, &bob_web, &valid).await;

    let directory = server.stop().await;
    erase_question_field(&directory, &erased_id, "options.1.label").await;
    let ref_now = Utc::now();
    set_hold_deadline(&directory, &erased_hold_id, ref_now - Duration::seconds(20)).await;
    set_hold_deadline(&directory, &valid_hold_id, ref_now - Duration::seconds(10)).await;

    let server = Server::restart_with_users_configured(directory, &USERS, t4_config).await;
    let dana = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    assert_valid_reply_fence(&server, dana["access_token"].as_str().unwrap(), &valid_key).await;

    let after = read(&server, &bob, &erased_id).await;
    assert_eq!(after["state"], "open");
    assert!(after["resolution"].is_null(), "{after}");
    assert_eq!(after["words_removed"], json!(true), "{after}");
    assert_eq!(after["decisions"], json!([]), "{after}");
    assert!(after.get("deciders").is_none(), "{after}");
    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    assert_eq!(
        read_web(&server, &bob_web, &erased_id).await["hold"]["state"],
        "taken_back"
    );
    let task_path = format!("{}/tasks/{task_id}", namespace_space_path("team"));
    assert_eq!(
        list_page(&server, &dana, &task_path, &[]).await["state"],
        "waiting"
    );

    let bob_inbox = get_inbox(
        &server,
        bob["access_token"].as_str().unwrap(),
        "/v1/namespaces/team/inbox?kind=requests",
    )
    .await
    .unwrap();
    assert!(
        !bob_inbox["items"].as_array().unwrap().iter().any(|item| {
            item["text"]
                .as_str()
                .is_some_and(|text| text.contains(&erased_key))
        }),
        "{bob_inbox}"
    );
    server.stop().await;
}
