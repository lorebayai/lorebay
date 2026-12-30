use reqwest::{Method, StatusCode};
use sea_orm::{ConnectionTrait, DbBackend};
use serde_json::{Value, json};

use super::helpers::{body, requests_path};
use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, call,
    call_error, create_space, list_page, namespace_path, request, two_people,
};

use crate::tasks::helpers::{create as create_task, space_member};

#[tokio::test]
async fn ask_approval_is_refused_when_server_has_no_web_process() {
    let server = Server::configured(|config| {
        config.as_object_mut().unwrap().remove("web_process_url");
    })
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &alice, "alice").await;
    let path = format!("{}/ask-approval", requests_path());
    let input = json!({"to":to,"action":"Deploy"});
    assert_problem(
        request(&server, &agent, Method::POST, &path, input).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let left = list_page(&server, &alice, &requests_path(), &[]).await;
    assert_eq!(left["items"], json!([]));
    let path = format!("{}/ask", requests_path());
    let question = json!({"to":to,"question":"Which region?"});
    let asked = request(&server, &agent, Method::POST, &path, question).await;
    assert_eq!(asked.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_gives_no_sentence_or_address_to_shared_channel() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &alice, REDIRECT_URI, Some(true)).await;
    let to = person_id(&server, &alice, "alice").await;
    let input = json!({"space_id":server.space_id(),"to":to,"action":"Deploy"});
    let asked = call(&server, &bot.tokens, "ask_approval", input).await;
    assert_eq!(asked["status"], "pending", "{asked}");
    let worded = !asked["say"].is_null() || !asked["address"].is_null();
    assert!(!worded, "{asked}");
    server.stop().await;
}

#[tokio::test]
async fn review_ask_is_refused_when_sign_in_ends_during_its_write() {
    let ended = "ended_at = created_at, end_reason = 'refresh_reused'";
    let refused = finish_for_review_while_sign_in_is_set(ended).await;
    assert_eq!(refused["code"], "agent_sign_in.ended", "{refused}");
}

/// Changes the agent's sign-in inside the write that raises the review, after the call is admitted.
#[expect(clippy::disallowed_methods, reason = "SeaQuery has no trigger builder")]
async fn finish_for_review_while_sign_in_is_set(assignments: &str) -> Value {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let task = create_task(&server, &agent, "team", "Ship notes").await;
    let database = server.directory.open_database().await;
    let update = format!("UPDATE agent_sign_in SET {assignments};");
    let trigger = if database.get_database_backend() == DbBackend::Postgres {
        format!(
            "CREATE FUNCTION set_sign_in() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN {update} RETURN NEW; END; $$;
            CREATE TRIGGER set_sign_in AFTER INSERT ON space_person_request
            FOR EACH ROW EXECUTE FUNCTION set_sign_in()"
        )
    } else {
        format!(
            "CREATE TRIGGER set_sign_in AFTER INSERT ON space_person_request BEGIN {update} END"
        )
    };
    database.execute_unprepared(&trigger).await.unwrap();
    let mut finish = json!({"task_id":task["task_id"],"state":"done"});
    finish["reviewer"] = json!(person_id(&server, &alice, "bob").await);
    finish["result"] = json!({"headline":"Done"});
    let refused = call_error(&server, &agent, "finish_task", finish).await;
    server.stop().await;
    refused
}

pub(super) async fn person_id(server: &Server, tokens: &Value, username: &str) -> String {
    list_page(server, tokens, &namespace_path("/people"), &[]).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == username)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(super) async fn ask_words(
    server: &Server,
    caller: &Value,
    suffix: &str,
    input: Value,
) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/{suffix}", requests_path()),
            input,
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}
