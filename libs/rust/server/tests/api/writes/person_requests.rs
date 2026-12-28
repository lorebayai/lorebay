use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};

use lorebay_core::{
    AskHostRequest, Caller, HostRequestKind, HostRequestWords, HostTarget, LibraryState, OrgRole,
    TenantKind, ask_request, list_spaces,
};
use lorebay_http::PageSizes;
use lorebay_web_api::WebApiState;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{TestHostJoinKind, closable_server, close_server, promote_admin, signed_in_builder};
use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection, sign_in_config,
    users_file_builder,
};
use crate::listeners::{configure, serve};

struct T12Setup {
    alice: String,
    alice_id: String,
    bob: String,
    agent_a: String,
    agent_b: String,
    bob_id: String,
    task_id: String,
    asking_agent: Caller,
}

#[tokio::test]
async fn space_less_ask_request_answers_its_id_and_inbox_over_namespace_routes() {
    let mut fixture = Fixture::new().await;
    let (router, database) = closable_server(signed_in_builder(&mut fixture)).await;
    close_server(router, database).await;
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    configure(&mut fixture.config);
    let library = Arc::new(OnceLock::new());
    let startup_library = library.clone();
    let (serving, (public, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .request_kinds(vec![
                Arc::new(TestHostJoinKind(Mutex::new(None))) as Arc<dyn HostRequestKind>
            ])
            .initialize(move |state| {
                startup_library
                    .set(state.library().clone())
                    .map_err(|_| anyhow::anyhow!("library already set"))
            }),
    )
    .await;
    let addresses = (public.unwrap(), internal);
    let library = library.get().unwrap();
    let setup = setup_t12_actors(addresses, (&alice, bob), library).await;
    verify_space_less_ask_and_namespace_reads(addresses, library, &setup).await;
    promote_admin(&fixture, &setup.alice_id).await;
    let registry = json_call(
        internal,
        ("GET", "/v1/namespaces/team/agents?all=true"),
        &setup.alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(registry["resolved_requests"]["items"], json!([]));
    assert_eq!(registry["resolved_requests"]["private_spaces"], 0);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn setup_t12_actors(
    addresses: (SocketAddr, SocketAddr),
    (alice, bob): (&str, String),
    library: &LibraryState,
) -> T12Setup {
    let (space_id, slug, prompt, agent_a, agent_b, joined_agent_id) =
        connect_t12_space_and_agents(addresses, alice).await;
    let _ = space_id;
    let task = json_call(
        addresses.0,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{slug}/tasks"),
        ),
        &agent_a,
        json!({"title":"T12 task"}),
        201,
    )
    .await;
    let (alice_id, bob_id, tenant_id) = load_t12_ids(addresses, alice).await;
    let asking_agent = Caller::builder()
        .tenant_id(tenant_id)
        .tenant_kind(TenantKind::Org)
        .person_id(alice_id.clone())
        .org_role(Some(OrgRole::Admin))
        .agent(lorebay_core::AgentIdentity {
            id: joined_agent_id,
            name: "T12 Asker".into(),
        })
        .agent_sign_in_id(Uuid::now_v7().to_string())
        .build();
    let _ = list_spaces(
        library,
        &asking_agent,
        lorebay_core::PageOptions::new(None, None, PageSizes::default()).unwrap(),
        None,
    )
    .await
    .unwrap();
    let _ = prompt;
    T12Setup {
        alice: alice.to_owned(),
        alice_id,
        bob,
        agent_a,
        agent_b,
        bob_id,
        task_id: task["task_id"].as_str().unwrap().to_owned(),
        asking_agent,
    }
}

async fn connect_t12_space_and_agents(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
) -> (String, String, Value, String, String, String) {
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"T12 Space"}),
        201,
    )
    .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let slug = space["slug"].as_str().unwrap().to_owned();
    let prompt = json_call(
        addresses.1,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=other"),
        ),
        alice,
        Value::Null,
        200,
    )
    .await;
    let join_code = prompt["join_code"].as_str().unwrap();
    let browser = browser_session(addresses.1, "alice").await;
    let agent_a = oauth_agent_connection(addresses, &browser, &prompt, "T12 asker tool").await;
    let joined_a = join_space_agent(
        addresses.0,
        &agent_a,
        &space_id,
        ("T12 Asker", join_code, 200),
    )
    .await;
    let agent_b = oauth_agent_connection(addresses, &browser, &prompt, "T12 other tool").await;
    join_space_agent(
        addresses.0,
        &agent_b,
        &space_id,
        ("T12 Other", join_code, 200),
    )
    .await;
    (
        space_id,
        slug,
        prompt,
        agent_a,
        agent_b,
        joined_a["agent"]["id"].as_str().unwrap().to_owned(),
    )
}

async fn load_t12_ids(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
) -> (String, String, String) {
    let people = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/people"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let items = people["items"].as_array().unwrap();
    let alice_id = items.iter().find(|p| p["username"] == "alice").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let bob_id = items.iter().find(|p| p["username"] == "bob").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let namespace = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team"),
        alice,
        Value::Null,
        200,
    )
    .await;
    (
        alice_id,
        bob_id,
        namespace["id"].as_str().unwrap().to_owned(),
    )
}

async fn verify_space_less_ask_and_namespace_reads(
    addresses: (SocketAddr, SocketAddr),
    library: &LibraryState,
    setup: &T12Setup,
) {
    assert_t12_task_without_space_fails(library, setup).await;
    let asked = library
        .run_write(async |write| {
            ask_request(
                write,
                &setup.asking_agent,
                AskHostRequest {
                    kind: "test.host_join".into(),
                    space: None,
                    to: setup.bob_id.clone(),
                    target: Some(HostTarget {
                        kind: "vendor".into(),
                        id: "vendor-9".into(),
                        title: "Vendor 9".into(),
                    }),
                    words: HostRequestWords::Approval {
                        action: "Approve vendor 9".into(),
                        values: Vec::new(),
                        meanwhile: None,
                    },
                    task_id: None,
                    blocking: Some(true),
                },
            )
            .await
        })
        .await
        .unwrap();
    let req_id = asked.request.details.id.clone();
    assert!(asked.request.details.key.is_none());
    assert!(asked.say.is_none());
    assert!(asked.request.details.blocking);
    assert!(
        asked
            .inbox
            .as_deref()
            .is_some_and(|url| url.ends_with(&format!(
                "/inbox?namespace={}&request={req_id}",
                setup.asking_agent.tenant_id
            )))
    );
    check_t12_http_reads_and_approve(addresses, setup, &req_id).await;
}

async fn assert_t12_task_without_space_fails(library: &LibraryState, setup: &T12Setup) {
    let task_err = library
        .run_write(async |write| {
            ask_request(
                write,
                &setup.asking_agent,
                AskHostRequest {
                    kind: "test.host_join".into(),
                    space: None,
                    to: setup.bob_id.clone(),
                    target: None,
                    words: HostRequestWords::Approval {
                        action: "Bad ask".into(),
                        values: Vec::new(),
                        meanwhile: None,
                    },
                    task_id: Some(lorebay_types::Secret::from(setup.task_id.clone())),
                    blocking: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(task_err.code(), "validation.failed");
}

async fn check_t12_http_reads_and_approve(
    addresses: (SocketAddr, SocketAddr),
    setup: &T12Setup,
    req_id: &str,
) {
    let read_path = format!("/api/v1/namespaces/team/requests/{req_id}");
    for caller_token in [setup.bob.as_str(), setup.agent_a.as_str()] {
        let got = json_call(
            addresses.0,
            ("GET", &read_path),
            caller_token,
            Value::Null,
            200,
        )
        .await;
        assert_eq!(got["id"], req_id);
        assert!(got["space"].is_null());
        assert!(got["key"].is_null());
        assert_eq!(got["blocking"], true);
        assert_eq!(
            got["target"],
            json!({"kind":"vendor", "id":"vendor-9", "key":null, "short_link":null,
                "title":"Vendor 9", "version":1})
        );
    }
    let denied = json_call(
        addresses.0,
        ("GET", &read_path),
        &setup.agent_b,
        Value::Null,
        404,
    )
    .await;
    assert_eq!(denied["code"], "not_found.generic");

    check_link_outside_space(addresses, setup, req_id).await;
    let bob_browser = browser_session(addresses.1, "bob").await;
    let approved = json_call(
        addresses.1,
        (
            "POST",
            &format!("/v1/namespaces/team/requests/{req_id}/approve"),
        ),
        &bob_browser,
        json!({}),
        200,
    )
    .await;
    assert_eq!(approved["status"], "resolved");
}

async fn check_link_outside_space(
    addresses: (SocketAddr, SocketAddr),
    setup: &T12Setup,
    req_id: &str,
) {
    let read_path = format!("/api/v1/namespaces/team/requests/{req_id}");
    let request = json_call(
        addresses.0,
        ("GET", &read_path),
        &setup.bob,
        Value::Null,
        200,
    )
    .await;
    let short_link = request["short_link"].as_str().unwrap();
    let (_, token) = short_link.split_once("/r/").unwrap();
    let path = format!("/api/v1/namespaces/team/links/{token}");
    for caller in [setup.bob.as_str(), setup.agent_a.as_str()] {
        let link = json_call(addresses.0, ("GET", &path), caller, Value::Null, 200).await;
        assert_eq!(link["kind"], "request");
        assert_eq!(link["id"], req_id);
        assert!(link["key"].is_null());
        assert!(link["space"].is_null());
        let address = link["address"].as_str().unwrap();
        assert!(
            address.ends_with(&format!("/team?request={req_id}")),
            "{address}"
        );
    }
    let unknown = "/api/v1/namespaces/team/links/zzzzzzzz";
    let mut answers = Vec::new();
    for path in [unknown, path.as_str()] {
        let denied = json_call(addresses.0, ("GET", path), &setup.agent_b, Value::Null, 404).await;
        answers.push(denied);
    }
    assert_eq!(answers[0], answers[1]);
}
