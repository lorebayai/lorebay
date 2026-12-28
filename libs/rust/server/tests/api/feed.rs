use std::net::SocketAddr;
use std::time::Duration;

use chrono::DateTime;
use lorebay_database::{Database, DatabaseOptions};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::timeout;
use uuid::Uuid;

use crate::agent_creates::planner;
use crate::auth_boundary::mounted_body;
use crate::helpers::{
    Fixture, browser_session, json_call, mcp_tool_call, users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

const SPACE: &str = "/v1/namespaces/team/spaces/team";
const KNOWLEDGE: &str = "/v1/namespaces/team/spaces/team/knowledge";

#[tokio::test]
async fn feed_orders_folded_changes_across_the_clock_change() {
    with_feed(
        None,
        async |fixture, (public, internal), (person, agent)| {
            json_call(
                internal,
                ("PATCH", "/v1/me/profile"),
                person,
                json!({"time_zone":"Europe/Berlin"}),
                200,
            )
            .await;
            let guide = write_knowledge(internal, person, "guide").await;
            let path = format!("{KNOWLEDGE}/{}", guide["key"].as_str().unwrap());
            json_call(
                internal,
                ("PATCH", &path),
                person,
                json!({"version":1,"summary":"Updated guide"}),
                200,
            )
            .await;
            let id = &guide["id"];
            let is_entry = |change: &Value| &change["about"]["id"] == id;
            wait_for_feed(public, agent, |items| {
                changes(items).filter(|change| is_entry(change)).count() == 2
            })
            .await;

            date_knowledge_changes(fixture, id).await;
            let items = feed_items(public, agent).await;
            let link = guide["short_link"].as_str().unwrap();
            let ordered: Vec<_> = changes(&items)
                .filter(|change| is_entry(change))
                .map(|change| {
                    (
                        change["at"].as_str().unwrap(),
                        change["about"]["link"].as_str().unwrap(),
                    )
                })
                .collect();
            assert_eq!(
                ordered,
                [
                    ("2020-10-25T02:45+02:00", link),
                    ("2020-10-25T02:15+01:00", link),
                ]
            );
        },
    )
    .await;
}

async fn write_knowledge(internal: SocketAddr, person: &str, path: &str) -> Value {
    json_call(
        internal,
        ("POST", KNOWLEDGE),
        person,
        json!({"path":path,"summary":path,"content":"Body"}),
        201,
    )
    .await
}

#[tokio::test]
async fn feed_goal_changes_keep_the_task_address() {
    with_feed(
        Some("short_links"),
        async |_, (public, internal), (person, agent)| {
            let path = format!("{SPACE}/goals");
            let goal = json_call(
                internal,
                ("POST", &path),
                person,
                json!({
                    "title":"Launch plan", "outcome":"The team can use the release",
                    "checks":[{"wording":"The release is usable"}], "due":"2099-12-31"
                }),
                201,
            )
            .await;
            let task = tool(
                public,
                agent,
                "start_task",
                json!({
                    "space_id":goal["space"]["id"], "goal_id":goal["id"], "title":"Publish release"
                }),
            )
            .await;
            let standalone = tool(
                public,
                agent,
                "start_task",
                json!({"space_id":goal["space"]["id"], "title":"Write notes"}),
            )
            .await;
            let items = wait_for_feed(public, agent, |items| {
                task_start(items, &goal["id"]).is_some()
                    && task_start(items, &standalone["task_id"]).is_some()
            })
            .await;
            let about = &task_start(&items, &goal["id"]).unwrap()["about"];
            assert_eq!(about["kind"], "task");
            assert_eq!(about["id"], task["task_id"]);
            assert_eq!(about["key"], "T-1");
            assert!(
                about["link"]
                    .as_str()
                    .unwrap()
                    .ends_with("/team/team/tasks/T-1")
            );
            assert!(
                task_start(&items, &standalone["task_id"])
                    .unwrap()
                    .get("about")
                    .is_none()
            );
        },
    )
    .await;
}

fn task_start<'a>(items: &'a [Value], parent: &Value) -> Option<&'a Value> {
    items
        .iter()
        .filter(|item| &item["id"] == parent)
        .flat_map(|item| item["changes"].as_array().unwrap())
        .find(|change| change["what"] == "Started working")
}

async fn with_feed(
    unreleased: Option<&str>,
    test: impl AsyncFnOnce(&Fixture, (SocketAddr, SocketAddr), (&str, &str)),
) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    if let Some(surface) = unreleased {
        fixture.config.release.insert(surface.into(), false);
    }
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let addresses = (public.unwrap(), internal);
    let person = browser_session(internal, "alice").await;
    let (agent, _) = planner(addresses, &person, 200).await;
    test(&fixture, addresses, (&person, &agent)).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn date_knowledge_changes(fixture: &Fixture, entry: &Value) {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = Database::connect(&options).await.unwrap();
    let id = Uuid::parse_str(entry.as_str().unwrap()).unwrap();
    // Public writes use the current time, so set the projected times for the clock change.
    database
        .write(async |transaction| {
            for (subkind, at) in [
                ("knowledge_written", "2020-10-25T00:45:05Z"),
                ("knowledge_edited", "2020-10-25T01:15:00Z"),
            ] {
                let at = DateTime::parse_from_rfc3339(at).unwrap();
                let mut query = Query::update();
                query
                    .table(Alias::new("indexed_change"))
                    .value(Alias::new("event_time"), at)
                    .and_where(Expr::col(Alias::new("record_id")).eq(id))
                    .and_where(Expr::col(Alias::new("subkind")).eq(subkind));
                assert_eq!(transaction.execute(&query).await?.rows_affected(), 1);
            }
            Ok::<(), DbErr>(())
        })
        .await
        .unwrap();
    database.connection().clone().close().await.unwrap();
}

async fn wait_for_feed(
    public: SocketAddr,
    agent: &str,
    ready: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    timeout(Duration::from_secs(60), async {
        loop {
            let items = feed_items(public, agent).await;
            if ready(&items) {
                return items;
            }
            yield_now().await;
        }
    })
    .await
    .expect("timed out waiting for list_feed projection")
}

async fn feed_items(public: SocketAddr, agent: &str) -> Vec<Value> {
    let answer = tool(public, agent, "list_feed", json!({"period":"2020-10-25"})).await;
    answer["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|space| space["items"].as_array().unwrap().iter().cloned())
        .collect()
}

fn changes(items: &[Value]) -> impl Iterator<Item = &Value> {
    items
        .iter()
        .flat_map(|item| item["changes"].as_array().unwrap())
}

async fn tool(public: SocketAddr, agent: &str, name: &str, arguments: Value) -> Value {
    let response = mcp_tool_call(public, agent, name, arguments).await;
    let result = &mounted_body(&response, 200)["result"];
    assert!(result["structuredContent"].is_object(), "{response}");
    result["structuredContent"].clone()
}
