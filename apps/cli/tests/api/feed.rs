use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    FakeServer, Server, api, assert_json_error, assert_success, assert_usage, body, create,
    list_items, next_command,
};

#[tokio::test]
async fn feed_add_mute_mutes_agent_by_name_and_repeats() {
    let server = Server::signed_in().await;
    let _ops = create(&server, "Ops").await;
    server.agent("Harbor").await;

    let added = server.run(&["feed", "add-mute", "Harbor"]).await;
    assert_success(&added);
    assert_eq!(String::from_utf8_lossy(&added.stdout), "Muted Harbor.\n");

    let repeated = server.run(&["feed", "add-mute", "Harbor"]).await;
    assert_success(&repeated);
    assert_eq!(
        String::from_utf8_lossy(&repeated.stdout),
        "Already muted Harbor.\n"
    );
}

#[tokio::test]
async fn feed_add_mute_resolves_goal_key_with_space() {
    let server = Server::signed_in().await;
    let ops = create(&server, "Ops").await;
    let goal_id = create_goal(&server, &ops).await;

    let added = server
        .run(&["feed", "add-mute", "G-1", "--space", &ops, "--json"])
        .await;
    assert_success(&added);
    let mute = body(&added);
    assert_eq!(mute["target"]["kind"], "goal");
    assert_eq!(mute["target"]["id"], goal_id);
}

#[tokio::test]
async fn feed_list_include_muted_shows_muted_cards() {
    let server = Server::signed_in().await;
    let fixture = seed_feed_mute_fixture(&server).await;
    mute_via_api(&server, json!({"agent": fixture.agent_id})).await;

    let muted_feed = server.run(&["feed", "list", "--json"]).await;
    assert_success(&muted_feed);
    assert!(
        !list_items(&muted_feed)
            .iter()
            .any(|card| card["record"]["key"] == "T-1")
    );

    let shown_muted = server
        .run(&["feed", "list", "--include-muted", "--json"])
        .await;
    assert_success(&shown_muted);
    assert!(
        list_items(&shown_muted)
            .iter()
            .any(|card| card["record"]["key"] == "T-1")
    );
}

#[tokio::test]
async fn feed_mutes_lists_goal_and_agent_targets() {
    let server = Server::signed_in().await;
    let fixture = seed_feed_mute_fixture(&server).await;
    mute_via_api(&server, json!({"agent": fixture.agent_id})).await;
    mute_via_api(&server, json!({"goal": fixture.goal_id})).await;

    let listed_human = server.run(&["feed", "mutes"]).await;
    assert_success(&listed_human);
    let table = String::from_utf8_lossy(&listed_human.stdout);
    let rows: Vec<_> = table.lines().collect();
    assert_eq!(rows[0], "Target\tKind\tID");
    assert!(rows[1].starts_with("G-1 · Ship v1\tgoal\t"), "{table}");
    assert!(rows[2].starts_with("Harbor\tagent\t"), "{table}");

    let listed_json = server.run(&["feed", "mutes", "--json"]).await;
    assert_success(&listed_json);
    let mutes = list_items(&listed_json);
    assert_eq!(mutes.len(), 2);
    assert_eq!(mutes[0]["target"]["kind"], "goal");
    assert_eq!(mutes[1]["target"]["kind"], "agent");
}

#[tokio::test]
async fn feed_remove_mute_unmutes_and_restores_feed_cards() {
    let server = Server::signed_in().await;
    let fixture = seed_feed_mute_fixture(&server).await;
    let mute = mute_via_api(&server, json!({"agent": fixture.agent_id})).await;
    let mute_id = mute["id"].as_str().unwrap_or_default();

    let removed = server.run(&["feed", "remove-mute", mute_id]).await;
    assert_success(&removed);
    assert_eq!(String::from_utf8_lossy(&removed.stdout), "Unmuted.\n");

    let after_remove = server.run(&["feed", "list", "--json"]).await;
    assert_success(&after_remove);
    assert!(
        list_items(&after_remove)
            .iter()
            .any(|card| card["record"]["key"] == "T-1")
    );
}

#[tokio::test]
async fn feed_add_mute_resolves_former_agent_with_space() {
    let server = Server::signed_in().await;
    let ops = create(&server, "Ops").await;
    server.agent("Harbor").await;

    let credentials = server.credentials();
    let members = server
        .json(
            Method::GET,
            &api(&format!("/namespaces/team/spaces/{ops}/members?kind=agent")),
            Value::Null,
            credentials["access_token"].as_str(),
        )
        .await;
    let agent_id = members["items"][0]["agents"][0]["agent"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    let removed = server
        .run(&["agent", "remove", &agent_id, "--space", &ops, "--yes"])
        .await;
    assert_success(&removed);

    let added = server
        .run(&["feed", "add-mute", &agent_id, "--space", &ops, "--json"])
        .await;
    assert_success(&added);
    let mute = body(&added);
    assert_eq!(mute["target"]["kind"], "agent");
    assert_eq!(mute["target"]["id"], agent_id);

    let listed = server.run(&["feed", "mutes"]).await;
    assert_success(&listed);
    let table = String::from_utf8_lossy(&listed.stdout);
    assert!(table.contains("Harbor\tagent\t"), "{table}");
}

struct FeedMuteFixture {
    goal_id: String,
    agent_id: String,
}

async fn seed_feed_mute_fixture(server: &Server) -> FeedMuteFixture {
    let ops = create(server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let goal_id = create_goal(server, &ops).await;

    let started = server
        .json(
            Method::POST,
            &api(&format!("/namespaces/team/spaces/{ops}/tasks")),
            json!({"title": "Check feed mutes"}),
            tokens["access_token"].as_str(),
        )
        .await;
    assert_eq!(started["key"], "T-1");

    let credentials = server.credentials();
    let members = server
        .json(
            Method::GET,
            &api(&format!("/namespaces/team/spaces/{ops}/members?kind=agent")),
            Value::Null,
            credentials["access_token"].as_str(),
        )
        .await;
    let agent_id = members["items"][0]["agents"][0]["agent"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    FeedMuteFixture { goal_id, agent_id }
}

async fn create_goal(server: &Server, space: &str) -> String {
    let set_goal = server
        .run(&[
            "goal",
            "set",
            "--space",
            space,
            "--title",
            "Ship v1",
            "--outcome",
            "Release v1 to users",
            "--check",
            "Checks green",
            "--due",
            "2027-12-31",
            "--json",
        ])
        .await;
    assert_success(&set_goal);
    body(&set_goal)["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

async fn mute_via_api(server: &Server, payload: Value) -> Value {
    let credentials = server.credentials();
    server
        .json(
            Method::POST,
            &api("/namespaces/team/feed/mutes"),
            payload,
            credentials["access_token"].as_str(),
        )
        .await
}

#[tokio::test]
async fn feed_help_keeps_mute_commands_when_feed_surface_is_off() {
    let fake = FakeServer::start().await;
    let mut mutes_only = fake.credentials();
    mutes_only["surfaces"] = json!(["web_api", "mutes"]);
    fake.save_credentials(&mutes_only);

    let help = fake.run(&["feed", "--help"]).await;
    assert_success(&help);
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("mutes"));
    assert!(stdout.contains("add-mute"));
    assert!(stdout.contains("remove-mute"));
    assert!(!stdout.contains("\n  list "));
}

#[tokio::test]
async fn feed_list_returns_unsupported_when_feed_surface_is_off() {
    let fake = FakeServer::start().await;
    let mut mutes_only = fake.credentials();
    mutes_only["surfaces"] = json!(["web_api", "mutes"]);
    fake.save_credentials(&mutes_only);

    let list_unsupported = fake.run(&["feed", "list", "--json"]).await;
    assert_json_error(&list_unsupported, 7, "server.feature_unsupported");
}

#[tokio::test]
async fn feed_mutes_returns_unsupported_when_mutes_surface_is_off() {
    let fake = FakeServer::start().await;
    let mut feed_only = fake.credentials();
    feed_only["surfaces"] = json!(["web_api", "feed"]);
    fake.save_credentials(&feed_only);

    let mutes_unsupported = fake.run(&["feed", "mutes", "--json"]).await;
    assert_json_error(&mutes_unsupported, 7, "server.feature_unsupported");
}

#[tokio::test]
async fn feed_list_preserves_include_muted_in_next_command() {
    let fake = FakeServer::start().await;
    mount_next_feed(&fake).await;

    let page = fake
        .run(&["feed", "list", "--include-muted", "--json"])
        .await;
    assert_success(&page);
    let next = next_command(&page).unwrap_or_default();
    assert!(next.contains("--include-muted"), "{next}");
}

#[tokio::test]
async fn feed_add_mute_requires_space_when_agent_name_is_ambiguous() {
    let fake = FakeServer::start().await;
    mount_duplicate_agents(&fake).await;

    let ambiguous = fake.run(&["feed", "add-mute", "Harbor", "--json"]).await;
    assert_usage(&ambiguous);
    let error: Value = serde_json::from_slice(&ambiguous.stderr).unwrap_or_default();
    let detail = error["detail"].as_str().unwrap_or_default();
    assert!(detail.contains("--space"), "{detail}");
}

async fn mount_next_feed(fake: &FakeServer) {
    let ns_root = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_root}/feed"),
        200,
        json!({
            "namespace": {"id": fake.namespace_id, "slug": "team", "name": "Team"},
            "items": [{
                "id": Uuid::now_v7(),
                "space": {"id": Uuid::now_v7(), "slug": "ops", "name": "Ops"},
                "record": {"kind": "space"},
                "newest_at": "2026-12-01T12:00:00Z",
                "first_at": "2026-12-01T12:00:00Z",
                "count": 1,
                "lines": [{"text": "Updated", "at": "2026-12-01T12:00:00Z"}]
            }],
            "total": 2,
            "next_before": {"at": "2026-12-01T12:00:00Z", "card": null}
        }),
    )
    .await;
}

async fn mount_duplicate_agents(fake: &FakeServer) {
    let ns_root = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_a = Uuid::now_v7().to_string();
    let space_b = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_root}/spaces"),
        200,
        json!({
            "items": [
                {"id": space_a, "slug": "ops", "name": "Ops", "role": "owner"},
                {"id": space_b, "slug": "sales", "name": "Sales", "role": "owner"}
            ],
            "next_cursor": null
        }),
    )
    .await;
    for (space_id, agent_id) in [(space_a, Uuid::now_v7()), (space_b, Uuid::now_v7())] {
        fake.mount_json(
            "GET",
            &format!("{ns_root}/spaces/{space_id}/members"),
            200,
            json!({
                "items": [{
                    "kind": "person",
                    "person": {"id": fake.person_id, "username": fake.username, "name": fake.username},
                    "role": "owner",
                    "agents": [{
                        "kind": "agent",
                        "agent": {"id": agent_id, "name": "Harbor"},
                        "role": "contributor",
                        "state": "active"
                    }]
                }],
                "counts": {"people": 1, "agents": 1, "by_role": {"owner": 1, "admin": 0, "contributor": 0, "viewer": 0}},
                "visibility": "private",
                "next_cursor": null
            }),
        )
        .await;
    }
}
