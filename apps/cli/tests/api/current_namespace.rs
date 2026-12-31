use std::fs;

use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    CREDENTIALS_FILE, FakeServer, api, assert_json_error, assert_success, body, how_to_choose,
    list_items,
};

#[tokio::test]
async fn commands_keep_working_after_org_slug_changes() {
    let fake = FakeServer::start().await;
    fake.mount_json(
        "GET",
        &format!("/api{}", api("/namespaces")),
        200,
        json!({
            "items": [{"id": fake.namespace_id, "slug": "acme", "name": "Acme", "kind": "org", "role": "admin", "waiting_count": 0}],
            "next_cursor": null,
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("/api{}", api(&format!("/namespaces/{}/spaces", fake.namespace_id))),
        200,
        json!({"items": [{"id": Uuid::now_v7(), "slug": "plans", "name": "Plans"}], "next_cursor": null}),
    )
    .await;

    let listed = fake.run(&["namespace", "list"]).await;

    assert_success(&listed);
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let row = listed
        .lines()
        .find(|line| line.ends_with(&fake.namespace_id))
        .unwrap();
    assert!(row.starts_with("acme\t"), "{row}");
    let spaces = fake
        .run(&["space", "list", "--namespace", "acme", "--json"])
        .await;
    assert_success(&spaces);
    assert_eq!(list_items(&spaces)[0]["slug"], "plans");
}

#[tokio::test]
async fn login_and_space_use_make_their_namespace_current() {
    let (fake, personal_id) = two_namespaces().await;
    assert_eq!(current(&fake).await, "team");
    fake.mount_json(
        "GET",
        &format!("/api{}", api("/namespaces/alice/spaces/plans")),
        200,
        json!({"id": Uuid::now_v7(), "slug": "plans", "name": "Plans", "role": "admin", "namespace": {"id": personal_id}}),
    )
    .await;

    let used = fake.run(&["space", "use", "alice/plans"]).await;

    assert_success(&used);
    assert_eq!(current(&fake).await, "alice");
    fake.mount_device_login("team", &fake.namespace_id, "new-team-tok")
        .await;
    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
    assert_eq!(current(&fake).await, "team");
}

#[tokio::test]
async fn namespace_flag_picks_by_slug_or_id_for_one_command() {
    let (fake, personal_id) = two_namespaces().await;

    for name in ["alice", personal_id.as_str()] {
        let shown = fake.run(&["status", "--namespace", name, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["sign_in"]["namespace"]["slug"], "alice");
    }

    assert_eq!(current(&fake).await, "team");
    let refused = fake
        .run(&["space", "list", "--namespace", "nowhere", "--json"])
        .await;
    let error = assert_json_error(&refused, 2, "cli.usage");
    assert_eq!(error["detail"], how_to_choose("alice, team"));
}

#[tokio::test]
async fn logout_of_current_of_three_leaves_none_until_one_is_left() {
    let (fake, bob_id) = three_namespaces().await;
    fake.mount_json(
        "DELETE",
        &format!("/api{}", api("/sign-in")),
        200,
        json!({}),
    )
    .await;

    assert_success(&fake.run(&["logout"]).await);

    let others = how_to_choose("alice, bob");
    assert_eq!(refusal(&fake, 2, "cli.usage").await, others);
    let second = fake.run(&["logout", "--namespace", &bob_id]).await;
    assert_success(&second);
    assert_eq!(current(&fake).await, "alice");
}

#[tokio::test]
async fn reference_to_another_namespace_than_flag_changes_nothing() {
    let (fake, personal_id) = two_namespaces().await;
    mount_reference_task_and_comments(&fake, &personal_id).await;

    let comment = [
        "comment",
        "add",
        "team/plans#T-1",
        "--body",
        "Stray",
        "--json",
    ];
    for extra in [&[][..], &["--space", "plans"]] {
        let arguments = [&comment, extra, &["--namespace", "alice"]].concat();
        assert_json_error(&fake.run(&arguments).await, 4, "not_found.generic");
    }
    for target in ["team/plans#T-1", "alice/plans#T-1"] {
        let listed = fake.run(&["comment", "list", target, "--json"]).await;
        assert_success(&listed);
        assert!(list_items(&listed).is_empty());
    }
}

async fn mount_reference_task_and_comments(fake: &FakeServer, personal_id: &str) {
    let team_space_id = Uuid::now_v7().to_string();
    let alice_space_id = Uuid::now_v7().to_string();
    Mock::given(method("GET"))
        .and(path(format!(
            "/api{}",
            api("/namespaces/team/spaces/plans/tasks/T-1")
        )))
        .and(header("authorization", "Bearer alice-access-token"))
        .respond_with(ResponseTemplate::new(404).set_body_json(
            json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."}),
        ))
        .mount(&fake.server)
        .await;
    for (slug, id, token, space_id, ns_id) in [
        (
            "team",
            &team_space_id,
            fake.access_token.as_str(),
            &team_space_id,
            fake.namespace_id.as_str(),
        ),
        (
            "alice",
            &alice_space_id,
            "alice-access-token",
            &alice_space_id,
            personal_id,
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(format!(
                "/api{}",
                api(&format!("/namespaces/{slug}/spaces/plans/tasks/T-1"))
            )))
            .and(header("authorization", format!("Bearer {token}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"key": "T-1", "space": {"id": id}})),
            )
            .mount(&fake.server)
            .await;
        fake.mount_json(
            "GET",
            &format!(
                "/api{}",
                api(&format!(
                    "/namespaces/{ns_id}/spaces/{space_id}/tasks/T-1/comments"
                ))
            ),
            200,
            json!({"items": [], "next_cursor": null}),
        )
        .await;
    }
}

#[tokio::test]
async fn credentials_of_an_earlier_build_ask_for_one_sign_in() {
    let fake = FakeServer::start().await;
    let path = fake.home.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let current = saved.as_object_mut().unwrap().remove("current").unwrap();
    saved["current_server"] = current["server"].clone();
    fs::write(&path, saved.to_string()).unwrap();
    refusal(&fake, 3, "cli.login_required").await;

    fake.mount_device_login("team", &fake.namespace_id, "new-tok")
        .await;
    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/spaces", fake.namespace_id))
        ),
        200,
        json!({"items": [], "next_cursor": null}),
    )
    .await;
    assert_success(&fake.run(&["space", "list"]).await);
}

#[tokio::test]
async fn sign_in_ended_by_server_switches_nothing() {
    let (fake, _) = two_namespaces().await;
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/spaces", fake.namespace_id))
        ),
        401,
        json!({
            "code": "cli_sign_in.ended",
            "status": 401,
            "exit_code": 3,
            "detail": "This sign-in has ended.",
        }),
    )
    .await;

    let met = refusal(&fake, 3, "cli_sign_in.ended").await;

    let others = how_to_choose("alice");
    assert!(met.ends_with(&others), "{met}");
    assert_eq!(refusal(&fake, 2, "cli.usage").await, others);
}

async fn two_namespaces() -> (FakeServer, String) {
    let fake = FakeServer::start().await;
    let personal_id = Uuid::now_v7().to_string();
    let mut team = fake.credentials();
    team["surfaces"] = json!(["web_api", "cli_sign_in", "oauth", "comments"]);
    let mut alice = team.clone();
    alice["id"] = json!(Uuid::now_v7());
    alice["namespace"] = json!("alice");
    alice["namespace_id"] = json!(personal_id);
    alice["access_token"] = json!("alice-access-token");
    let path = fake.home.home().join(CREDENTIALS_FILE);
    fs::write(
        &path,
        json!({
            "current": {"server": team["bases"]["api"], "namespace": fake.namespace_id},
            "sign_ins": [alice, team],
        })
        .to_string(),
    )
    .unwrap();
    fake.mount_namespace_reads().await;
    for ns_ref in ["alice", personal_id.as_str()] {
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}"))),
            200,
            json!({"id": personal_id, "slug": "alice", "name": "Alice", "kind": "personal", "person_id": fake.person_id}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}/people"))),
            200,
            json!({"items": [{"id": fake.person_id, "username": fake.username, "name": fake.username}], "next_cursor": null}),
        )
        .await;
    }
    (fake, personal_id)
}

async fn three_namespaces() -> (FakeServer, String) {
    let (fake, _) = two_namespaces().await;
    let bob_id = Uuid::now_v7().to_string();
    let path = fake.home.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut bob = saved["sign_ins"][0].clone();
    bob["id"] = json!(Uuid::now_v7());
    bob["namespace"] = json!("bob");
    bob["namespace_id"] = json!(bob_id);
    saved["sign_ins"].as_array_mut().unwrap().push(bob);
    fs::write(&path, saved.to_string()).unwrap();
    for ns_ref in ["bob", bob_id.as_str()] {
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}"))),
            200,
            json!({"id": bob_id, "slug": "bob", "name": "Bob", "kind": "org", "person_id": fake.person_id}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}/people"))),
            200,
            json!({"items": [{"id": fake.person_id, "username": fake.username, "name": fake.username}], "next_cursor": null}),
        )
        .await;
    }
    (fake, bob_id)
}

async fn current(fake: &FakeServer) -> String {
    let status = fake.run(&["status", "--json"]).await;
    assert_success(&status);
    body(&status)["sign_in"]["namespace"]["slug"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn refusal(fake: &FakeServer, exit: i32, code: &str) -> String {
    let refused = fake.run(&["space", "list", "--json"]).await;
    let error = assert_json_error(&refused, exit, code);
    error["detail"].as_str().unwrap().to_owned()
}
