use chrono::DateTime;
use reqwest::{Method, StatusCode};
use sea_orm::{ConnectionTrait, DbBackend};
use serde_json::{Value, json};

use super::helpers::{body, read, requests_path};
use crate::helpers::{
    REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    authorize_for_client_with, call, call_error, create_space, list_page, login, namespace_path,
    request, two_people,
};
use crate::idempotency::{replay, send};
use crate::tasks::helpers::{create as create_task, space_member, tasks_path};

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
async fn ask_approval_links_into_inbox_when_space_pages_are_off() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let off = |config: &mut Value| config["release"]["space_pages"] = json!(false);
    let server = Server::configured_with_users(&users, off).await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let input = json!({"space_id":server.space_id(),"to":to,"action":"Deploy"});
    let asked = call(&server, &agent, "ask_approval", input).await;
    let id = asked["id"].as_str().unwrap();
    let team_id = server.namespace_id(None, "team").await;
    let link = format!("/inbox?namespace={team_id}&request={id}");
    assert!(
        asked["address"].as_str().unwrap().contains(&link),
        "{asked}"
    );
    let path = format!("{}/{id}/decline", requests_path());
    let relayed = json!({"quote":"No."});
    let response = request(&server, &agent, Method::POST, &path, relayed).await;
    let refused = assert_problem(response, StatusCode::FORBIDDEN, "request.not_decider").await;
    let words = refused["detail"].as_str().unwrap();
    assert!(
        words.contains(&link) && !words.contains("/requests/R-"),
        "{words}"
    );
    assert!(!asked["say"].as_str().unwrap().contains(&link), "{asked}");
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
async fn propose_knowledge_gives_no_sentence_or_address_to_shared_channel() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &bob, REDIRECT_URI, Some(true)).await;
    let task = create_task(&server, &bot.tokens, "team", "Improve guide").await;
    let mut input = super::helpers::creation("New guide");
    input["task_id"] = task["task_id"].clone();
    input["rationale"] = json!("Improve the guide");
    let proposed = call(&server, &bot.tokens, "propose_knowledge", input).await;
    assert_eq!(proposed["waits_on"]["name"], "alice", "{proposed}");
    assert!(proposed["key"].is_string(), "{proposed}");
    let worded = !proposed["say"].is_null() || !proposed["address"].is_null();
    assert!(!worded, "{proposed}");
    server.stop().await;
}

#[tokio::test]
async fn review_ask_gives_no_sentence_or_address_to_shared_channel() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &alice, REDIRECT_URI, Some(true)).await;
    let done = json!({"state":"done","result":{"headline":"Done"}});
    let mut reviewed = done.clone();
    reviewed["reviewer"] = json!("bob");
    let later = (done, Some(("review", json!({"reviewer":"bob"}))));
    for (finish, ask_later) in [(reviewed, None), later] {
        let task = create_task(&server, &bot.tokens, "team", "Ship guide").await;
        let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
        let mut asked = (format!("{path}/finish"), finish);
        if let Some((action, input)) = ask_later {
            let response = request(&server, &bot.tokens, Method::POST, &asked.0, asked.1).await;
            body(response, StatusCode::OK).await;
            asked = (format!("{path}/{action}"), input);
        }
        let response = request(&server, &bot.tokens, Method::POST, &asked.0, asked.1).await;
        let answer = body(response, StatusCode::OK).await;
        let worded = !answer["say"].is_null() || !answer["address"].is_null();
        assert!(!worded, "{answer}");
    }
    let agent = authorize_for(&server, &alice, "Asker").await;
    let task = create_task(&server, &agent, "team", "Ship notes").await;
    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/{id}/finish", tasks_path());
    let finish = json!({"state":"done","reviewer":"bob","result":{"headline":"Done"}});
    let response = request(&server, &agent, Method::POST, &path, finish).await;
    let answer = body(response, StatusCode::OK).await;
    let worded = answer["say"].is_string() && answer["address"].is_string();
    assert!(worded, "{answer}");
    server.stop().await;
}

#[tokio::test]
async fn review_ask_is_refused_when_sign_in_ends_during_its_write() {
    let ended = "ended_at = created_at, end_reason = 'refresh_reused'";
    let refused = finish_for_review_while_sign_in_is_set(ended).await;
    assert_eq!(refused["code"], "agent_sign_in.ended", "{refused}");
}

#[tokio::test]
async fn review_ask_is_not_found_when_sign_in_lapses_during_its_write() {
    let refused = finish_for_review_while_sign_in_is_set("refresh_expires_at = created_at").await;
    assert_eq!(refused["code"], "not_found.generic", "{refused}");
    let detail = "It doesn't exist or you don't have access.";
    assert_eq!(refused["detail"], detail, "{refused}");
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

#[tokio::test]
async fn get_request_gives_no_question_sentence_to_shared_channel() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &alice, REDIRECT_URI, Some(true)).await;
    let to = person_id(&server, &alice, "alice").await;
    let input = json!({"space_id":server.space_id(),"to":to,"question":"Which?","wait":false});
    let asked = call(&server, &bot.tokens, "ask_question", input).await;
    let id = json!({"request_id":asked["id"]});
    let read = call(&server, &bot.tokens, "get_request", id.clone()).await;
    assert_eq!(read["status"], "pending", "{read}");
    assert!(read["say"].is_null(), "{read}");
    let agent = authorize_for(&server, &alice, "Asker").await;
    let read = call(&server, &agent, "get_request", id).await;
    let say = "This Question asks alice; only alice's own words answer it.";
    assert_eq!(read["say"], say, "{read}");
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_gives_link_again_when_ask_is_repeated() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let input = json!({"to":person_id(&server, &alice, "alice").await,"action":"Deploy"});
    let path = format!("{}/ask-approval", requests_path());
    let ask = (input.clone(), None);
    let call = (Method::POST, path.as_str());
    let (asked, key) = replay(&server, &agent, call, ask, StatusCode::CREATED).await;
    let again = send(&server, &agent, (Method::POST, &path, &key), input).await;
    let again = again.json::<Value>().await.unwrap();
    assert!(asked["say"].is_string(), "{asked}");
    assert_eq!(again["say"], asked["say"]);
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_repeat_gives_no_link_when_request_is_in_inbox() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let input = json!({"to":person_id(&server, &bob, "bob").await,"action":"Deploy"});
    let path = format!("{}/ask-approval", requests_path());
    let ask = (input.clone(), None);
    let call = (Method::POST, path.as_str());
    let (asked, key) = replay(&server, &agent, call, ask, StatusCode::CREATED).await;
    let again = send(&server, &agent, (Method::POST, &path, &key), input).await;
    let again = again.json::<Value>().await.unwrap();
    assert_eq!(
        again["say"],
        format!(
            "Only bob's click on Approve counts. Don't do it until Lorebay says {} was approved.",
            asked["key"].as_str().unwrap()
        )
    );
    server.stop().await;
}

#[tokio::test]
async fn ask_question_names_no_inbox_when_server_has_no_web_process() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let off = |config: &mut Value| {
        config.as_object_mut().unwrap().remove("web_process_url");
    };
    let server = Server::configured_with_users(&users, off).await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let question = json!({"to":to,"question":"Which region?"});
    let asked = ask_words(&server, &agent, "ask", question).await;
    let say = asked["say"].as_str().unwrap();
    assert!(!say.contains("Inbox"), "{say}");
    server.stop().await;
}

#[tokio::test]
async fn decline_request_repeat_gives_no_link_when_approval_is_open_again() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &alice, "alice").await;
    let input = json!({"space_id":server.space_id(),"to":to,"action":"Deploy"});
    let asked = call(&server, &agent, "ask_approval", input).await;
    let id = asked["id"].as_str().unwrap();
    let path = format!("{}/{id}/decline", requests_path());
    let relayed = json!({"quote":"No."});
    let decline = (Method::POST, path.as_str());
    let sent = (relayed.clone(), None);
    let (_, key) = replay(&server, &agent, decline, sent, StatusCode::OK).await;
    let declined = read(&server, &alice, id).await;
    let not_me = format!("{}/{id}/not-me", requests_path());
    let taken = json!({"decision":declined["resolution"]["not_me"]["decision"]});
    let response = request(&server, &alice, Method::POST, &not_me, taken).await;
    body(response, StatusCode::OK).await;
    let again = send(&server, &agent, (Method::POST, &path, &key), relayed).await;
    let again = body(again, StatusCode::OK).await;
    assert_eq!(again["status"], "pending");
    assert_eq!(again["say"], Value::Null);
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one HTTP request journey includes its required refusals and readback"
)]
async fn questions_and_approvals_replay_answers_and_return_pickup_receipts() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let path = requests_path();
    let input = json!({"to":to,"question":"Which region?", "options":[{"label":"West"},{"label":"East","recommended":true}], "why":"Deployment region", "meanwhile":"Read the deployment guide", "if_no_answer":{"text":"Keep paused","by":"2030-01-01T00:00:00.000Z"}});
    let (asked, _) = replay(
        &server,
        &agent,
        (Method::POST, &format!("{path}/ask")),
        (
            input.clone(),
            Some(json!({"to":to,"question":"Changed question"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(asked["outcome"], "done");
    let address = asked["address"].as_str().unwrap();
    assert!(address.ends_with("/requests/R-1"), "{address}");
    assert_eq!(asked["words"]["options"][0]["label"], "East");
    assert_eq!(asked["receipts"]["picked_up_at"], Value::Null);
    let id = asked["id"].as_str().unwrap();
    let read = list_page(&server, &bob, &format!("{path}/{id}"), &[]).await;
    assert_eq!(read["decisions"][0]["operation"], "answer_request");
    assert_eq!(
        read["decisions"][0]["required_parts"],
        json!([{"one_of":["option","text"]}])
    );
    let waiting = list_page(&server, &bob, &namespace_path("/requests"), &[]).await;
    assert_eq!(waiting["head"]["by_verb"]["answer"], 1);
    assert!(waiting["also_decide"].as_array().unwrap().is_empty());
    approval_flow(&server, &agent, &bob, &to).await;
    let (answered, _) = replay(
        &server,
        &bob,
        (Method::POST, &format!("{path}/{id}/answer")),
        (json!({"option":asked["words"]["options"][0]["id"]}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(answered["resolution"]["outcome"], "East");
    assert!(
        answered["resolution"]["channel"]
            .as_str()
            .unwrap()
            .starts_with("CLI, ")
    );
    let picked_up = list_page(&server, &agent, &format!("{path}/{id}"), &[]).await;
    assert!(picked_up["receipts"]["picked_up_at"].is_string());
    let namespace = list_page(
        &server,
        &agent,
        &format!("{}/{id}", namespace_path("/requests")),
        &[],
    )
    .await;
    assert_eq!(namespace["receipts"], picked_up["receipts"]);
    let (fresh, _) = replay(
        &server,
        &agent,
        (Method::POST, &format!("{path}/ask")),
        (input.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    let fresh_id = fresh["id"].as_str().unwrap();
    body(
        request(
            &server,
            &bob,
            Method::POST,
            &format!("{path}/{fresh_id}/answer"),
            json!({"text":"West"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let namespace = list_page(
        &server,
        &agent,
        &format!("{}/{fresh_id}", namespace_path("/requests")),
        &[],
    )
    .await;
    assert!(namespace["receipts"]["picked_up_at"].is_string());

    ask_refusals(&server, &alice, &agent, &to).await;
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one HTTP request journey includes its required refusals and readback"
)]
async fn request_actions_clean_text_and_preserve_refusal_order_with_keys() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let path = requests_path();
    let secret = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJ";
    let cleaned = body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{path}/ask"),
            json!({"to":to,"question":format!("Where? {secret}\u{200b}")}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert!(
        cleaned["words"]["question"]
            .as_str()
            .unwrap()
            .contains("[secret removed by Lorebay]")
    );
    assert!(!cleaned.to_string().contains(secret));
    assert!(
        cleaned["removed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line.as_str().unwrap().contains("Hidden text removed"))
    );
    let alice_id = person_id(&server, &alice, "alice").await;
    let defaulted = body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{path}/ask"),
            json!({"question":"Defaults to sponsor"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(defaulted["waits_on"]["id"], alice_id);
    let missing_to = assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &format!("{path}/ask"),
            json!({"question":"Missing person"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(missing_to["errors"][0]["field"], "to");
    for input in [
        json!({"to":null,"question":"Null person"}),
        json!({"to":to,"question":"\u{200b}"}),
        json!({"to":to,"question":"Which?","options":[{"label":"East"},{"label":"E\u{200b}ast"}]}),
        json!({"to":to,"question":"Which?","options":null}),
        json!({"to":to,"question":"Which?","wait":null}),
        json!({"to":to,"question":"Which?","options":[{"label":"East","recommended":null}]}),
    ] {
        assert_problem(
            request(&server, &agent, Method::POST, &format!("{path}/ask"), input).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let too_long = assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{path}/ask"),
            json!({"to":to,"question":"x".repeat(20_001)}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(too_long["errors"][0]["field"], "question");
    assert!(
        too_long["errors"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("20,001 characters; the limit is 20,000")
    );
    let document = server
        .client
        .get(format!(
            "http://{}/openapi.json",
            server.internal_listen_address
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let schemas = &document["components"]["schemas"];
    for (schema, field, kind) in [
        ("QuestionBody", "to", "string"),
        ("QuestionBody", "options", "array"),
        ("QuestionBody", "wait", "boolean"),
        ("AskQuestionOption", "recommended", "boolean"),
        ("ApprovalBody", "to", "string"),
        ("ApprovalBody", "values", "array"),
    ] {
        assert_eq!(schemas[schema]["properties"][field]["type"], kind);
        assert!(
            !schemas[schema]["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
    assert_eq!(
        schemas["PersonRequestEntryResponse"]["properties"]["key"]["type"],
        json!(["string", "null"])
    );
    assert!(
        schemas["PersonRequestEntryResponse"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("key"))
    );
    keyed_refusal_order(&server, &alice, &agent).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{path}/ask-approval"),
            json!({"to":to,"action":"Deploy","values":null}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let id = cleaned["id"].as_str().unwrap();
    let answer = body(
        request(
            &server,
            &bob,
            Method::POST,
            &format!("{path}/{id}/answer"),
            json!({"text":"x".repeat(20_000)}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        answer["resolution"]["outcome"].as_str().unwrap().len(),
        20_000
    );
    space_member(&server, &alice, Method::PATCH, "viewer").await;
    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &format!("{path}/{id}/answer"),
            json!({"text":"Viewer answer"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one request lifecycle includes its required refusals and readback"
)]
async fn approval_flow(server: &Server, agent: &Value, bob: &Value, to: &str) {
    let path = requests_path();
    let task = create_task(server, agent, "team", "Deploy result").await;
    for (decision, input) in [
        ("approve", json!({})),
        ("decline", json!({"reason":"Keep it paused"})),
        ("decline", json!({})),
    ] {
        let mut ask = json!({"to":to,"action":"Deploy", "values":[{"name":"Environment","value":"Production"}]});
        if decision == "approve" {
            ask["task_id"] = task["task_id"].clone();
        }
        let (asked, _) = replay(
            server,
            agent,
            (Method::POST, &format!("{path}/ask-approval")),
            (ask, None),
            StatusCode::CREATED,
        )
        .await;
        let id = asked["id"].as_str().unwrap();
        let read = list_page(server, bob, &format!("{path}/{id}"), &[]).await;
        assert_eq!(read["decisions"][0]["operation"], "approve_request");
        assert_eq!(read["words"]["values"][0]["name"], "Environment");
        if decision == "approve" {
            let waiting = list_page(
                server,
                bob,
                &namespace_path("/requests"),
                &[("view", "waiting")],
            )
            .await;
            assert_eq!(waiting["head"]["by_verb"]["answer"], 1);
            assert_eq!(waiting["head"]["by_verb"]["approve"], 1);
            assert_eq!(waiting["head"]["blocking"], 1);
            for kind in ["question", "approval"] {
                let filtered = list_page(
                    server,
                    bob,
                    &namespace_path("/requests"),
                    &[("view", "waiting"), ("kind", kind)],
                )
                .await;
                let items = filtered["items"].as_array().unwrap();
                assert_eq!(items.len(), 1);
                assert_eq!(items[0]["kind"], kind);
                assert_eq!(items[0]["blocking"], kind == "approval");
            }
        }
        if decision == "decline" {
            for reason in ["\u{200b}".to_owned(), "x".repeat(2_001)] {
                assert_problem(
                    request(
                        server,
                        bob,
                        Method::POST,
                        &format!("{path}/{id}/decline"),
                        json!({"reason":reason}),
                    )
                    .await,
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation.failed",
                )
                .await;
            }
        }
        let decide = format!("{path}/{id}/{decision}");
        let decided = if decision == "approve" {
            let clicked = server.browser_post("bob", &decide, &input).await;
            body(clicked, StatusCode::OK).await
        } else {
            let decline = (Method::POST, decide.as_str());
            replay(server, bob, decline, (input, None), StatusCode::OK)
                .await
                .0
        };
        assert_eq!(
            decided["resolution"]["decision"],
            format!("{decision}_request")
        );
        let picked_up = call(server, agent, "get_request", json!({"request_id":id})).await;
        assert!(picked_up["receipts"]["picked_up_at"].is_string());
    }
}

async fn ask_refusals(server: &Server, alice: &Value, agent: &Value, to: &str) {
    let path = requests_path();
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{path}/ask-approval"),
            json!({"to":to,"action":"Deploy"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "task.agent_only",
    )
    .await;
    assert_problem(
        request(
            server,
            agent,
            Method::POST,
            &format!("{path}/R-1/answer"),
            json!({"text":"Wrong caller"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

async fn keyed_refusal_order(server: &Server, person: &Value, agent: &Value) {
    let path = requests_path();
    for (caller, suffix, input, status, code) in [
        (
            agent,
            "R-999/answer",
            json!({"wrong":"body"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            person,
            "ask-approval",
            json!({"wrong":"body"}),
            StatusCode::FORBIDDEN,
            "task.agent_only",
        ),
        (
            person,
            "R-999/answer",
            json!({"option":"not-a-uuid"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            person,
            "R-999/answer",
            json!({"option":uuid::Uuid::now_v7(),"text":"Both"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
    ] {
        for keyed in [false, true] {
            let response = if keyed {
                send(
                    server,
                    caller,
                    (
                        Method::POST,
                        &format!("{path}/{suffix}"),
                        &uuid::Uuid::now_v7().to_string(),
                    ),
                    input.clone(),
                )
                .await
            } else {
                request(
                    server,
                    caller,
                    Method::POST,
                    &format!("{path}/{suffix}"),
                    input.clone(),
                )
                .await
            };
            assert_problem(response, status, code).await;
        }
    }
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

#[tokio::test]
async fn ask_says_no_agent_brings_it_when_persons_sign_in_expired() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let off = |config: &mut Value| config["release"]["inbox"] = json!(false);
    let server = Server::configured_with_users(&users, off).await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let asker = authorize_for(&server, &alice, "Asker").await;
    let client = server.register_client("Poster").await;
    // A tool that posts still brings its person's notices.
    let poster = authorize_for_client_with(&server, &client, &bob, REDIRECT_URI, Some(true)).await;
    let to = person_id(&server, &bob, "bob").await;
    let question = json!({"to":to,"question":"Which region?"});
    let asked = ask_words(&server, &asker, "ask", question).await;
    let say = asked["say"].as_str().unwrap();
    assert!(say.contains("bob's agent brings it"), "{say}");

    server
        .set_timestamp_by_hash(
            ("agent_sign_in", "refresh_token_hash", "refresh_expires_at"),
            poster.tokens["refresh_token"].as_str().unwrap(),
            DateTime::UNIX_EPOCH.fixed_offset(),
        )
        .await;
    let question = json!({"to":to,"question":"Which day?"});
    let asked = ask_words(&server, &asker, "ask", question).await;
    let say = asked["say"].as_str().unwrap();
    assert!(say.contains("no agent of bob's here brings it"), "{say}");
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one HTTP request journey includes its required refusals and readback"
)]
async fn request_waiting_words_without_inbox_follow_connected_agents() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["release"]["inbox"] = json!(false),
    )
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    space_member(&server, &alice, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    let asker = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let own = person_id(&server, &alice, "alice").await;
    let false_urgent = ask_words(
        &server,
        &asker,
        "ask",
        json!({"to":to,"question":"Which region?"}),
    )
    .await;
    let space = format!("{}/team/team", server.public_url.trim_end_matches('/'));
    let at = |key: &Value| format!("{space}/requests/{}", key.as_str().unwrap());
    assert_eq!(
        false_urgent["say"],
        format!(
            "{} is waiting on bob, and no agent of bob's here brings it. Tell bob, who reads it at {}.",
            false_urgent["key"].as_str().unwrap(),
            at(&false_urgent["key"])
        )
    );
    let own_question = ask_words(
        &server,
        &asker,
        "ask",
        json!({"to":own,"question":"Your region?"}),
    )
    .await;
    assert!(own_question["say"].is_null());
    let creation = |name| {
        let mut proposal = super::helpers::creation(name);
        proposal["rationale"] = json!("Improve the guide");
        proposal
    };
    let own_proposal = super::helpers::submit(&server, &asker, creation("First proposal")).await;
    assert!(own_proposal["say"].is_null());
    let false_look = super::helpers::submit(&server, &asker, creation("Second proposal")).await;
    assert_eq!(
        false_look["say"],
        format!(
            "{} waits for bob to look at {}.",
            false_look["key"].as_str().unwrap(),
            at(&false_look["key"])
        )
    );
    authorize_for(&server, &bob, "Responder").await;
    let true_urgent = ask_words(
        &server,
        &asker,
        "ask-approval",
        json!({"to":to,"action":"Deploy"}),
    )
    .await;
    assert_eq!(
        true_urgent["say"],
        format!(
            "{key} is waiting on bob; bob's agent brings it at its next session start. To reach bob sooner, tell bob, or have bob ask their agent. Only bob's click on Approve at {link} counts. Don't do it until Lorebay says {key} was approved.",
            key = true_urgent["key"].as_str().unwrap(),
            link = at(&true_urgent["key"])
        )
    );
    super::helpers::submit(&server, &asker, creation("Third proposal")).await;
    let true_look = super::helpers::submit(&server, &asker, creation("Fourth proposal")).await;
    assert_eq!(
        true_look["say"],
        format!(
            "{} waits for bob to look; bob's agent gives it at its next session start.",
            true_look["key"].as_str().unwrap()
        )
    );
    let agents = list_page(&server, &bob, &namespace_path("/agents"), &[]).await;
    let responder_id = agents["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["name"] == "Responder")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    body(
        request(
            &server,
            &bob,
            Method::POST,
            &namespace_path(&format!("/agents/{responder_id}/disconnect")),
            json!({"confirm":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let ended = ask_words(
        &server,
        &asker,
        "ask",
        json!({"to":to,"question":"After disconnect?"}),
    )
    .await;
    assert!(
        ended["say"]
            .as_str()
            .unwrap()
            .contains("no agent of bob's here brings it")
    );
    server.stop().await;
}

#[tokio::test]
async fn task_result_changes_stale_requests_through_http_reads() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &alice, "alice").await;
    let task = create_task(&server, &agent, "team", "Versioned task").await;
    let asked = ask_words(
        &server,
        &agent,
        "ask",
        json!({"to":to,"question":"Which result?", "task_id":task["task_id"]}),
    )
    .await;
    call(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"],"result":{"headline":"First result"}}),
    )
    .await;
    let id = asked["id"].as_str().unwrap();
    assert_eq!(
        list_page(&server, &alice, &format!("{}/{id}", requests_path()), &[]).await["status"],
        "pending"
    );
    call(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"],"result":{"headline":"Newer result"}}),
    )
    .await;
    let read = list_page(&server, &alice, &format!("{}/{id}", requests_path()), &[]).await;
    assert_eq!(read["status"], "stale");
    assert_eq!(read["decisions"], json!([]));
    assert!(read["resolution"].is_null());
    let error = assert_problem(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/{id}/answer", requests_path()),
            json!({"text":"Late answer"}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_stale",
    )
    .await;
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("T-1's result is at v2")
    );
    server.stop().await;
}

#[tokio::test]
async fn ask_answers_say_request_is_in_inbox_and_who_can_answer_it() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    space_member(&server, &alice, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    let asker = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &bob, "bob").await;
    let question = json!({"to":to,"question":"Which region?"});
    let question = ask_words(&server, &asker, "ask", question).await;
    let approval = json!({"to":to,"action":"Deploy"});
    let approval = ask_words(&server, &asker, "ask-approval", approval).await;
    let task = create_task(&server, &asker, "team", "Ship").await;
    let task_id = task["task_id"].as_str().unwrap();
    let path = format!("{}/{task_id}/finish", tasks_path());
    let done = json!({"state":"done","review":true,"reviewer":to,"result":{"headline":"Done"}});
    let done = request(&server, &asker, Method::POST, &path, done).await;
    let done = body(done, StatusCode::OK).await;

    let space = format!("{}/team/team", server.public_url.trim_end_matches('/'));
    let [asked, gated, review] = [
        &question["key"],
        &approval["key"],
        &done["review_request"]["key"],
    ]
    .map(|key| key.as_str().unwrap());
    let share = "Share its address only if your person asks.";
    for (answer, key, rest) in [
        (
            &question,
            asked,
            format!("Only bob's own words answer it. {share}"),
        ),
        (
            &approval,
            gated,
            format!(
                "Only bob can decide it. {share} Only bob's click on Approve counts. Don't do it until Lorebay says {gated} was approved."
            ),
        ),
        (&done, review, share.to_owned()),
    ] {
        assert_eq!(
            answer["say"],
            format!("{key} is in bob's Inbox; you don't need to send anything. {rest}")
        );
        assert_eq!(answer["address"], format!("{space}/requests/{key}"));
    }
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
