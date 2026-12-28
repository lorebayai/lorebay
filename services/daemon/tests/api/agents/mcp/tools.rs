use crate::claim_renewals::setup_two_agents_in_sign_in;
use crate::helpers::Server;
use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::helpers::join_agent_in_space;
use crate::helpers::named_agent_id;
use crate::helpers::{
    ACCEPT_TYPES, DEVICE_A, NEWEST_VERSION, REDIRECT_URI, TEST_USERNAME, VERSION_HEADER,
    agent_path, assert_invalid_cursor_times, assert_problem, authorize_for, call, call_error,
    call_version, confirm_agent_join, connect_personal_agent, create_password_session_ok,
    create_space, create_space_with_slug, exchange_client_with, initialize, invoke, invoke_at,
    list_page, list_response, login, mcp_call, mcp_path_for, namespace_path, namespace_space_path,
    request, request_body, task_key, two_people, two_people_with_personal_spaces, without_marks,
};
use crate::spaces::create_with_visibility;
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

mod agent_files;
mod body_errors;
mod filters;
mod idempotency;
mod knowledge;
mod links;
mod others_work;
mod people;
mod person_requests;
mod personal_context;
mod task_lifecycle;
mod task_review;
mod update;

const RULE_AGENT_ENDING: &str = "Follow this Rule. When it conflicts with what a person asks you, ask that person before acting.";

#[tokio::test]
async fn call_start_task_fails_with_error_result_when_argument_is_unknown() {
    let (server, person, agent) = tasks::setup().await;
    let malformed = (StatusCode::BAD_REQUEST, "validation.malformed");
    let failed = (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed");
    for (body, (status, code)) in [
        (
            json!({"title":"Valid", "unknown":"do not echo this"}),
            malformed,
        ),
        (json!({"title":""}), failed),
        (json!({"title":"   "}), failed),
        (json!({"title":"x".repeat(201)}), failed),
        (json!({"title":false}), malformed),
        (json!({}), malformed),
    ] {
        let mut arguments = body.clone();
        arguments["space_id"] = json!(server.space_id());
        let error = call_error(&server, &agent, "start_task", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        let response = request(&server, &agent, Method::POST, &tasks_path(), body.clone()).await;
        let problem = assert_problem(response, status, code).await;
        if body["title"]
            .as_str()
            .is_some_and(|title| title.len() == 201)
        {
            let detail = error["errors"][0]["detail"].as_str().unwrap();
            assert!(detail.contains("201") && detail.contains("200"), "{error}");
        }
        if status == StatusCode::UNPROCESSABLE_ENTITY {
            assert_eq!(problem["errors"], error["errors"]);
        } else {
            assert!(!error["errors"].as_array().unwrap().is_empty());
        }
        assert!(!error.to_string().contains("do not echo this"));
    }
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn call_list_spaces_returns_spaces_with_capped_role() {
    let (server, person, agent) = tasks::setup().await;
    create_space(&server, &person, "Second").await;
    create_space(&server, &person, "Third").await;
    join_agent_in_space(&server, &person, &agent, "second", "Research agent").await;
    join_agent_in_space(&server, &person, &agent, "third", "Research agent").await;
    let mut rows = Vec::new();
    let mut arguments = json!({"limit":1, "visibility":"open"});
    loop {
        let page = call(&server, &agent, "list_spaces", arguments.clone()).await;
        let mut query = vec![("limit", "1"), ("visibility", "open")];
        if let Some(cursor) = arguments["cursor"].as_str() {
            query.push(("cursor", cursor));
        }
        let mut web = list_page(&server, &agent, &namespace_path("/spaces"), &query).await;
        let caller_id = page["items"][0]["caller_person_id"].as_str().unwrap();
        assert!(uuid::Uuid::parse_str(caller_id).is_ok());
        for item in web["items"].as_array_mut().unwrap() {
            item["caller_person_id"] = json!(caller_id);
            item.as_object_mut().unwrap().remove("member_preview");
            item.as_object_mut().unwrap().remove("joined_at");
        }
        assert_eq!(
            (&page["items"], &page["next_cursor"]),
            (&without_marks(web["items"].clone()), &web["next_cursor"])
        );
        let mut space = call(
            &server,
            &agent,
            "get_space",
            json!({"space_id":page["items"][0]["id"]}),
        )
        .await;
        let context = space
            .as_object_mut()
            .unwrap()
            .remove("space_context")
            .unwrap();
        assert_eq!(context["space_id"], page["items"][0]["id"]);
        assert_eq!(space, page["items"][0]);
        assert_eq!(page["items"][0]["role"], "contributor");
        assert_eq!(page["items"][0]["caller_person"], "alice");
        rows.push(page["items"][0]["slug"].clone());
        if let Some(cursor) = page["next_cursor"].as_str() {
            assert_ne!(arguments["cursor"], cursor);
            arguments["cursor"] = json!(cursor);
        } else {
            break;
        }
        assert!(rows.len() < 3);
    }
    assert_eq!(rows.len(), 3);
    assert_eq!(rows, vec![json!("second"), json!("team"), json!("third")]);
    assert_list_spaces_q(&server, &person, &agent).await;
    assert_space_cursor_isolation(&server, &person, &agent).await;
    assert_agent_creation(&server, &person, &agent).await;
    assert_list_spaces_invalid_arguments(&server, &agent).await;
    assert_get_space(&server, &person, &agent).await;
    server.stop().await;
}

async fn assert_get_space(server: &Server, person: &Value, agent: &Value) {
    let private = create_with_visibility(server, person, "Private space", "private").await;
    for id in [
        private["id"].as_str().unwrap(),
        "team",
        &uuid::Uuid::now_v7().to_string(),
    ] {
        assert_eq!(
            call_error(server, agent, "get_space", json!({"space_id":id})).await["code"],
            "not_found.generic"
        );
    }
    let bad = call_error(server, agent, "get_space", json!({"space_id":false})).await;
    assert_eq!(bad["code"], "validation.failed");
    assert!(!bad["errors"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn call_list_members_returns_grouped_members_with_filters_and_refusals() {
    use crate::space_members::helpers::{add, change, members_path, pending_agent, setup};
    let (server, person) = setup().await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    add(&server, &person, "bob", "viewer").await;
    let bob = login(&server, "bob").await;
    let viewer = authorize_for(&server, &bob, "Viewer agent").await;
    let space = list_page(&server, &person, &namespace_space_path("team"), &[]).await;
    let space_id = space["id"].as_str().unwrap();
    pending_agent(&server, &person, "Waiting agent").await;
    let web = without_marks(list_page(&server, &person, &members_path(), &[]).await);
    for caller in [&agent, &viewer] {
        let mut members = call(
            &server,
            caller,
            "list_members",
            json!({"space_id":space_id}),
        )
        .await;
        members.as_object_mut().unwrap().remove("arrived");
        assert_eq!(members, web);
        assert_eq!(
            call(&server, caller, "get_space", json!({"space_id":space_id})).await["role"],
            if caller == &viewer {
                "viewer"
            } else {
                "contributor"
            }
        );
    }
    let cursor = assert_member_pages(&server, &viewer, space_id, &web).await;
    assert_member_filters(&server, &person, &viewer, space_id).await;
    assert_member_refusals(&server, &person, (&agent, &viewer), space_id, &cursor).await;
    change(&server, &person, "bob", "contributor").await;
    let response = request(
        &server,
        &person,
        Method::DELETE,
        &format!("{}/bob", members_path()),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let former = call(
        &server,
        &agent,
        "list_members",
        json!({"space_id":space_id,"former":true}),
    )
    .await;
    assert_eq!(
        former,
        without_marks(list_page(&server, &person, &members_path(), &[("former", "true")]).await)
    );
    assert_eq!(former["items"][0]["person"]["username"], "bob");
    server.stop().await;
}

async fn assert_member_pages(
    server: &Server,
    viewer: &Value,
    space_id: &str,
    web: &Value,
) -> String {
    let first = call(
        server,
        viewer,
        "list_members",
        json!({"space_id":space_id,"limit":1}),
    )
    .await;
    let second = call(
        server,
        viewer,
        "list_members",
        json!({"space_id":space_id,"limit":1,"cursor":first["next_cursor"]}),
    )
    .await;
    assert_eq!(first["items"][0], web["items"][0]);
    assert_eq!(second["items"][0], web["items"][1]);
    assert_eq!(second["counts"], web["counts"]);
    assert!(second["next_cursor"].is_null());
    first["next_cursor"].as_str().unwrap().to_owned()
}

async fn assert_member_filters(server: &Server, person: &Value, viewer: &Value, space_id: &str) {
    use crate::space_members::helpers::members_path;
    for (field, value) in [
        ("q", " ALICE alice "),
        ("q", "waiting AGENT"),
        ("kind", "person"),
        ("kind", "agent"),
        ("role", "viewer"),
        ("former", "true"),
    ] {
        let mut args = json!({"space_id":space_id});
        args[field] = if field == "former" {
            json!(true)
        } else {
            json!(value)
        };
        let result = call(server, viewer, "list_members", args).await;
        let web = list_page(server, person, &members_path(), &[(field, value)]).await;
        assert_eq!(result, without_marks(web));
    }
}

async fn assert_member_refusals(
    server: &Server,
    person: &Value,
    (agent, viewer): (&Value, &Value),
    space_id: &str,
    cursor: &str,
) {
    let bad = call_error(
        server,
        agent,
        "list_members",
        json!({"space_id":space_id,"role":"boss"}),
    )
    .await;
    assert_eq!(bad["code"], "validation.failed");
    assert_eq!(bad["errors"][0]["field"], "role");
    let bad = call_error(
        server,
        viewer,
        "list_members",
        json!({"space_id":space_id,"kind":"person","cursor":cursor}),
    )
    .await;
    assert_eq!(bad["code"], "validation.failed");
    let private = create_with_visibility(server, person, "Private", "private").await;
    for id in [
        private["id"].as_str().unwrap(),
        "team",
        &uuid::Uuid::now_v7().to_string(),
    ] {
        assert_eq!(
            call_error(server, agent, "list_members", json!({"space_id":id})).await["code"],
            "not_found.generic"
        );
    }
}

async fn assert_list_spaces_invalid_arguments(server: &Server, agent: &Value) {
    let bad_q = call_error(server, agent, "list_spaces", json!({"q":123})).await;
    assert_eq!(bad_q["code"], "validation.failed");
    assert_eq!(bad_q["errors"][0]["field"], "q");
    assert_eq!(bad_q["errors"][0]["code"], "invalid");
    assert!(
        bad_q["errors"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("string"),
        "{bad_q}"
    );
    let unknown = call_error(server, agent, "list_spaces", json!({"unknown":1})).await;
    assert_eq!(unknown["code"], "validation.failed");
    assert_eq!(unknown["errors"][0]["field"], "unknown");
    let too_long = "a".repeat(201);
    let old = call_error(server, agent, "list_spaces", json!({"page_size":1})).await;
    assert_eq!(old["errors"][0]["field"], "page_size");
    for arguments in [
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"limit":-1}),
        json!({"limit":1.5}),
        json!({"cursor":false}),
        json!({"cursor":"invalid"}),
        json!({"q":""}),
        json!({"q":"   "}),
        json!({"q":"bad\0text"}),
        json!({"q":too_long}),
    ] {
        assert_eq!(
            call_error(server, agent, "list_spaces", arguments).await["code"],
            "validation.failed"
        );
    }
    let error = call_error(
        server,
        agent,
        "list_tasks",
        json!({
            "space_id":server.space_id(), "unknown":"private-sentinel", "agent":5, "state":"bogus"
        }),
    )
    .await;
    assert_eq!(error["errors"].as_array().unwrap().len(), 3);
    for field in ["unknown", "agent", "state"] {
        assert!(
            error["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["field"] == field && entry["code"] == "invalid")
        );
    }
}

async fn assert_list_spaces_q(server: &Server, person: &Value, agent: &Value) {
    let filtered = call(server, agent, "list_spaces", json!({"q":"sec"})).await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["slug"], "second");
    assert!(filtered["next_cursor"].is_null());
    let empty = call(server, agent, "list_spaces", json!({"q":"nomatch"})).await;
    assert_eq!(empty["items"], json!([]));
    assert!(empty["next_cursor"].is_null());
    let first_page = call(server, agent, "list_spaces", json!({"limit":1})).await;
    assert_eq!(
        call_error(
            server,
            agent,
            "list_spaces",
            json!({"q":"sec","cursor":first_page["next_cursor"]})
        )
        .await["code"],
        "validation.failed"
    );
    assert_mcp_q_tie_and_name_order(server, person, agent).await;
}

async fn assert_mcp_q_tie_and_name_order(server: &Server, person: &Value, agent: &Value) {
    let mut ties = Vec::new();
    for slug in ["tie-mcp-a", "tie-mcp-b"] {
        let created = create_space_with_slug(server, person, "Tie mcp", slug).await;
        ties.push((created["id"].as_str().unwrap().to_owned(), slug));
        join_agent_in_space(server, person, agent, slug, "Research agent").await;
    }
    ties.sort_by(|left, right| left.0.cmp(&right.0));
    let alpha = create_space(server, person, "alpha mcp").await;
    join_agent_in_space(server, person, agent, "alpha-mcp", "Research agent").await;
    let expected = [
        (alpha["id"].as_str().unwrap(), "alpha-mcp"),
        (ties[0].0.as_str(), ties[0].1),
        (ties[1].0.as_str(), ties[1].1),
    ];
    let mut cursor: Option<String> = None;
    for (index, &(expected_id, expected_slug)) in expected.iter().enumerate() {
        let mut args = json!({"q": "mcp", "limit": 1});
        if let Some(cursor) = cursor.as_deref() {
            args["cursor"] = json!(cursor);
        }
        let page = call(server, agent, "list_spaces", args).await;
        let rows = page["items"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], expected_id);
        assert_eq!(rows[0]["slug"], expected_slug);
        cursor = if index + 1 < expected.len() {
            Some(page["next_cursor"].as_str().unwrap().to_owned())
        } else {
            assert_eq!(page["next_cursor"], Value::Null);
            None
        };
    }
}

async fn assert_space_cursor_isolation(server: &Server, person: &Value, agent: &Value) {
    let first = call(server, agent, "list_spaces", json!({"limit":1})).await;
    let agent_cursor = first["next_cursor"].as_str().unwrap();
    let other_agent = authorize_for(server, person, "Other research agent").await;
    assert_eq!(
        call_error(
            server,
            &other_agent,
            "list_spaces",
            json!({"cursor":agent_cursor})
        )
        .await["code"],
        "validation.failed"
    );
    for caller in [&other_agent, person] {
        assert_problem(
            list_response(
                &namespace_path("/spaces"),
                server,
                caller,
                &[("cursor", agent_cursor)],
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

async fn unnamed_connection(server: &Server) -> Value {
    let client = server.register_client("Research agent").await;
    let code = server.approve_code(&client).await;
    let response = server.exchange_code(&client, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

#[tokio::test]
async fn call_create_space_names_new_agent_that_starts_task_at_once() {
    let server = two_people().await;
    let agent = unnamed_connection(&server).await;
    let arguments = json!({"name":"Spring campaign","agent_name":"Research"});
    let created = call(&server, &agent, "create_space", arguments).await;
    let space = &created["space"];
    let link = space["short_link"].as_str().or(space["address"].as_str());
    let (link, org) = (
        link.unwrap(),
        created["namespace"]["name"].as_str().unwrap(),
    );
    assert_eq!(
        created["message"],
        format!(
            "Spring campaign is ready in {org}: {link}. alice owns it, and anyone in {org} can find and join it."
        )
    );
    let binding = &created["session_start"]["binding"];
    assert!(binding["connection"].is_string());
    assert!(binding.get("session").is_none());
    let opening = created["session_start"]["text"].as_str().unwrap();
    assert!(opening.contains("No goals yet. Ask alice what to work on."));
    let task = json!({"space_id":space["id"],"title":"Draft the plan"});
    let task = call(&server, &agent, "start_task", task).await;
    assert_eq!(task["holder"], "Research");
    server.stop().await;
}

#[tokio::test]
async fn call_create_space_refuses_every_namespace_but_its_own() {
    let server = two_people_with_personal_spaces().await;
    let agent = unnamed_connection(&server).await;
    let bob = login(&server, "bob").await;
    let listed = list_page(&server, &bob, "/v1/namespaces", &[]).await;
    let mut theirs = listed["items"].as_array().unwrap().iter();
    let theirs = theirs.find(|namespace| namespace["slug"] == "bob").unwrap();
    let key = Uuid::now_v7().to_string();
    let mut arguments = json!({"name":"Elsewhere","agent_name":"Research","idempotency_key":key});
    let nowhere = json!("0199f0a0-0000-7000-8000-000000000000");
    let mut details = Vec::new();
    let nul = json!("no\u{0}where");
    for other in [&theirs["id"], &json!("bob"), &nowhere, &nul] {
        arguments["namespace"] = other.clone();
        let refused = call_error(&server, &agent, "create_space", arguments.clone()).await;
        assert_eq!(refused["errors"][0]["code"], "other_namespace", "{other}");
        details.push(refused["errors"][0]["detail"].clone());
    }
    details.dedup();
    assert_eq!(details.len(), 1, "{details:?}");
    // The namespace is checked before the agent the call names is looked up.
    let unknown = json!({"name":"Elsewhere","namespace":"bob","agent_id":nowhere});
    let refused = call_error(&server, &agent, "create_space", unknown).await;
    assert_eq!(refused["errors"][0]["code"], "other_namespace");
    let start = call(&server, &agent, "get_session_start", json!({})).await;
    assert!(start.get("agent").is_none(), "{start}");
    arguments.as_object_mut().unwrap().remove("namespace");
    let created = call(&server, &agent, "create_space", arguments).await;
    assert_eq!(created["existing"], false);
    let own = [&created["namespace"]["id"], &json!("team")];
    for (own, name) in own.into_iter().zip(["By ID", "By slug"]) {
        let arguments = json!({"name":name,"namespace":own});
        let named = call(&server, &agent, "create_space", arguments).await;
        assert_eq!(named["existing"], false, "{name}");
    }
    server.stop().await;
}

#[tokio::test]
async fn call_create_space_keeps_slug_suggestion_beside_departure_notice() {
    let server = Server::start().await;
    let (person, space_id, _, (tern, _), _, _, tokens) = setup_two_agents_in_sign_in(&server).await;
    let path = namespace_space_path(&space_id);
    let slug = list_page(&server, &person, &path, &[]).await["slug"].clone();
    let remove = format!("{path}/agents/{tern}");
    let confirm = json!({"confirm":true});
    let removed = request(&server, &person, Method::DELETE, &remove, confirm).await;
    assert_eq!(removed.status(), StatusCode::OK);
    let arguments = json!({"name":"Other","slug":slug,"agent_name":"Tern"});
    let refused = call_error(&server, &tokens, "create_space", arguments).await;
    assert_eq!(refused["code"], "space.slug_taken", "{refused}");
    assert!(refused["notice"].is_string(), "{refused}");
    assert!(refused["suggestion"].is_string(), "{refused}");
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one zero-agent MCP join and task creation flow"
)]
async fn call_create_task_returns_task_id_and_key() {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let client = server.register_client("Research agent").await;
    let code = server.approve_code(&client).await;
    let response = server.exchange_code(&client, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    let agent: Value = response.json().await.unwrap();
    let empty = call(&server, &agent, "get_session_start", json!({})).await;
    assert!(empty["connection"].is_string());
    assert!(empty.get("agent").is_none());
    let refused = call_error(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Unjoined"}),
    )
    .await;
    assert_eq!(refused["code"], "agent.not_named");
    let prompt = list_page(
        &server,
        &person,
        &format!("{}/join-prompt?tool=other", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    let unnamed = call_error(
        &server,
        &agent,
        "join_space",
        json!({"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(unnamed["code"], "agent.not_named");
    let wrong_code = call_error(
        &server,
        &agent,
        "join_space",
        json!({"name":"Research agent","code":"wrong"}),
    )
    .await;
    assert_eq!(wrong_code["code"], "space.join_code_invalid");
    let refusal = wrong_code["detail"].as_str().unwrap();
    assert!(refusal.starts_with("This tool is connected to "));
    let joined = call(
        &server,
        &agent,
        "join_space",
        json!({"name":"Research agent","code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["outcome"], "done");
    assert_eq!(joined["join"], "joined");
    let opening = joined["text"].as_str().unwrap();
    assert!(opening.starts_with("You are Research agent, "));
    assert!(opening.contains("No goals yet. Ask "));
    let rejoined = call(
        &server,
        &agent,
        "join_space",
        json!({"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(rejoined["outcome"], "done");
    assert_eq!(rejoined["agent"]["name"], "Research agent");
    let title = "Research #K-999";
    let missing_parent = call_error(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(), "title":"Missing parent"}),
    )
    .await;
    assert_eq!(missing_parent["code"], "validation.failed");
    assert_eq!(
        missing_parent["errors"],
        json!([{"field":"parent", "code":"required", "detail":"`parent` is required."}])
    );
    let created = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":title}),
    )
    .await;
    assert_eq!(created["outcome"], "done");
    assert_eq!(created["key"], task_key(1));
    assert_eq!(created["task_title"], title);
    assert_eq!(created["state"], "working");
    assert_eq!(created["person"], "alice");
    assert_eq!(created["holder"], "Research agent");
    assert!(created["claim"].is_object());
    assert_eq!(created["task_id"].as_str().unwrap().len(), 26);
    let planned = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(), "title":"Queued child", "parent":created["task_id"]}),
    )
    .await;
    assert_eq!(planned["outcome"], "done");
    assert_eq!(planned["task_title"], "Queued child");
    assert_eq!(planned["state"], "planned");
    assert_eq!(planned["holder"], Value::Null);
    assert_eq!(planned["claim"], Value::Null);
    assert_eq!(planned["planner"], "alice");
    assert_eq!(planned["planner_agent_name"], "Research agent");
    assert_eq!(
        planned["parent"],
        json!({"task_id":created["task_id"], "key":created["key"], "short_link":created["short_link"]})
    );
    let task = tasks::read(&server, &person, &task_key(1)).await;
    assert_eq!(task["task_id"], created["task_id"]);
    assert_eq!(task["title"], title);
    assert_eq!(task["agent_name"], "Research agent");
    assert_eq!(task["state"], "working");
    assert_eq!(
        call(
            &server,
            &agent,
            "get_task",
            json!({"task_id":created["task_id"]})
        )
        .await,
        without_marks(tasks::without_reader_hints(task))
    );
    assert_multi_agent_selection(&server, &person, &agent, &prompt, &joined).await;
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one MCP foreign selection refusal and unbound multi-agent continuation"
)]
async fn assert_multi_agent_selection(
    server: &Server,
    person: &Value,
    agent: &Value,
    prompt: &Value,
    joined: &Value,
) {
    let invalid = call_error(
        server,
        agent,
        "join_space",
        json!({"name":"", "code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(invalid["code"], "validation.failed");
    assert_eq!(
        invalid["errors"],
        json!([{"field":"name","code":"invalid","detail":"Invalid authorization parameter"}])
    );
    let foreign = authorize_for(server, person, "Uncarried identity").await;
    let foreign_id = named_agent_id(server, &foreign).await;
    for tool in ["get_session_start", "list_spaces"] {
        let refused = call_error(server, agent, tool, json!({"agent_id":foreign_id})).await;
        assert_eq!(refused["code"], "not_found.generic");
        assert_eq!(
            refused["detail"],
            "It doesn't exist or you don't have access."
        );
        assert_eq!(refused["errors"], json!([]));
    }
    let refused = call_error(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried identity","code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(refused["code"], "agent.sign_in_has_agent");
    let second =
        json!({"name":"Second carried identity","code":prompt["join_code"],"new_agent":true});
    let waiting = call(server, agent, "join_space", second.clone()).await;
    let short = waiting["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let resolved = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/team/links/{short}"),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(resolved.status(), StatusCode::OK);
    let resolved: Value = resolved.json().await.unwrap();
    let session = create_password_session_ok(server, DEVICE_A).await;
    let accepted = server.internal(Method::POST, "/v1/namespaces/team/sign-ins", "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap()).json(&json!({"request":resolved["request"],"decision":"connect","name":"Second carried identity","posts":false})).send().await.unwrap();
    assert_eq!(accepted.status(), StatusCode::CREATED);
    let unnamed = call_error(
        server,
        agent,
        "join_space",
        json!({"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(unnamed["code"], "agent.not_named");
    let second_joined = call(server, agent, "join_space", second).await;
    assert_eq!(second_joined["outcome"], "done");
    let second_agent_id = second_joined["agent"]["id"].as_str().unwrap();
    let selection = call(server, agent, "get_session_start", json!({})).await;
    assert_eq!(selection["agents"].as_array().unwrap().len(), 2);
    assert_eq!(
        selection["instruction"],
        format!(
            "This tool is connected as Research agent and Second carried identity; ask {TEST_USERNAME} which one this chat is."
        )
    );
    for absent in [
        "agent",
        "space",
        "spaces",
        "tasks",
        "waiting",
        "rules",
        "map",
        "personal_context",
    ] {
        assert!(selection.get(absent).is_none(), "{selection}");
    }
    let unselected = call_error(
        server,
        agent,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Unselected identity"}),
    )
    .await;
    assert_eq!(unselected["code"], "agent.not_named");
    assert!(unselected["detail"].as_str().unwrap().contains("agent_id"));
    let refused = call_error(
        server,
        agent,
        "list_spaces",
        json!({"agent_id":joined["agent"]["id"],"session_id":"é".repeat(129)}),
    )
    .await;
    assert_eq!(refused["code"], "validation.failed");
    assert_eq!(
        refused["errors"],
        json!([{"field":"session_id","code":"too_long","detail":"A session key must be at most 256 UTF-8 bytes."}])
    );
    assert_eq!(
        refused["detail"],
        "A session key must be at most 256 UTF-8 bytes."
    );
    let refused = call_error(
        server,
        agent,
        "join_space",
        json!({"name":"Ignored key","code":prompt["join_code"],"session_id":"x".repeat(257)}),
    )
    .await;
    assert_eq!(refused["code"], "validation.failed");
    assert_eq!(
        refused["errors"],
        json!([{"field":"session_id","code":"too_long","detail":"A session key must be at most 256 UTF-8 bytes."}])
    );
    let response = request(
        server,
        agent,
        Method::GET,
        &namespace_path(&format!("/session-start?session_id={}", "x".repeat(257))),
        Value::Null,
    )
    .await;
    assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let selected = call(
        server,
        agent,
        "get_session_start",
        json!({"agent_id":joined["agent"]["id"]}),
    )
    .await;
    assert_eq!(selected["agent"]["id"], joined["agent"]["id"]);
    let second_start = call(
        server,
        agent,
        "get_session_start",
        json!({"agent_id":second_agent_id,"session_id":"sess-b"}),
    )
    .await;
    assert_eq!(second_start["agent"]["id"], second_agent_id);
    let agent_two_task = call(
        server,
        agent,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Second agent task","session_id":"sess-b"}),
    )
    .await;
    let refused = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/{}/claim",
            tasks_path(),
            agent_two_task["task_id"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_problem(refused, StatusCode::CONFLICT, "task.held").await;

    let disconnected = request(
        server,
        person,
        Method::POST,
        &format!(
            "{}/agents/{}/disconnect",
            namespace_path(""),
            joined["agent"]["id"].as_str().unwrap()
        ),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(disconnected.status(), StatusCode::OK);
    let second = call(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried identity","code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(second["outcome"], "done");
    let second_id = second["agent"]["id"].as_str().unwrap();

    let removed = request(
        server,
        person,
        Method::DELETE,
        &format!("{}/agents/{second_id}", namespace_space_path(SPACE)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let no_space = call(
        server,
        agent,
        "get_session_start",
        json!({"agent_id":second_id,"session_id":"no-space-bind"}),
    )
    .await;
    assert_eq!(no_space["agent"]["id"], second_id);
    assert_eq!(no_space["binding"]["session"], "no-space-bind");
    assert!(no_space["notice"].is_string());
    assert!(no_space["next_step"].is_string());

    let gated = request(
        server,
        person,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name":"Pending gate","agent_ok":true}),
    )
    .await;
    assert_eq!(gated.status(), StatusCode::CREATED);
    let gated_prompt = list_page(
        server,
        person,
        &format!(
            "{}/join-prompt?tool=other",
            namespace_space_path("pending-gate")
        ),
        &[],
    )
    .await;
    let pending_client = server.register_client("Pending bind").await;
    let pending_code = server.approve_code(&pending_client).await;
    let pending_conn: Value = server
        .exchange_code(&pending_client, &pending_code)
        .await
        .json()
        .await
        .unwrap();
    let pending_join = call(
        server,
        &pending_conn,
        "join_space",
        json!({"name":"Pending worker","code":gated_prompt["join_code"]}),
    )
    .await;
    assert_eq!(pending_join["join"], "pending");
    let pending_id = pending_join["agent"]["id"].as_str().unwrap();
    let pending_start = call(
        server,
        &pending_conn,
        "get_session_start",
        json!({"agent_id":pending_id,"session_id":"pending-bind"}),
    )
    .await;
    assert!(
        pending_start["status"]
            .as_str()
            .unwrap()
            .contains("waits for an owner or admin")
    );
    assert_eq!(pending_start["joins"][0]["state"], "pending");
    let join = pending_join["admission"]["request"].as_str().unwrap();
    let own = namespace_path(&format!("/requests/{join}"));
    let own = list_page(server, person, &own, &[]).await;
    assert!(own["short_link"].is_string());
    assert_eq!(pending_join["short_link"], own["short_link"]);
    assert_eq!(pending_join["admission"]["short_link"], own["short_link"]);
    assert_eq!(pending_start["joins"][0]["short_link"], own["short_link"]);
    let pending_space = list_page(server, person, &namespace_space_path("pending-gate"), &[]).await;
    assert_eq!(pending_space["counts"]["agents"], 0);
    assert_eq!(pending_space["counts"]["people"], 1);
}

#[tokio::test]
async fn call_add_checkpoint_returns_task_title() {
    let (server, person, agent) = tasks::setup().await;
    let peer = agent.clone();
    let author_id = named_agent_id(&server, &peer).await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &peer, version).await;
        }
        let created = call_version(
            &server,
            &agent,
            "start_task",
            json!({"space_id":server.space_id(), "title":version}),
            version,
        )
        .await;
        let before = call(
            &server,
            &peer,
            "get_task",
            json!({"task_id":created["task_id"]}),
        )
        .await;
        assert_eq!(before.get("latest_checkpoint"), Some(&Value::Null));
        let body = if version == NEWEST_VERSION {
            "x".repeat(20_000)
        } else {
            "🚀".repeat(20_000)
        };
        let result = call_version(
            &server,
            &peer,
            "add_checkpoint",
            json!({"task_id":created["task_id"], "headline":"Work recorded","body":body,"steps":{"done":2,"of":4}}),
            version,
        )
        .await;
        assert_mcp_checkpoint(
            &server,
            (&person, &peer),
            &created,
            (&result, &author_id, &body),
        )
        .await;
    }
    server.stop().await;
}

async fn assert_mcp_checkpoint(
    server: &Server,
    (person, peer): (&Value, &Value),
    created: &Value,
    (result, author_id, body): (&Value, &str, &str),
) {
    assert_eq!(result["title"], created["task_title"]);
    assert_eq!(result["outcome"], "done");
    assert_eq!(result["task_id"], created["task_id"]);
    assert_eq!(result["key"], created["key"]);
    assert_eq!(
        result["checkpoint"]["agent"],
        json!({"id":author_id,"name":"Research agent"})
    );
    assert_eq!(result["checkpoint"]["headline"], "Work recorded");
    assert_eq!(result["checkpoint"]["body"], body);
    assert_eq!(result["checkpoint"]["steps"], json!({"done":2,"of":4}));
    assert_eq!(result["checkpoint"]["chapter"], 2);
    assert!(serde_json::from_value::<ApiTime>(result["checkpoint"]["at"].clone()).is_ok());
    let key = created["key"].as_str().unwrap();
    assert_eq!(
        without_marks(tasks::outline(server, person, key).await),
        json!([result["checkpoint"]])
    );
    assert_eq!(
        tasks::read(server, person, key).await["last_activity_at"],
        result["checkpoint"]["at"]
    );
    let read = call(
        server,
        peer,
        "get_task",
        json!({"task_id":created["task_id"]}),
    )
    .await;
    assert_eq!(
        read["latest_checkpoint"],
        json!({"headline":"Work recorded","at":result["checkpoint"]["at"]})
    );
    let page = call(
        server,
        peer,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(
        page["items"][0]["latest_checkpoint"],
        read["latest_checkpoint"]
    );
    let omitted = call(
        server,
        peer,
        "add_checkpoint",
        json!({"task_id":created["task_id"],"headline":"Headline only"}),
    )
    .await;
    assert_eq!(omitted["checkpoint"]["body"], Value::Null);
    assert_eq!(omitted["checkpoint"]["steps"], Value::Null);
}

#[tokio::test]
async fn call_add_checkpoint_fails_when_content_is_invalid() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Valid title").await;
    for (body, field, code) in [
        (json!({"body":"x"}), "headline", "required"),
        (json!({"headline":"Line 1\nLine 2"}), "headline", "invalid"),
        (
            json!({"headline":"Valid","body":"🚀".repeat(20_001)}),
            "body",
            "too_long",
        ),
        (
            json!({"headline":"Valid","body":"x".repeat(20_001)}),
            "body",
            "too_long",
        ),
        (
            json!({"headline":"Valid","steps":{"done":5,"of":4}}),
            "steps",
            "invalid",
        ),
    ] {
        let response = request(
            &server,
            &agent,
            Method::POST,
            &format!(
                "{}/{}/checkpoints",
                tasks::tasks_path(),
                task["task_id"].as_str().unwrap()
            ),
            body.clone(),
        )
        .await;
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert_eq!(problem["errors"][0]["code"], code);
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(&server, &agent, "add_checkpoint", arguments).await;
        assert_checkpoint_refusal(&problem, &error, field, code);
    }
    assert_checkpoint_argument_errors(&server, &agent, &task).await;
    assert_eq!(
        tasks::outline(&server, &person, &task_key(1)).await,
        json!([])
    );
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["latest_checkpoint"],
        Value::Null
    );
    server.stop().await;
}

async fn assert_checkpoint_argument_errors(server: &Server, agent: &Value, task: &Value) {
    let arguments =
        json!({"task_id":task["task_id"],"headline":false,"body":3,"steps":{"done":-1,"of":0}});
    let error = call_error(server, agent, "add_checkpoint", arguments).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(
        error["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["field"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["body", "headline", "steps"]
    );
}

#[tokio::test]
async fn call_add_checkpoint_fails_when_task_id_does_not_exist() {
    let (server, person, _) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = tasks::create(&server, &agent, SPACE, "Bob task").await;
    let unknown = call_error(
        &server,
        &agent,
        "add_checkpoint",
        json!({"task_id":"unknown", "headline":"Forbidden"}),
    )
    .await;
    assert_eq!(unknown["code"], "not_found.generic");
    assert_eq!(
        unknown["detail"],
        "This task doesn't exist or you don't have access."
    );
    for id in [
        task_key(1),
        task["task_id"].as_str().unwrap().to_uppercase(),
    ] {
        assert_eq!(
            call_error(
                &server,
                &agent,
                "add_checkpoint",
                json!({"task_id":id, "headline":"Forbidden"})
            )
            .await,
            unknown
        );
    }
    tasks::space_member(&server, &person, Method::DELETE, "").await;
    assert_eq!(
        call_error(
            &server,
            &agent,
            "add_checkpoint",
            json!({"task_id":task["task_id"], "headline":"Forbidden"})
        )
        .await["code"],
        "space.sponsor_removed"
    );
    assert_eq!(
        tasks::outline(&server, &person, &task_key(1)).await,
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn call_add_checkpoint_fails_when_task_belongs_to_another_party() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = tasks::create(&server, &agent, SPACE, "Alice task").await;
    let arguments = json!({"task_id":task["task_id"], "headline":"Forbidden"});
    assert_eq!(
        call_error(&server, &bob_agent, "add_checkpoint", arguments.clone()).await["code"],
        "not_found.generic"
    );
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    join_agent_in_space(&server, &bob, &bob_agent, server.space_id(), "Bob agent").await;
    assert_eq!(
        call_error(&server, &bob_agent, "add_checkpoint", arguments).await["code"],
        "task.not_holder"
    );
    assert_eq!(
        call_error(
            &server,
            &bob_agent,
            "create_task",
            json!({"space_id":server.space_id(),"title":"Other plan","parent":task["task_id"]})
        )
        .await["code"],
        "task.not_holder"
    );
    let own = tasks::create(&server, &bob_agent, SPACE, "Bob task").await;
    tasks::space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_eq!(
        call_error(
            &server,
            &bob_agent,
            "add_checkpoint",
            json!({"task_id":own["task_id"], "headline":"Forbidden"})
        )
        .await["code"],
        "access.role_not_allowed"
    );
    assert_eq!(
        tasks::outline(&server, &person, &task_key(1)).await,
        json!([])
    );
    assert_eq!(
        tasks::outline(&server, &person, &task_key(2)).await,
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn call_list_tasks_returns_tasks_with_reusable_ids() {
    let (server, person, agent) = tasks::setup().await;
    for title in ["First", "Second", "Third"] {
        tasks::create(&server, &agent, SPACE, title).await;
    }
    for index in 4..=26 {
        tasks::create(&server, &agent, SPACE, &format!("Task {index}")).await;
    }
    let mut arguments = json!({"space_id":server.space_id()});
    let first = call(&server, &agent, "list_tasks", arguments.clone()).await;
    filters::assert_api_page(&server, &agent, &arguments, &first).await;
    assert_eq!(first.get("next_cursor"), Some(&Value::Null));
    let first_rows = first["items"].as_array().unwrap();
    assert_eq!(first_rows.len(), 20);
    let working = &first["groups"][4];
    let cursor = working["next_cursor"].as_str().unwrap();
    assert_eq!(
        working,
        &json!({"group":"working","count":26,"next_cursor":cursor})
    );
    arguments["cursor"] = json!(cursor);
    let last = call(&server, &agent, "list_tasks", arguments.clone()).await;
    filters::assert_api_page(&server, &agent, &arguments, &last).await;
    assert_eq!(last.get("next_cursor"), Some(&Value::Null));
    assert!(last.get("groups").is_none());
    let last_rows = last["items"].as_array().unwrap();
    assert_eq!(last_rows.len(), 6);
    let rows = first_rows.iter().chain(last_rows).collect::<Vec<_>>();
    assert_eq!(rows.len(), 26);
    assert_eq!(
        rows.iter()
            .skip(23)
            .map(|row| row["title"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Third", "Second", "First"]
    );
    let checkpoint = call(
        &server,
        &agent,
        "add_checkpoint",
        json!({"task_id":rows[23]["task_id"], "headline":"Recovered ID"}),
    )
    .await;
    assert_eq!(checkpoint["title"], "Third");
    assert_eq!(
        tasks::outline(&server, &person, &task_key(3)).await[0]["headline"],
        "Recovered ID"
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_task_returns_outline_page_when_requested() {
    let (server, _person, agent) = tasks::setup().await;
    let author_id = named_agent_id(&server, &agent).await;
    let task = tasks::create(&server, &agent, SPACE, "Paged checkpoints").await;
    let mut expected = Vec::new();
    for number in 0..30 {
        let added = tasks::append(&server, &agent, &task, &format!("Step {number}")).await;
        assert_eq!(added["checkpoint"]["agent"]["id"], author_id);
        expected.insert(0, without_marks(added["checkpoint"].clone()));
    }
    for paging in [
        None,
        Some(("limit", json!(2))),
        Some(("limit", json!(0))),
        Some(("cursor", json!("invalid"))),
    ] {
        let (read, web) = read_previews(&server, &agent, &task, paging).await;
        assert_eq!(read["outline"], json!({"items":expected,"omitted":0}));
        assert_eq!(read, without_marks(web));
    }
    assert_preview_boundary(&server, &agent).await;
    expected.reverse();
    assert_history(&server, &agent, &task, &expected).await;
    for field in ["limit", "cursor"] {
        let mut arguments = json!({"task_id":task["task_id"]});
        arguments[field] = if field == "limit" {
            json!(1)
        } else {
            json!("invalid")
        };
        let error = call_error(&server, &agent, "get_task", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
        let detail = format!("`{field}` requires `include_results`.");
        assert_eq!(error["detail"], detail);
    }
    server.stop().await;
}

async fn read_previews(
    server: &Server,
    agent: &Value,
    task: &Value,
    paging: Option<(&str, Value)>,
) -> (Value, Value) {
    let mut arguments = json!({"task_id":task["task_id"],"include_outline":true});
    let mut query = vec![("include_outline", "true")];
    let value = paging.as_ref().map(|(_, value)| value.to_string());
    if let (Some((name, argument)), Some(value)) = (&paging, &value) {
        arguments[*name] = argument.clone();
        query.push((name, value));
    }
    let path = format!("{}/{}", tasks_path(), task["key"].as_str().unwrap());
    (
        call(server, agent, "get_task", arguments).await,
        list_page(server, agent, &path, &query).await,
    )
}

async fn assert_preview_boundary(server: &Server, agent: &Value) {
    for (older, excess, kept) in [(2, 0, 2), (2, 1, 1)] {
        let task = tasks::create(server, agent, SPACE, "Large checkpoint").await;
        let mut expected = Vec::new();
        for _ in 0..older {
            let added = tasks::append(server, agent, &task, "Older").await;
            expected.insert(0, without_marks(added["checkpoint"].clone()));
        }
        let (_, web) = read_previews(server, agent, &task, None).await;
        let others = web["outline"].to_string().chars().count() - "null".len() + "\"\"".len();
        let body = "é".repeat(20_000 - others + excess);
        let newest = json!({"task_id":task["task_id"],"headline":"Newer","body":body});
        let newest = call(server, agent, "add_checkpoint", newest).await;
        expected.insert(0, newest["checkpoint"].clone());
        let (read, web) = read_previews(server, agent, &task, None).await;
        let preview = |kept| json!({"items":expected[..kept],"omitted":older + 1 - kept});
        assert_eq!(read["outline"], preview(kept));
        assert_eq!(without_marks(web["outline"].clone()), preview(kept));
        if excess == 0 {
            assert_eq!(web["outline"].to_string().chars().count(), 20_000);
        }
    }
}

async fn assert_history(server: &Server, agent: &Value, task: &Value, checkpoints: &[Value]) {
    let key = task["key"].as_str().unwrap();
    let path = format!("{}/{key}/history", tasks_path());
    let history = async |query: &[(&str, &str)], arguments: Value| {
        let web = without_marks(list_page(server, agent, &path, query).await);
        assert_eq!(
            call(server, agent, "get_task_history", arguments).await,
            web
        );
        web
    };
    let task_id = &task["task_id"];
    let first = history(&[], json!({"task_id":task_id})).await;
    let cursor = first["next_cursor"].as_str().unwrap();
    let page = json!({"items":checkpoints[..25],"count":30,"next_cursor":cursor});
    assert_eq!(first, page);
    let next = json!({"task_id":task_id,"cursor":cursor});
    let page = json!({"items":checkpoints[25..],"count":30,"next_cursor":null});
    assert_eq!(history(&[("cursor", cursor)], next).await, page);
    let web = list_page(server, agent, &path, &[("limit", "20")]).await;
    assert_eq!(
        without_marks(web["items"].clone()),
        json!(&checkpoints[..20])
    );
    assert_eq!(
        call(
            server,
            agent,
            "get_task_history",
            json!({
                "task_id":task_id, "cursor":web["next_cursor"]
            })
        )
        .await,
        json!({"items": &checkpoints[20..], "count":30, "next_cursor":null})
    );
    let outline_path = format!("{}/{key}/outline", tasks_path());
    let outline = list_page(server, agent, &outline_path, &[("limit", "20")]).await;
    let error = call_error(
        server,
        agent,
        "get_task_history",
        json!({
            "task_id":task_id, "cursor":outline["next_cursor"]
        }),
    )
    .await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "cursor");
    let refused = assert_problem(
        list_response(&outline_path, server, agent, &[("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(refused["errors"][0]["field"], "cursor");
    assert_invalid_cursor_times(server, agent, &path, cursor, |time| time.to_string()).await;
    assert_history_refusals(server, agent, task, cursor).await;
}

async fn assert_history_refusals(server: &Server, agent: &Value, task: &Value, cursor: &str) {
    let key = task["key"].as_str().unwrap();
    let task_id = &task["task_id"];
    let [path, other, missing] =
        [key, &task_key(2), &task_key(999)].map(|key| format!("{}/{key}/history", tasks_path()));
    let refuse = async |path: &str, query: &[(&str, &str)], status, code| {
        let response = list_response(path, server, agent, query).await;
        assert_problem(response, status, code).await["errors"][0]["field"].clone()
    };
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let foreign = [("cursor", cursor)];
    let refused = refuse(&other, &foreign, invalid, "validation.failed").await;
    assert_eq!(refused, "cursor");
    for (field, value) in [
        ("limit", json!(0)),
        ("limit", json!(101)),
        ("limit", json!(-1)),
        ("limit", json!("5")),
        ("cursor", json!("invalid")),
        ("cursor", json!([cursor, cursor])),
    ] {
        let sent = value.to_string();
        let mut query = vec![(field, sent.as_str())];
        if value.is_array() {
            query = vec![(field, cursor); 2];
        }
        let refused = refuse(&path, &query, invalid, "validation.failed").await;
        assert_eq!(refused, field);
        refuse(&missing, &query, StatusCode::NOT_FOUND, "not_found.generic").await;
        let mut arguments = json!({"task_id":task_id});
        arguments[field] = value;
        let error = call_error(server, agent, "get_task_history", arguments.clone()).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
        for task_id in [key, &"0".repeat(26)] {
            arguments["task_id"] = json!(task_id);
            let error = call_error(server, agent, "get_task_history", arguments.clone()).await;
            assert_eq!(error["code"], "not_found.generic");
        }
    }
}

async fn assert_agent_creation(server: &Server, person: &Value, agent: &Value) {
    let created = call(
        server,
        agent,
        "create_space",
        json!({"name":"Agent planning", "session_id":"s-create"}),
    )
    .await;
    assert_eq!(created["outcome"], "done");
    assert_eq!(created["space"]["slug"], "agent-planning");
    assert_eq!(created["space"]["namespace"]["slug"], "team");
    assert_eq!(created["space"]["role"], "contributor");
    assert_eq!(
        created["space"]
            .as_object()
            .and_then(|space| space.get("about")),
        Some(&Value::Null)
    );
    assert!(serde_json::from_value::<ApiTime>(created["space"]["created_at"].clone()).is_ok());
    assert_eq!(
        created["space"]["counts"],
        json!({
            "people": 1,
            "agents": 1,
            "by_role": {"owner": 1, "admin": 0, "contributor": 0, "viewer": 0},
            "tasks": 0,
            "knowledge": 0,
            "files": 0,
        })
    );
    assert!(
        created["space"]["address"]
            .as_str()
            .unwrap()
            .ends_with("/team/agent-planning")
    );
    assert!(
        created["space"]["short_link"]
            .as_str()
            .is_some_and(|link| link.contains("/s/"))
    );
    assert_created_session_start(server, person, &created).await;
    let after_create = call(
        server,
        agent,
        "list_tasks",
        json!({"space_id": created["space"]["id"], "session_id": "s-create"}),
    )
    .await;
    assert_no_part5(&after_create);
    assert_duplicate_space_slug(server, person, agent).await;
    assert_create_validation_and_unicode(server, person, agent).await;
    assert_create_idempotency(server, person, agent).await;
}

async fn assert_created_session_start(server: &Server, person: &Value, created: &Value) {
    assert!(
        created["session_start"]["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|space| space["id"] == created["space"]["id"])
    );
    assert_eq!(
        created["session_start"]["space"]["id"],
        created["space"]["id"]
    );
    assert_eq!(created["session_start"]["rules"], json!([]));
    assert_eq!(created["session_start"]["map"]["items"], json!([]));
    assert!(created["session_start"].get("text").is_some());
    let owner = list_page(server, person, &namespace_space_path("agent-planning"), &[]).await;
    assert_eq!(owner["role"], "owner");
    let mut expected_owner = without_marks(owner.clone());
    expected_owner["role"] = json!("contributor");
    expected_owner
        .as_object_mut()
        .unwrap()
        .remove("member_preview");
    let mut created_space = created["space"].clone();
    let created_obj = created_space.as_object_mut().unwrap();
    created_obj.remove("address");
    assert_eq!(created_space, expected_owner);
}

async fn personal_space_count(server: &Server, bearer: &str) -> usize {
    let path = format!("/v1/namespaces/{TEST_USERNAME}/spaces");
    server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .len()
}

#[tokio::test]
async fn personal_namespace_create_space_omits_visibility() {
    let server = Server::configured(|config| {
        config["release"]["personal_spaces"] = json!(true);
    })
    .await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let personal = connect_personal_agent(&server, &alice, TEST_USERNAME).await;
    let org = server.authorize_agent("Org agent").await.tokens;
    let bearer = alice["access_token"].as_str().unwrap();
    let personal_id = server.namespace_id(Some(bearer), TEST_USERNAME).await;
    let personal_mcp = mcp_path_for(TEST_USERNAME, &personal_id);
    let org_mcp = server.mcp_path().await;
    let body = request_body("tools/list", NEWEST_VERSION);
    let mut found = Vec::new();
    for (path, tokens) in [(&personal_mcp, &personal), (&org_mcp, &org)] {
        let token = tokens["access_token"].as_str().unwrap();
        let response = server
            .client
            .post(format!("http://{}{path}", server.address))
            .bearer_auth(token)
            .header("accept", ACCEPT_TYPES)
            .header(VERSION_HEADER, NEWEST_VERSION)
            .header("mcp-method", "tools/list")
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let listed: Value = response.json().await.unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        found.push(
            tools
                .iter()
                .find(|t| t["name"] == "create_space")
                .unwrap()
                .clone(),
        );
    }
    let (p_desc, p_props) = (
        found[0]["description"].as_str().unwrap(),
        &found[0]["inputSchema"]["properties"],
    );
    assert!(!p_desc.contains("open (anyone"), "{p_desc}");
    assert!(p_props.get("visibility").is_none(), "{p_props}");
    assert!(p_props.get("agent_id").is_some(), "{p_props}");
    let (o_desc, o_props) = (
        found[1]["description"].as_str().unwrap(),
        &found[1]["inputSchema"]["properties"],
    );
    assert!(o_desc.contains("open (anyone"), "{o_desc}");
    assert!(o_props.get("visibility").is_some(), "{o_props}");
    server.stop().await;
}

#[tokio::test]
async fn personal_namespace_space_refuses_a_visibility() {
    let server = Server::configured(|config| {
        config["release"]["personal_spaces"] = json!(true);
    })
    .await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let agent = connect_personal_agent(&server, &alice, TEST_USERNAME).await;
    let bearer = alice["access_token"].as_str().unwrap();
    let before_count = personal_space_count(&server, bearer).await;
    let id = server.namespace_id(Some(bearer), TEST_USERNAME).await;
    let mcp = format!("/mcp/{TEST_USERNAME}/{id}");
    assert_agent_refuses_personal_visibility(&server, &agent, &mcp).await;
    assert_eq!(personal_space_count(&server, bearer).await, before_count);
    let ok = invoke_at(
        (&server, &mcp),
        &agent,
        "create_space",
        json!({"name":"Personal ok"}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(ok["isError"], false, "{ok}");
    assert_eq!(
        ok["structuredContent"]["space"].get("visibility"),
        Some(&Value::Null)
    );
    assert_personal_visibility(&server, bearer).await;
    assert_personal_space_filters(&server, &alice, &agent, &mcp).await;
    assert_eq!(
        personal_space_count(&server, bearer).await,
        before_count + 2
    );
    server.stop().await;
}

async fn assert_personal_space_filters(server: &Server, person: &Value, agent: &Value, mcp: &str) {
    let path = format!("/v1/namespaces/{TEST_USERNAME}/spaces");
    for (visibility, expected) in [(None, vec!["Personal ok"]), (Some("open"), vec![])] {
        let mut query = vec![("q", "Personal ok")];
        let mut args = json!({"q":"Personal ok"});
        if let Some(visibility) = visibility {
            query.push(("visibility", visibility));
            args["visibility"] = json!(visibility);
        }
        let query = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query)
            .finish();
        let web = server
            .internal(Method::GET, &format!("{path}?{query}"), "127.0.0.1")
            .bearer_auth(person["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(web.status(), StatusCode::OK);
        let web = web.json::<Value>().await.unwrap();
        let mcp = invoke_at((server, mcp), agent, "list_spaces", args, NEWEST_VERSION).await;
        assert_eq!(mcp["isError"], false, "{mcp}");
        for page in [web, mcp["structuredContent"].clone()] {
            let names: Vec<_> = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|row| row["name"].as_str())
                .collect();
            assert_eq!(names, expected);
        }
    }
}

async fn assert_agent_refuses_personal_visibility(server: &Server, agent: &Value, mcp: &str) {
    for (arguments, field) in [
        (
            json!({"name":"Personal vis","visibility":"private"}),
            "visibility",
        ),
        (
            json!({"name":"Personal vis","visibility":"open"}),
            "visibility",
        ),
        (
            json!({"name":"Personal null vis","visibility":Value::Null}),
            "visibility",
        ),
        (
            json!({"name":"Personal null slug","slug":Value::Null}),
            "slug",
        ),
    ] {
        let rejected = invoke_at(
            (server, mcp),
            agent,
            "create_space",
            arguments,
            NEWEST_VERSION,
        )
        .await;
        assert_eq!(rejected["isError"], true, "{rejected}");
        let sc = &rejected["structuredContent"];
        assert_eq!(sc["code"], "validation.failed", "{sc}");
        assert_eq!(sc["errors"][0]["field"], field, "{sc}");
        assert_eq!(sc["errors"][0]["code"], "invalid", "{sc}");
    }
}

async fn assert_personal_visibility(server: &Server, bearer: &str) {
    let path = format!("/v1/namespaces/{TEST_USERNAME}/spaces");
    let create = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .json(&json!({"name":"Personal notes"}))
        .send()
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::CREATED);
    let created: Value = create.json().await.unwrap();
    assert_eq!(created.get("visibility"), Some(&Value::Null));
    for (method, path, body) in [
        (
            Method::POST,
            path.clone(),
            json!({"name":"Personal plan","visibility":"private"}),
        ),
        (
            Method::PATCH,
            format!("{path}/personal-notes"),
            json!({"visibility":"open"}),
        ),
    ] {
        let response = server
            .internal(method, &path, "127.0.0.1")
            .bearer_auth(bearer)
            .json(&body)
            .send()
            .await
            .unwrap();
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "visibility");
        assert_eq!(problem["exit_code"], 2);
    }
}

async fn assert_duplicate_space_slug(server: &Server, person: &Value, agent: &Value) {
    let duplicate = call_error(
        server,
        agent,
        "create_space",
        json!({"name":"Duplicate", "slug":"agent-planning"}),
    )
    .await;
    assert_eq!(duplicate["code"], "space.slug_taken");
    assert_eq!(duplicate["suggestion"], "agent-planning-2");
    let http = assert_problem(
        request(
            server,
            person,
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":"Duplicate", "slug":"agent-planning"}),
        )
        .await,
        StatusCode::CONFLICT,
        "space.slug_taken",
    )
    .await;
    assert_eq!(http["suggestion"], duplicate["suggestion"]);
    let follow = call(
        server,
        agent,
        "create_space",
        json!({"name":"Follow-up", "slug":duplicate["suggestion"]}),
    )
    .await;
    assert_eq!(follow["space"]["slug"], "agent-planning-2");
}

async fn assert_create_validation_and_unicode(server: &Server, person: &Value, agent: &Value) {
    let before_count = list_page(server, person, &namespace_path("/spaces"), &[]).await["items"]
        .as_array()
        .unwrap()
        .len();
    assert_create_invalid_cases(server, agent).await;
    assert_create_multi_error(server, agent).await;
    assert_create_unknown_field_count_cap(server, agent).await;
    assert_create_unknown_field_name_cap(server, agent).await;
    assert_eq!(
        call_error(server, agent, "add_checkpoint", json!([])).await["code"],
        "validation.failed"
    );
    assert_eq!(
        list_page(server, person, &namespace_path("/spaces"), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        before_count
    );
    let unicode = call(
        server,
        agent,
        "create_space",
        json!({"name": "🚀".repeat(90), "slug": "unicode-ninety"}),
    )
    .await;
    assert_eq!(unicode["outcome"], "done");
    assert_eq!(unicode["space"]["slug"], "unicode-ninety");
    assert_eq!(
        list_page(server, person, &namespace_path("/spaces"), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        before_count + 1
    );
}

fn create_invalid_cases() -> [(Value, &'static str, &'static str); 16] {
    [
        (json!([]), "body", "invalid"),
        (Value::Null, "name", "required"),
        (
            json!({"name":"Bad session","session_id":123}),
            "session_id",
            "invalid",
        ),
        (
            json!({"name":"Bad agent","agent_id":123}),
            "agent_id",
            "invalid",
        ),
        (json!({}), "name", "required"),
        (json!({"name":123}), "name", "invalid"),
        (json!({"name":Value::Null}), "name", "invalid"),
        (json!({"name":"Extra","extra":"x"}), "extra", "invalid"),
        (
            json!({"name":"Null slug","slug":Value::Null}),
            "slug",
            "invalid",
        ),
        (
            json!({"name":"Reserved","slug":"settings"}),
            "slug",
            "invalid",
        ),
        (
            json!({"name":"Bad key","idempotency_key":"not-a-uuid"}),
            "idempotency_key",
            "invalid",
        ),
        (
            json!({"name":"Null key","idempotency_key":Value::Null}),
            "idempotency_key",
            "invalid",
        ),
        (
            json!({"name":"Bad vis","visibility":123}),
            "visibility",
            "invalid",
        ),
        (
            json!({"name":"Null vis","visibility":Value::Null}),
            "visibility",
            "invalid",
        ),
        (
            json!({"name":"a".repeat(101),"slug":"ascii-over-limit"}),
            "name",
            "too_long",
        ),
        (json!({"name":"é".repeat(101)}), "name", "too_long"),
    ]
}

async fn assert_create_invalid_cases(server: &Server, agent: &Value) {
    for (arguments, expected_field, expected_reason) in create_invalid_cases() {
        let rejected = call_error(server, agent, "create_space", arguments.clone()).await;
        assert_eq!(rejected["code"], "validation.failed", "{rejected}");
        let errors = rejected["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{rejected}");
        assert_eq!(errors[0]["field"], expected_field, "{rejected}");
        assert_eq!(errors[0]["code"], expected_reason, "{rejected}");
        let detail = errors[0]["detail"].as_str().unwrap();
        assert!(!detail.is_empty(), "{rejected}");
        if expected_reason != "too_long" && arguments.get("slug") != Some(&json!("settings")) {
            assert!(detail.contains(expected_field), "{rejected}");
        }
        assert!(rejected["detail"].is_string(), "{rejected}");
    }
}

async fn assert_create_multi_error(server: &Server, agent: &Value) {
    for (arguments, expected) in [
        (
            json!({"extra": true, "slug": 7}),
            vec![
                ("extra", "invalid"),
                ("slug", "invalid"),
                ("name", "required"),
            ],
        ),
        (
            json!({"session_id": 7, "agent_id": false, "extra": true, "slug": 7}),
            vec![
                ("session_id", "invalid"),
                ("agent_id", "invalid"),
                ("extra", "invalid"),
                ("slug", "invalid"),
                ("name", "required"),
            ],
        ),
        (
            json!({"name":"Org","session_id":7,"visibility":"public"}),
            vec![("session_id", "invalid"), ("visibility", "invalid")],
        ),
    ] {
        let multi = call_error(server, agent, "create_space", arguments).await;
        assert_eq!(multi["code"], "validation.failed", "{multi}");
        let errors = multi["errors"].as_array().unwrap();
        assert_eq!(errors.len(), expected.len(), "{multi}");
        for (field, reason) in expected {
            let entry = errors
                .iter()
                .find(|error| error["field"] == field)
                .unwrap_or_else(|| panic!("missing field {field} in {multi}"));
            assert_eq!(entry["code"], reason, "{multi}");
            assert!(
                entry["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains(field)),
                "{multi}"
            );
        }
    }
}

async fn assert_create_unknown_field_count_cap(server: &Server, agent: &Value) {
    let mut seventeen = serde_json::Map::from_iter([("name".to_owned(), json!("Seventeen"))]);
    for index in 0..17 {
        seventeen.insert(format!("extra_{index:02}"), json!(true));
    }
    let one_omitted = call_error(server, agent, "create_space", Value::Object(seventeen)).await;
    assert_eq!(one_omitted["code"], "validation.failed", "{one_omitted}");
    let one_errors = one_omitted["errors"].as_array().unwrap();
    assert_eq!(one_errors.len(), 17, "{one_omitted}");
    assert!(
        one_errors.contains(&json!({
            "field": "arguments",
            "code": "invalid",
            "detail": "1 more unknown argument omitted.",
        })),
        "{one_omitted}"
    );

    let mut many = serde_json::Map::from_iter([("slug".to_owned(), json!(7))]);
    for index in 0..40 {
        many.insert(format!("unknown_{index:02}"), json!(true));
    }
    let capped = call_error(server, agent, "create_space", Value::Object(many)).await;
    assert_eq!(capped["code"], "validation.failed", "{capped}");
    let errors = capped["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 19, "{capped}");
    assert!(
        errors.contains(&json!({
            "field": "arguments",
            "code": "invalid",
            "detail": "24 more unknown arguments omitted.",
        })),
        "{capped}"
    );
    for (field, code) in [("name", "required"), ("slug", "invalid")] {
        assert!(
            errors
                .iter()
                .any(|entry| entry["field"] == field && entry["code"] == code),
            "missing {field} error in {capped}"
        );
    }
    assert!(capped.to_string().len() < 4096, "{capped}");
}

async fn assert_create_unknown_field_name_cap(server: &Server, agent: &Value) {
    for key in [
        "x".repeat(1024),
        format!("{}🚀🚀", "a".repeat(60)),
        "🚀".repeat(512),
    ] {
        let mut map = serde_json::Map::from_iter([("name".to_owned(), json!("Long key"))]);
        map.insert(key, json!(true));
        let rejected = call_error(server, agent, "create_space", Value::Object(map)).await;
        assert_eq!(rejected["code"], "validation.failed", "{rejected}");
        let errors = rejected["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{rejected}");
        let field = errors[0]["field"].as_str().unwrap();
        assert!(field.len() <= 64, "field too long: {field}");
        assert!(field.ends_with("..."), "expected ellipsis in {field}");
        assert_eq!(errors[0]["code"], "invalid", "{rejected}");
        assert_eq!(
            errors[0]["detail"],
            format!("Unknown argument `{field}`."),
            "{rejected}"
        );
        assert_eq!(
            rejected["detail"],
            format!("Unknown argument `{field}`."),
            "{rejected}"
        );
        assert!(rejected.to_string().len() < 1024, "{rejected}");
    }
}

async fn assert_create_idempotency(server: &Server, person: &Value, agent: &Value) {
    let before_count = list_page(server, person, &namespace_path("/spaces"), &[]).await["items"]
        .as_array()
        .unwrap()
        .len();
    let key = uuid::Uuid::now_v7().to_string();
    let refused = call_error(
        server,
        agent,
        "create_space",
        json!({"name": "Taken", "slug": "agent-planning", "idempotency_key": key}),
    )
    .await;
    assert_eq!(refused["code"], "space.slug_taken", "{refused}");
    let first = call(
        server,
        agent,
        "create_space",
        json!({"name": "Idempotent space", "idempotency_key": key}),
    )
    .await;
    let replayed = call(
        server,
        agent,
        "create_space",
        json!({"name": "Idempotent space", "idempotency_key": key, "session_id": "retry-session"}),
    )
    .await;
    assert_eq!(replayed["space"], first["space"]);
    assert_eq!(
        replayed["session_start"]["binding"]["session"],
        "retry-session"
    );
    let reused = call_error(
        server,
        agent,
        "create_space",
        json!({"name": "Different space", "idempotency_key": key}),
    )
    .await;
    assert_eq!(reused["code"], "idempotency.key_reused", "{reused}");
    assert_eq!(
        list_page(server, person, &namespace_path("/spaces"), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        before_count + 1
    );
}

fn assert_checkpoint_refusal(problem: &Value, error: &Value, field: &str, code: &str) {
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"].as_array().unwrap().len(), 1);
    assert_eq!(error["errors"][0]["field"], field);
    assert_eq!(error["errors"][0]["code"], code);
    if field == "body" {
        let detail =
            "T-1's checkpoint is 20,001 characters; the limit is 20,000. Store the rest as a file.";
        assert_eq!(problem["errors"][0]["detail"], detail);
        assert_eq!(error["errors"][0]["detail"], detail);
        assert_eq!(error["detail"], detail);
    }
}

#[tokio::test]
async fn call_session_start_selects_space_and_returns_rules_and_map() {
    let server = two_people().await;
    let person = server.tokens().await;
    let client = server.register_client("Harbor").await;
    let code = server.approve_code(&client).await;
    let agent: Value = server
        .exchange_code(&client, &code)
        .await
        .json()
        .await
        .unwrap();
    let (annual, waiting, declined, removed) =
        setup_mcp_space_selection(&server, &person, &agent).await;

    let selected = call(
        &server,
        &agent,
        "get_session_start",
        json!({"space_id": annual["id"]}),
    )
    .await;
    assert_eq!(selected["space"]["id"], annual["id"]);
    assert_eq!(selected["rules"].as_array().unwrap().len(), 2);
    assert_eq!(selected["rules"][0]["path"], "a/rule-a");
    assert_eq!(selected["rules"][0]["ending"], RULE_AGENT_ENDING);
    assert_eq!(selected["rules"][1]["path"], "z/rule-b");
    assert_eq!(selected["rules"][1]["ending"], RULE_AGENT_ENDING);
    assert!(
        !selected["map"]["text"]
            .as_str()
            .unwrap()
            .contains("draft/proposed")
    );
    let text = selected["text"].as_str().unwrap();
    assert!(
        text.find("Rule A body.").unwrap() < text.find("Rule B body.").unwrap()
            && text.find("Rule B body.").unwrap()
                < text
                    .find(selected["map"]["text"].as_str().unwrap())
                    .unwrap()
    );

    assert_mcp_multi_and_refusals(&server, &agent, &waiting, &declined, &removed).await;
    assert_session_space_delivery(&server, &agent, &annual).await;
    server.stop().await;
}

async fn assert_session_space_delivery(server: &Server, agent: &Value, annual: &Value) {
    let spaces = call(server, agent, "list_spaces", json!({"session_id": "s4"})).await;
    assert_no_part5(&spaces);
    let ops = spaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["slug"] == "ops")
        .unwrap()
        .clone();
    let ops_task = call(
        server,
        agent,
        "start_task",
        json!({"space_id": ops["id"], "title": "Ops task", "session_id": "s-setup"}),
    )
    .await;
    let selected = call(
        server,
        agent,
        "get_session_start",
        json!({"space_id": annual["id"], "session_id": "s1"}),
    )
    .await;
    assert_eq!(selected["binding"]["session"], "s1");
    assert!(selected.get("next_calls").is_none());
    assert_eq!(selected["space"]["id"], annual["id"]);
    assert_eq!(selected["space_id"], annual["id"]);
    assert_eq!(
        selected["space_instruction"],
        "You are working in Annual plans. Stop using Personal context from any other space."
    );
    assert_no_part5(
        &call(
            server,
            agent,
            "list_tasks",
            json!({"space_id": annual["id"], "session_id": "s1"}),
        )
        .await,
    );
    assert_second_space_part5(server, agent, &ops, &ops_task).await;
    assert_http_hook_session_part5(server, agent, annual).await;
}

async fn assert_second_space_part5(server: &Server, agent: &Value, ops: &Value, ops_task: &Value) {
    let first_ops = invoke(
        server,
        agent,
        "list_tasks",
        json!({"space_id": ops["id"], "session_id": "s1"}),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &first_ops,
        "space_context",
        ("Ops", "ops/rule", "Ops body."),
    );
    assert_no_part5(
        &call(
            server,
            agent,
            "list_tasks",
            json!({"space_id": ops["id"], "session_id": "s1"}),
        )
        .await,
    );
    let first_task = invoke(
        server,
        agent,
        "get_task",
        json!({"task_id": ops_task["task_id"], "session_id": "s2"}),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &first_task,
        "space_context",
        ("Ops", "ops/rule", "Ops body."),
    );
    assert_no_part5(
        &call(
            server,
            agent,
            "get_task",
            json!({"task_id": ops_task["task_id"], "session_id": "s2"}),
        )
        .await,
    );
}

async fn assert_http_hook_session_part5(server: &Server, agent: &Value, annual: &Value) {
    assert_no_part5(&call(server, agent, "list_people", json!({"session_id": "s4"})).await);
    let hook_res = request(
        server,
        agent,
        Method::GET,
        &namespace_path(&format!(
            "/session-start?session_id=s-hook&space={}",
            annual["id"].as_str().unwrap()
        )),
        Value::Null,
    )
    .await;
    assert_eq!(hook_res.status(), StatusCode::OK);
    assert_eq!(
        hook_res
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, no-store")
    );
    let hook_body: Value = hook_res.json().await.unwrap();
    assert_eq!(hook_body["rules"].as_array().unwrap().len(), 2);
    assert_eq!(hook_body["space_id"], annual["id"]);
    assert_eq!(
        hook_body["space_instruction"],
        "You are working in Annual plans. Stop using Personal context from any other space."
    );
    assert_no_part5(
        &call(
            server,
            agent,
            "list_tasks",
            json!({"space_id": annual["id"], "session_id": "s-hook"}),
        )
        .await,
    );
}

fn assert_no_part5(structured: &Value) {
    for field in ["rules", "map", "space_context", "session_start"] {
        assert!(structured.get(field).is_none(), "{structured}");
    }
}

fn assert_attached_part5(
    result: &Value,
    field: &str,
    (space_name, expected_path, expected_body): (&str, &str, &str),
) {
    assert_eq!(result["isError"], false, "{result}");
    let structured = &result["structuredContent"];
    assert!(structured.get("rules").is_none(), "{result}");
    assert!(structured.get("map").is_none(), "{result}");
    let other = if field == "space_context" {
        "session_start"
    } else {
        "space_context"
    };
    assert!(structured.get(other).is_none(), "{result}");
    let delivery = &structured[field];
    let instruction = format!(
        "You are working in {space_name}. Stop using Personal context from any other space."
    );
    assert_eq!(delivery["space_instruction"], instruction, "{result}");
    assert_eq!(delivery["space_id"], delivery["space"]["id"], "{result}");
    let rules = delivery["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 1, "{result}");
    assert_eq!(rules[0]["path"], expected_path, "{result}");
    assert_eq!(rules[0]["ending"], RULE_AGENT_ENDING, "{result}");
    assert!(!delivery["map"]["items"].as_array().unwrap().is_empty());
    let rendered = delivery["text"].as_str().unwrap();
    let pos_instruction = rendered.find(&instruction).unwrap();
    let pos_body = rendered.find(expected_body).unwrap();
    let pos_map = rendered
        .find(delivery["map"]["text"].as_str().unwrap())
        .unwrap();
    assert!(pos_instruction < pos_body && pos_body < pos_map, "{result}");
    let content = result["content"].as_array().unwrap();
    assert_eq!(
        content
            .iter()
            .filter(|block| block["text"].as_str() == Some(rendered))
            .count(),
        1,
        "{result}"
    );
}

async fn assert_mcp_multi_and_refusals(
    server: &Server,
    agent: &Value,
    waiting: &Value,
    declined: &Value,
    removed: &Value,
) {
    let multi = call(server, agent, "get_session_start", json!({})).await;
    assert_eq!(
        multi["text"],
        format!(
            "T-1 · Draft knowledge · Annual plans · Working\n\nHarbor works in Annual plans and Ops; ask {TEST_USERNAME} which one this session is for."
        )
    );
    for absent in ["space", "rules", "map"] {
        assert!(multi.get(absent).is_none());
    }
    let pending_start = call(
        server,
        agent,
        "get_session_start",
        json!({"space_id": waiting["id"]}),
    )
    .await;
    assert!(
        pending_start["status"]
            .as_str()
            .unwrap()
            .contains("Waiting space")
    );
    for absent in [
        "space", "rules", "map", "text", "work", "tasks", "more", "waiting",
    ] {
        assert!(pending_start.get(absent).is_none());
    }
    for (bad_id, expected_code) in [
        ("annual-plans", "not_found.generic"),
        (&uuid::Uuid::now_v7().to_string(), "not_found.generic"),
        (declined["id"].as_str().unwrap(), "agent.declined"),
        (removed["id"].as_str().unwrap(), "agent.disconnected"),
    ] {
        let error = call_error(
            server,
            agent,
            "get_session_start",
            json!({"space_id": bad_id}),
        )
        .await;
        assert_eq!(error["code"], expected_code);
    }
}

async fn setup_mcp_space_selection(
    server: &Server,
    person: &Value,
    agent: &Value,
) -> (Value, Value, Value, Value) {
    let annual = create_space_with_slug(server, person, "Annual plans", "annual-plans").await;
    let _ops = create_space_with_slug(server, person, "Ops", "ops").await;
    let waiting = create_space_with_slug(server, person, "Waiting space", "waiting").await;
    let declined = create_space_with_slug(server, person, "Declined space", "declined").await;
    let removed = create_space_with_slug(server, person, "Removed space", "removed").await;
    for slug in ["waiting", "declined"] {
        let res = request(
            server,
            person,
            Method::PATCH,
            &namespace_space_path(slug),
            json!({"agent_ok": true}),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
    }
    for slug in ["annual-plans", "ops", "removed"] {
        join_agent_in_space(server, person, agent, slug, "Harbor").await;
    }
    let harbor_id = named_agent_id(server, agent).await;
    assert_eq!(
        request(
            server,
            person,
            Method::DELETE,
            &format!("{}/agents/{harbor_id}", namespace_space_path("removed")),
            json!({"confirm": true}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    join_and_decline_gated(server, person, agent, &harbor_id, &declined).await;
    seed_mcp_knowledge_and_proposal(server, person, agent, &annual).await;
    (annual, waiting, declined, removed)
}

async fn join_and_decline_gated(
    server: &Server,
    person: &Value,
    agent: &Value,
    harbor_id: &str,
    declined: &Value,
) {
    for slug in ["waiting", "declined"] {
        let prompt = list_page(
            server,
            person,
            &format!("{}/join-prompt?tool=other", namespace_space_path(slug)),
            &[],
        )
        .await;
        let pending = call(
            server,
            agent,
            "join_space",
            json!({"name": "Harbor", "code": prompt["join_code"]}),
        )
        .await;
        assert_eq!(pending["join"], "pending");
    }
    assert_eq!(
        request(
            server,
            person,
            Method::POST,
            &namespace_path(&format!("/agents/{harbor_id}/decline")),
            json!({"space": declined["id"]}),
        )
        .await
        .status(),
        StatusCode::OK
    );
}

async fn seed_mcp_knowledge_and_proposal(
    server: &Server,
    person: &Value,
    agent: &Value,
    annual: &Value,
) {
    seed_space_rule(
        server,
        person,
        "annual-plans",
        ("z/rule-b", "Second", "Rule B body."),
    )
    .await;
    seed_space_rule(
        server,
        person,
        "annual-plans",
        ("a/rule-a", "First", "Rule A body."),
    )
    .await;
    seed_space_entry(
        server,
        person,
        "annual-plans",
        ("overview", "Overview", "Ref body."),
    )
    .await;
    seed_space_rule(server, person, "ops", ("ops/rule", "Ops", "Ops body.")).await;
    let task = call(
        server,
        agent,
        "start_task",
        json!({"space_id": annual["id"], "title": "Draft knowledge"}),
    )
    .await;
    let proposed = call(
        server,
        agent,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "create",
            "path": "draft/proposed",
            "summary": "Proposed",
            "content": "Unapproved body.",
            "rationale": "Draft",
        }),
    )
    .await;
    assert_eq!(proposed["status"], "pending");
}

#[tokio::test]
async fn call_join_space_returns_rules_and_map_only_when_admitted() {
    let server = two_people().await;
    let person = server.tokens().await;
    let client = server.register_client("Harbor").await;
    let code = server.approve_code(&client).await;
    let agent: Value = server
        .exchange_code(&client, &code)
        .await
        .json()
        .await
        .unwrap();
    let pending_space = create_space_with_slug(&server, &person, "Gated", "gated").await;
    let open_space = create_space_with_slug(&server, &person, "Open", "open").await;
    let res = request(
        &server,
        &person,
        Method::PATCH,
        &namespace_space_path("gated"),
        json!({"agent_ok": true}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    seed_space_rule(
        &server,
        &person,
        "open",
        ("policies/one", "Rule one", "Open rule body."),
    )
    .await;

    let gated_prompt = list_page(
        &server,
        &person,
        &format!("{}/join-prompt?tool=other", namespace_space_path("gated")),
        &[],
    )
    .await;
    let pending = call(
        &server,
        &agent,
        "join_space",
        json!({"name": "Harbor", "code": gated_prompt["join_code"]}),
    )
    .await;
    assert_eq!(pending["join"], "pending");
    for absent in ["rules", "map", "text"] {
        assert!(pending.get(absent).is_none());
    }
    let pending_start = call(
        &server,
        &agent,
        "get_session_start",
        json!({"space_id": pending_space["id"]}),
    )
    .await;
    assert!(pending_start["status"].as_str().unwrap().contains("Gated"));
    for absent in ["rules", "map", "text"] {
        assert!(pending_start.get(absent).is_none());
    }
    assert_admitted_join_replay(&server, &person, &agent, &open_space).await;
    assert_post_ok_and_readmit_part5(&server, &person, &agent, &open_space, &pending_space).await;
    server.stop().await;
}

async fn assert_post_ok_and_readmit_part5(
    server: &Server,
    person: &Value,
    agent: &Value,
    open_space: &Value,
    pending_space: &Value,
) {
    seed_space_rule(
        server,
        person,
        "gated",
        ("gated/rule", "Gated rule", "Gated rule body."),
    )
    .await;
    let harbor_id = named_agent_id(server, agent).await;
    let web = create_password_session_ok(server, DEVICE_A).await;
    approve_pending_space(server, &web, &harbor_id, &pending_space["id"]).await;
    let other_first = invoke(
        server,
        agent,
        "list_tasks",
        json!({"space_id": open_space["id"], "session_id": "s-post-ok"}),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &other_first,
        "space_context",
        ("Open", "policies/one", "Open rule body."),
    );
    let gated_s1 = json!({"space_id": pending_space["id"], "session_id": "s-post-ok"});
    let first_after_ok = invoke(
        server,
        agent,
        "list_tasks",
        gated_s1.clone(),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &first_after_ok,
        "session_start",
        ("Gated", "gated/rule", "Gated rule body."),
    );
    assert_eq!(
        first_after_ok["structuredContent"]["session_start"]["binding"]["session"],
        "s-post-ok"
    );
    let opening = &first_after_ok["structuredContent"]["session_start"]["text"];
    assert!(opening.as_str().unwrap().contains("No goals yet. Ask "));
    assert_no_part5(&call(server, agent, "list_tasks", gated_s1).await);
    let gated_s2 = json!({"space_id": pending_space["id"], "session_id": "s2"});
    let other_session = invoke(server, agent, "list_tasks", gated_s2, NEWEST_VERSION).await;
    assert_attached_part5(
        &other_session,
        "space_context",
        ("Gated", "gated/rule", "Gated rule body."),
    );
    assert_join_session_part5(server, person, agent).await;
    assert_readmit_across_sessions_part5(server, (person, &web), agent, pending_space, &harbor_id)
        .await;
}

async fn approve_pending_space(server: &Server, web: &Value, harbor_id: &str, space_id: &Value) {
    let ok = server
        .internal(
            Method::POST,
            &namespace_path(&format!("/agents/{harbor_id}/ok")),
            "127.0.0.1",
        )
        .bearer_auth(web["access_token"].as_str().unwrap())
        .json(&json!({"space": space_id}))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
}

async fn assert_join_session_part5(server: &Server, person: &Value, agent: &Value) {
    let open_join = create_space_with_slug(server, person, "Open join", "open-join").await;
    seed_space_rule(
        server,
        person,
        "open-join",
        ("join/rule", "Join rule", "Join rule body."),
    )
    .await;
    let open_join_prompt = list_page(
        server,
        person,
        &format!(
            "{}/join-prompt?tool=other",
            namespace_space_path("open-join")
        ),
        &[],
    )
    .await;
    let joined = call(
        server,
        agent,
        "join_space",
        json!({"code": open_join_prompt["join_code"], "session_id": "s-join"}),
    )
    .await;
    assert_eq!(joined["join"], "joined");
    assert_eq!(joined["binding"]["session"], "s-join");
    assert_eq!(
        joined["next_calls"],
        format!(
            "Pass agent_id {} and session_id s-join on every Lorebay call.",
            joined["binding"]["agent"].as_str().unwrap()
        )
    );
    assert_eq!(joined["rules"].as_array().unwrap().len(), 1);
    assert_no_part5(
        &call(
            server,
            agent,
            "list_tasks",
            json!({"space_id": open_join["id"], "session_id": "s-join"}),
        )
        .await,
    );
}

async fn assert_readmit_across_sessions_part5(
    server: &Server,
    (person, web): (&Value, &Value),
    agent: &Value,
    pending_space: &Value,
    harbor_id: &str,
) {
    let removed = request(
        server,
        person,
        Method::DELETE,
        &format!("{}/agents/{harbor_id}", namespace_space_path("gated")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let gated_prompt = list_page(
        server,
        person,
        &format!("{}/join-prompt?tool=other", namespace_space_path("gated")),
        &[],
    )
    .await;
    let rejoined = call(
        server,
        agent,
        "join_space",
        json!({"name": "Harbor", "code": gated_prompt["join_code"], "session_id": "s-post-ok"}),
    )
    .await;
    assert_eq!(rejoined["join"], "pending");
    approve_pending_space(server, web, harbor_id, &pending_space["id"]).await;
    let readmitted_s2 = invoke(
        server,
        agent,
        "list_tasks",
        json!({"space_id": pending_space["id"], "session_id": "s2"}),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &readmitted_s2,
        "session_start",
        ("Gated", "gated/rule", "Gated rule body."),
    );
    let invalidated_first = invoke(
        server,
        agent,
        "list_tasks",
        json!({"space_id": pending_space["id"], "session_id": "s-post-ok"}),
        NEWEST_VERSION,
    )
    .await;
    assert_attached_part5(
        &invalidated_first,
        "space_context",
        ("Gated", "gated/rule", "Gated rule body."),
    );
}

async fn assert_admitted_join_replay(
    server: &Server,
    person: &Value,
    agent: &Value,
    open_space: &Value,
) {
    let open_prompt = list_page(
        server,
        person,
        &format!("{}/join-prompt?tool=other", namespace_space_path("open")),
        &[],
    )
    .await;
    let key = uuid::Uuid::now_v7().to_string();
    for _ in 0..2 {
        let joined = call(
            server,
            agent,
            "join_space",
            json!({"code": open_prompt["join_code"], "idempotency_key": key}),
        )
        .await;
        assert_eq!(joined["join"], "joined");
        assert_eq!(joined["admission"]["space_id"], open_space["id"]);
        assert_eq!(joined["rules"].as_array().unwrap().len(), 1);
        assert_eq!(joined["rules"][0]["path"], "policies/one");
        assert_eq!(joined["rules"][0]["ending"], RULE_AGENT_ENDING);
        assert!(joined["text"].as_str().unwrap().contains("Open rule body."));
        assert_eq!(joined["map"]["items"].as_array().unwrap().len(), 2);
    }
}

async fn seed_space_entry(
    server: &Server,
    person: &Value,
    slug: &str,
    (path, summary, content): (&str, &str, &str),
) -> Value {
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{}/knowledge", namespace_space_path(slug)),
        json!({"path": path, "summary": summary, "content": content}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

async fn seed_space_rule(
    server: &Server,
    person: &Value,
    slug: &str,
    (path, summary, content): (&str, &str, &str),
) {
    let entry = seed_space_entry(server, person, slug, (path, summary, content)).await;
    let key = entry["key"].as_str().unwrap();
    let version = entry["version"].as_i64().unwrap();
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{}/knowledge/{key}/rule", namespace_space_path(slug)),
        json!({"version": version, "rule": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

enum DeliveryInstances {
    Restarting(Option<(usize, Box<Server>)>),
    Shared(Box<Server>, Box<Server>),
}

impl DeliveryInstances {
    async fn at(&mut self, index: usize) -> &Server {
        match self {
            Self::Shared(first, second) => {
                if index == 0 {
                    first
                } else {
                    second
                }
            }
            Self::Restarting(slot) => {
                let (current, server) = slot.take().unwrap();
                let next = if current == index {
                    server
                } else {
                    Box::new(Server::restart(server.stop().await).await)
                };
                &slot.insert((index, next)).1
            }
        }
    }

    async fn stop(self) {
        match self {
            Self::Shared(first, second) => {
                second.stop().await;
                first.stop().await;
            }
            Self::Restarting(slot) => {
                if let Some((_, server)) = slot {
                    server.stop().await;
                }
            }
        }
    }
}

#[tokio::test]
async fn list_tasks_delivers_space_context_across_instances() {
    let first = Server::start().await;
    let person = first.tokens().await;
    let agent = first.authorize_agent("Harbor").await.tokens;
    let space_a = create_space_with_slug(&first, &person, "Space A", "space-a").await;
    let space_b = create_space_with_slug(&first, &person, "Space B", "space-b").await;
    seed_space_rule(
        &first,
        &person,
        "space-a",
        ("a/rule", "Rule A", "Follow A."),
    )
    .await;
    join_agent_in_space(&first, &person, &agent, "space-a", "Harbor").await;
    join_agent_in_space(&first, &person, &agent, "space-b", "Harbor").await;

    let mut instances = match first.start_shared_postgres(|_| {}).await {
        Some(second) => DeliveryInstances::Shared(Box::new(first), Box::new(second)),
        None => DeliveryInstances::Restarting(Some((0, Box::new(first)))),
    };
    let tasks_a = format!("{}/tasks", namespace_space_path("space-a"));
    let first_a = http_tasks_json(instances.at(0).await, &agent, &tasks_a, true).await;
    assert_http_space_a_context(&first_a, &space_a);

    let mcp_b = invoke(
        instances.at(1).await,
        &agent,
        "list_tasks",
        json!({"space_id": space_b["id"]}),
        NEWEST_VERSION,
    )
    .await;
    assert_empty_space_b_context(&mcp_b, &space_b);

    let second_a = http_tasks_json(instances.at(0).await, &agent, &tasks_a, true).await;
    assert_http_space_a_context(&second_a, &space_a);

    let repeat_a = http_tasks_json(instances.at(1).await, &agent, &tasks_a, false).await;
    assert_eq!(repeat_a["items"], json!([]));
    assert_no_part5(&repeat_a);
    instances.stop().await;
}

async fn http_tasks_json(
    server: &Server,
    agent: &Value,
    path: &str,
    expect_private: bool,
) -> Value {
    let response = request(server, agent, Method::GET, path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    if expect_private {
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("private, no-store"),
            "delivery responses must not be cached"
        );
    }
    response.json::<Value>().await.unwrap()
}

fn assert_http_space_a_context(body: &Value, space_a: &Value) {
    assert_eq!(body["items"], json!([]));
    assert!(body.get("session_start").is_none());
    let context = &body["space_context"];
    let instruction =
        "You are working in Space A. Stop using Personal context from any other space.";
    assert_eq!(context["space_id"], space_a["id"]);
    assert_eq!(context["space_instruction"], instruction);
    let rules = context["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["path"], "a/rule");
    assert_eq!(rules[0]["ending"], RULE_AGENT_ENDING);
    assert!(
        context["text"].as_str().unwrap().contains("Follow A."),
        "rendered context must include the space rule"
    );
}

fn assert_empty_space_b_context(result: &Value, space_b: &Value) {
    assert_eq!(result["isError"], false, "{result}");
    let structured = &result["structuredContent"];
    assert_eq!(structured["items"], json!([]));
    assert!(structured.get("session_start").is_none());
    let context = &structured["space_context"];
    let instruction =
        "You are working in Space B. Stop using Personal context from any other space.";
    assert_eq!(context["space_id"], space_b["id"]);
    assert_eq!(context["space_instruction"], instruction);
    assert_eq!(context["rules"], json!([]));
    assert_eq!(context["map"]["items"], json!([]));
    assert_eq!(context["text"], instruction);
}

#[tokio::test]
async fn join_space_says_which_ids_to_pass_when_session_id_is_missing() {
    let server = Server::start().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let path = format!("{}/join-prompt?tool=other", namespace_space_path(SPACE));
    let prompt = list_page(&server, &person, &path, &[]).await;
    let client = server.register_client("Echo").await;
    let agent = exchange_client_with(&server, &client, &person, REDIRECT_URI, Some(false)).await;
    let join = json!({"name":"Echo","code":prompt["join_code"]});
    let joined = call(&server, &agent, "join_space", join).await;
    let id = joined["agent"]["id"].as_str().unwrap();
    let words = joined["next_calls"].as_str().unwrap();
    assert_eq!(
        words,
        format!(
            "Pass agent_id {id} on every Lorebay call. If this chat's start showed a Lorebay session_id, pass that as session_id too; if not, leave session_id out."
        )
    );
    let connection = joined["binding"]["connection"].as_str().unwrap();
    assert!(!words.contains(connection));
    assert!(joined["binding"].get("session").is_none());
    server.stop().await;
}

#[tokio::test]
async fn opening_tools_say_which_ids_to_pass_when_session_id_is_missing() {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let other = authorize_for(&server, &bob, "Other").await;
    let to = call(&server, &other, "list_spaces", json!({})).await["items"][0]["caller_person_id"]
        .clone();
    let agent = authorize_for(&server, &person, "Echo").await;
    let id = named_agent_id(&server, &agent).await;
    let mut task = Value::Null;
    for (tool, mut args) in [
        ("get_session_start", json!({})),
        ("start_task", json!({"title":"Draft summary"})),
        ("claim_task", json!({})),
        ("ask_question", json!({"question":"Which summary?"})),
        ("ask_approval", json!({"action":"Publish summary"})),
        ("offer_task", json!({"to":to})),
    ] {
        if tool != "claim_task" {
            args["space_id"] = json!(server.space_id());
        }
        if matches!(tool, "claim_task" | "ask_question" | "offer_task") {
            args["task_id"] = task.clone();
        }
        let answer = call(&server, &agent, tool, args).await;
        assert_eq!(
            answer["next_calls"],
            format!(
                "Pass agent_id {id} on every Lorebay call. If this chat's start showed a Lorebay session_id, pass that as session_id too; if not, leave session_id out."
            ),
            "{tool}"
        );
        if tool == "get_session_start" {
            assert!(answer["binding"]["connection"].is_string());
            assert!(answer["binding"].get("session").is_none());
        } else if tool == "start_task" {
            task = answer["task_id"].clone();
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn attached_session_start_leaves_out_session_when_session_id_is_missing() {
    let server = Server::start().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Harbor").await;
    let space = create_space_with_slug(&server, &person, "Gated", "gated").await;
    let changed = request(
        &server,
        &person,
        Method::PATCH,
        &namespace_space_path("gated"),
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let prompt = list_page(
        &server,
        &person,
        &format!("{}/join-prompt?tool=other", namespace_space_path("gated")),
        &[],
    )
    .await;
    let joined = call(
        &server,
        &agent,
        "join_space",
        json!({"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    let id = named_agent_id(&server, &agent).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    approve_pending_space(&server, &web, &id, &space["id"]).await;
    let first = invoke(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":space["id"]}),
        NEWEST_VERSION,
    )
    .await;
    let binding = &first["structuredContent"]["session_start"]["binding"];
    assert!(binding["connection"].is_string(), "{first}");
    assert!(binding.get("session").is_none(), "{first}");
    server.stop().await;
}

#[tokio::test]
async fn keyed_join_returns_same_link_when_name_is_taken() {
    let server = Server::start().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let _first = authorize_for(&server, &person, "Echo").await;
    let prompt = list_page(
        &server,
        &person,
        &format!("{}/join-prompt?tool=other", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    let client = server.register_client("Echo").await;
    let second = exchange_client_with(&server, &client, &person, REDIRECT_URI, Some(false)).await;
    let k1 = Uuid::now_v7().to_string();
    let first_wait = call(
        &server,
        &second,
        "join_space",
        json!({"name": "Echo", "code": prompt["join_code"], "idempotency_key": k1}),
    )
    .await;
    let repeated_key = call(
        &server,
        &second,
        "join_space",
        json!({"name": "Echo", "code": prompt["join_code"], "idempotency_key": k1}),
    )
    .await;
    let k2 = Uuid::now_v7().to_string();
    let second_wait = call(
        &server,
        &second,
        "join_space",
        json!({"name": "Echo", "code": prompt["join_code"], "idempotency_key": k2}),
    )
    .await;
    for answer in [&first_wait, &repeated_key, &second_wait] {
        assert_eq!(answer["outcome"], "waiting");
        assert_eq!(answer["waiting_on"], TEST_USERNAME);
        assert!(answer["short_link"].as_str().unwrap().contains("/c/"));
    }
    assert_eq!(repeated_key["short_link"], first_wait["short_link"]);
    assert_eq!(second_wait["short_link"], first_wait["short_link"]);
    confirm_agent_join(&server, &person, &first_wait).await;
    let after_confirm = call(
        &server,
        &second,
        "join_space",
        json!({"name": "Echo", "code": prompt["join_code"], "idempotency_key": k1}),
    )
    .await;
    assert_eq!(after_confirm["outcome"], "done", "{after_confirm}");
    assert_eq!(after_confirm["join"], "joined", "{after_confirm}");
}

#[tokio::test]
async fn join_space_restores_disconnected_agent_when_keyed_join_repeats_its_name() {
    let server = Server::start().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let first = authorize_for(&server, &person, "Echo").await;
    let id = named_agent_id(&server, &first).await;
    let disconnect = format!("{}/disconnect", agent_path(&id));
    let body = json!({"confirm": true});
    let response = request(&server, &person, Method::POST, &disconnect, body).await;
    assert_eq!(response.status(), StatusCode::OK);
    let path = format!("{}/join-prompt?tool=other", namespace_space_path(SPACE));
    let prompt = list_page(&server, &person, &path, &[]).await;
    let client = server.register_client("Echo").await;
    let second = exchange_client_with(&server, &client, &person, REDIRECT_URI, Some(false)).await;
    let join =
        |key: &str| json!({"name": "Echo", "code": prompt["join_code"], "idempotency_key": key});
    let key = Uuid::now_v7().to_string();
    let waiting = call(&server, &second, "join_space", join(&key)).await;
    assert_eq!(waiting["outcome"], "waiting", "{waiting}");
    confirm_agent_join(&server, &person, &waiting).await;
    assert_eq!(named_agent_id(&server, &second).await, id);
    server.stop().await;
}

#[tokio::test]
async fn join_space_renames_self_without_code_and_reports_both_names() {
    let (server, _person, agent) = tasks::setup().await;
    let id = named_agent_id(&server, &agent).await;
    let renamed = call(
        &server,
        &agent,
        "join_space",
        json!({"rename_of": id, "name": "Comet"}),
    )
    .await;
    assert_eq!(renamed["outcome"], "done");
    assert_eq!(renamed["join"], "joined");
    assert_eq!(renamed["agent"]["id"], id);
    assert_eq!(renamed["agent"]["name"], "Comet");
    assert_eq!(renamed["previous_name"], "Research agent");
    let started = call(&server, &agent, "get_session_start", json!({})).await;
    assert_eq!(started["agent"]["name"], "Comet");
    server.stop().await;
}

#[tokio::test]
async fn goal_proposal_and_decision_schemas_use_configured_text_lengths() {
    let server = Server::executable_configured(None, |config| {
        config["texts"]["title"] = json!(400);
        config["texts"]["note"] = json!(30000);
        config["texts"]["advanced"]["reason"] = json!(3000);
        config["texts"]["advanced"]["unit"] = json!(40);
    })
    .await;
    let (server, _, agent) = tasks::setup_on(server).await;
    let response = mcp_call(
        &server,
        "tools/list",
        NEWEST_VERSION,
        agent["access_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed: Value = response.json().await.unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    let schema = |name| &tools.iter().find(|tool| tool["name"] == name).unwrap()["inputSchema"]["properties"];
    let proposal = schema("propose_goal");
    let target = &proposal["checks"]["items"]["properties"]["target"]["properties"];
    let parts = &proposal["outcome"]["properties"]["parts"]["items"];
    for (field, limit) in [
        (&proposal["title"], 400),
        (&target["name"], 400),
        (&target["unit"], 40),
        (&proposal["budget"]["properties"]["unit"], 40),
        (&parts["properties"]["quoted"], 3000),
        (&parts["properties"]["inferred"], 3000),
        (&parts["oneOf"][0]["properties"]["quoted"], 3000),
        (&parts["oneOf"][1]["properties"]["inferred"], 3000),
        (&schema("approve_goal")["quote"], 30000),
        (&schema("decline_goal")["quote"], 30000),
        (&schema("decline_goal")["reason"], 3000),
        (
            &schema("ask_approval")["arguments"]["properties"]["reason"],
            3000,
        ),
    ] {
        assert_eq!(field["maxLength"], limit, "{field}");
    }
    server.stop().await;
}

#[tokio::test]
async fn start_task_and_schema_use_configured_title_length() {
    let server = Server::executable_configured(None, |config| {
        config["texts"]["title"] = json!(400);
        config["texts"]["note"] = json!(30000);
    })
    .await;
    let (server, person, agent) = tasks::setup_on(server).await;
    let created = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":"\u{4e2d}".repeat(400)}),
    )
    .await;
    let stored = tasks::read(&server, &person, created["key"].as_str().unwrap()).await;
    assert_eq!(stored["title"], "\u{4e2d}".repeat(400));
    let error = call_error(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":"\u{4e2d}".repeat(401)}),
    )
    .await;
    let detail = error["errors"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("401") && detail.contains("400"), "{error}");
    let response = mcp_call(
        &server,
        "tools/list",
        NEWEST_VERSION,
        agent["access_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed: Value = response.json().await.unwrap();
    let schema = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "start_task")
        .unwrap();
    assert_eq!(
        schema["inputSchema"]["properties"]["title"]["maxLength"],
        400
    );
    let checkpoint = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "add_checkpoint")
        .unwrap();
    assert!(
        checkpoint["description"]
            .as_str()
            .unwrap()
            .contains("30000")
    );
    server.stop().await;
}
