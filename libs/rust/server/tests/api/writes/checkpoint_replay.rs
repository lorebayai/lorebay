use std::net::SocketAddr;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::audit_events::support::{
    connect_agent, create_space, delete_task_in_host, start_audited_server,
};
use crate::auth_boundary::mounted_body;
use crate::helpers::json_call;
use crate::listeners::request_headers;

#[tokio::test]
async fn checkpoint_replays_after_deleting_source_named_by_key() -> Result<()> {
    let world = start_audited_server().await;
    let space = create_space(world.public, &world.alice, "Checkpoint work").await;
    let slug = space["slug"].as_str().unwrap();
    let agent = connect_agent((world.public, world.internal), "alice", slug, "Planner").await;
    let base = format!("/api/v1/namespaces/team/spaces/{slug}");
    let goal = json_call(
        world.public,
        ("POST", &format!("{base}/goals")),
        &world.alice,
        json!({"title":"Delivery","outcome":"Notes are ready","checks":[{"wording":"Notes are delivered"}],"due":"2099-12-31"}),
        201,
    )
    .await;
    let target = json_call(
        world.public,
        ("POST", &format!("{base}/tasks")),
        &agent,
        json!({"title":"Review notes","goal":goal["id"]}),
        201,
    )
    .await;
    let target = target["task_id"].as_str().unwrap();
    let source = finish_source(world.public, &agent, &base, target).await?;
    let source_id = source["task_id"].as_str().unwrap();
    let route = format!("{base}/tasks/{target}/checkpoints");
    let headers = format!(
        "Authorization: Bearer {agent}\r\nIdempotency-Key: {}\r\n",
        Uuid::now_v7()
    );
    let body = json!({"headline":"Reviewed notes","used":[{"task":source["key"],"version":1}]})
        .to_string();

    let first = request_headers(world.public, "POST", &route, &body, &headers).await;
    let first = mounted_body(&first, 201);
    assert_eq!(first["used_task_ids"], json!([source_id]));
    delete_task_in_host(&world, slug, source_id).await;
    let repeat = request_headers(world.public, "POST", &route, &body, &headers).await;
    let repeat = mounted_body(&repeat, 201);
    assert_eq!(repeat["checkpoint"]["id"], first["checkpoint"]["id"]);
    assert_eq!(repeat["used_task_ids"], first["used_task_ids"]);
    world.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn remove_blocker_replays_after_deleting_blocker() -> Result<()> {
    let world = start_audited_server().await;
    let space = create_space(world.public, &world.alice, "Blocker replay").await;
    let slug = space["slug"].as_str().unwrap();
    let agent = connect_agent((world.public, world.internal), "alice", slug, "Planner").await;
    let base = format!("/api/v1/namespaces/team/spaces/{slug}");
    let (task_id, by_key, by_id) = setup_canceled_blockers(world.public, &agent, &base).await?;
    let by_key_id = by_key["task_id"].as_str().unwrap();
    let by_key_ref = by_key["key"].as_str().unwrap();
    let by_id_id = by_id["task_id"].as_str().unwrap();

    let key_route = format!("{base}/tasks/{task_id}/blockers/{by_key_ref}");
    let key_headers = idempotency_headers(&world.alice);
    let first_by_key = request_headers(world.public, "DELETE", &key_route, "", &key_headers).await;
    let first_by_key = mounted_body(&first_by_key, 200);
    assert_eq!(first_by_key["outcome"], "done");
    assert_eq!(first_by_key["task_id"], task_id);

    let reused = request_headers(
        world.public,
        "DELETE",
        &format!("{base}/tasks/{task_id}/blockers/{by_id_id}"),
        "",
        &key_headers,
    )
    .await;
    assert_eq!(mounted_body(&reused, 422)["code"], "idempotency.key_reused");

    let id_route = format!("{base}/tasks/{task_id}/blockers/{by_id_id}");
    let id_headers = idempotency_headers(&world.alice);
    let first_by_id = request_headers(world.public, "DELETE", &id_route, "", &id_headers).await;
    let first_by_id = mounted_body(&first_by_id, 200);
    assert_eq!(first_by_id["outcome"], "done");
    assert_eq!(first_by_id["task_id"], task_id);
    assert_eq!(first_by_id["blocked_by"], json!([]));

    for blocker_id in [by_key_id, by_id_id] {
        delete_task_in_host(&world, slug, blocker_id).await;
    }
    for (route, headers) in [(&key_route, &key_headers), (&id_route, &id_headers)] {
        let repeat = request_headers(world.public, "DELETE", route, "", headers).await;
        let repeat = mounted_body(&repeat, 200);
        assert_eq!(repeat["outcome"], "done");
        assert_eq!(repeat["task_id"], task_id);
    }
    world.shutdown().await;
    Ok(())
}

fn idempotency_headers(token: &str) -> String {
    format!(
        "Authorization: Bearer {token}\r\nIdempotency-Key: {}\r\n",
        Uuid::now_v7()
    )
}

async fn setup_canceled_blockers(
    public: SocketAddr,
    agent: &str,
    base: &str,
) -> Result<(String, Value, Value)> {
    let parent = json_call(
        public,
        ("POST", &format!("{base}/tasks")),
        agent,
        json!({"title":"Parent"}),
        201,
    )
    .await;
    let parent_id = parent["task_id"].as_str().context("parent task ID")?;
    let by_key = json_call(
        public,
        ("POST", &format!("{base}/tasks")),
        agent,
        json!({"title":"Blocker by key"}),
        201,
    )
    .await;
    let by_id = json_call(
        public,
        ("POST", &format!("{base}/tasks")),
        agent,
        json!({"title":"Blocker by id"}),
        201,
    )
    .await;
    let by_key_id = by_key["task_id"].as_str().context("by_key task ID")?;
    let by_id_id = by_id["task_id"].as_str().context("by_id task ID")?;
    let blocked = json_call(
        public,
        ("POST", &format!("{base}/tasks")),
        agent,
        json!({"title":"Blocked","parent":parent_id,"blocked_by":[by_key_id, by_id_id]}),
        201,
    )
    .await;
    let task_id = blocked["task_id"]
        .as_str()
        .context("blocked task ID")?
        .to_owned();
    for blocker_id in [by_key_id, by_id_id] {
        json_call(
            public,
            ("POST", &format!("{base}/tasks/{blocker_id}/cancel")),
            agent,
            json!({"reason":{"code":"duplicate","words":"Duplicate work","of":parent_id},"confirm":true}),
            200,
        )
        .await;
    }
    Ok((task_id, by_key, by_id))
}

async fn finish_source(public: SocketAddr, agent: &str, base: &str, parent: &str) -> Result<Value> {
    let source = json_call(
        public,
        ("POST", &format!("{base}/tasks")),
        agent,
        json!({"title":"Deliver notes","parent":parent}),
        201,
    )
    .await;
    let task_id = source["task_id"].as_str().context("source task ID")?;
    let done = json!({"state":"done","result":{"headline":"Notes ready"}});
    for (action, body) in [("claim", Value::Null), ("finish", done)] {
        let path = format!("{base}/tasks/{task_id}/{action}");
        json_call(public, ("POST", &path), agent, body, 200).await;
    }
    Ok(source)
}
