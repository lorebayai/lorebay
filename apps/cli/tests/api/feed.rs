use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    FakeServer, Server, api, assert_json_error, assert_success, assert_usage, body, create,
    list_items, next_command,
};

#[tokio::test]
async fn feed_mutes_add_list_remove_and_include_muted() {
    let server = Server::signed_in().await;
    let ops = seed_feed_mute_fixture(&server).await;

    let added_agent = server.run(&["feed", "add-mute", "Harbor"]).await;
    assert_success(&added_agent);
    assert_eq!(
        String::from_utf8_lossy(&added_agent.stdout),
        "Muted Harbor.\n"
    );

    let repeat_agent = server.run(&["feed", "add-mute", "Harbor"]).await;
    assert_success(&repeat_agent);
    assert_eq!(
        String::from_utf8_lossy(&repeat_agent.stdout),
        "Already muted Harbor.\n"
    );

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

    assert_goal_mute_list_and_unmute(&server, &ops).await;
}

async fn seed_feed_mute_fixture(server: &Server) -> String {
    let ops = create(server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let set_goal = server
        .run(&[
            "goal",
            "set",
            "--space",
            &ops,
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

    let started = server
        .json(
            Method::POST,
            &api(&format!("/namespaces/team/spaces/{ops}/tasks")),
            json!({"title": "Check feed mutes"}),
            tokens["access_token"].as_str(),
        )
        .await;
    assert_eq!(started["key"], "T-1");
    ops
}

async fn assert_goal_mute_list_and_unmute(server: &Server, ops: &str) {
    let added_goal = server
        .run(&["feed", "add-mute", "G-1", "--space", ops, "--json"])
        .await;
    assert_success(&added_goal);
    assert_eq!(body(&added_goal)["target"]["kind"], "goal");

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
    let agent_mute_id = mutes[1]["id"].as_str().unwrap_or_default().to_owned();

    let removed = server.run(&["feed", "remove-mute", &agent_mute_id]).await;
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
async fn feed_surface_gating_next_flag_and_ambiguous_agent() {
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

    let list_unsupported = fake.run(&["feed", "list", "--json"]).await;
    assert_json_error(&list_unsupported, 7, "server.feature_unsupported");

    let mut feed_only = fake.credentials();
    feed_only["surfaces"] = json!(["web_api", "feed"]);
    fake.save_credentials(&feed_only);

    let mutes_unsupported = fake.run(&["feed", "mutes", "--json"]).await;
    assert_json_error(&mutes_unsupported, 7, "server.feature_unsupported");

    let mut restored = fake.credentials();
    restored["surfaces"] = fake.default_discovery()["surfaces"].clone();
    fake.save_credentials(&restored);

    mount_next_feed(&fake).await;
    mount_duplicate_agents(&fake).await;

    let page = fake
        .run(&["feed", "list", "--include-muted", "--json"])
        .await;
    assert_success(&page);
    let next = next_command(&page).unwrap_or_default();
    assert!(next.contains("--include-muted"), "{next}");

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
