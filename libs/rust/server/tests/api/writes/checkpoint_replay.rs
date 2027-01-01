use std::net::SocketAddr;

use anyhow::{Context, Result};
use lorebay_core::{Caller, OrgRole, TaskTarget, TenantKind, delete_task};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::audit_events::support::{
    AuditedWorld, connect_agent, create_space, start_audited_server,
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
    delete_source(&world, slug, source_id).await?;
    let repeat = request_headers(world.public, "POST", &route, &body, &headers).await;
    let repeat = mounted_body(&repeat, 201);
    assert_eq!(repeat["checkpoint"]["id"], first["checkpoint"]["id"]);
    assert_eq!(repeat["used_task_ids"], first["used_task_ids"]);
    world.shutdown().await;
    Ok(())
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
    let path = format!("{base}/tasks/{task_id}");
    json_call(
        public,
        ("POST", &format!("{path}/claim")),
        agent,
        Value::Null,
        200,
    )
    .await;
    json_call(
        public,
        ("POST", &format!("{path}/finish")),
        agent,
        json!({"state":"done","result":{"headline":"Notes ready"}}),
        200,
    )
    .await;
    Ok(source)
}

async fn delete_source(world: &AuditedWorld, space: &str, task: &str) -> Result<()> {
    let caller = Caller::builder()
        .tenant_id(world.tenant_id.clone())
        .person_id(world.alice_id.clone())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .build();
    let target = TaskTarget {
        path_space: Some(space),
        task_id: task,
    };
    world
        .auth
        .library
        .run_write(async |write| delete_task(write, &caller, target).await)
        .await?;
    Ok(())
}
