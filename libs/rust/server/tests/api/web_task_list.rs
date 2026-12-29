use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

const SPACES: &str = "/v1/namespaces/team/spaces";
const EXPECTED_GROUPS: [&str; 5] = [
    "waiting_on_you",
    "needs_a_look",
    "working",
    "planned",
    "done",
];

struct World {
    fixture: Fixture,
    serving: JoinHandle<anyhow::Result<()>>,
    public: SocketAddr,
    internal: SocketAddr,
    alice: String,
    bob: String,
    carol: String,
    dave: String,
}

impl World {
    async fn start() -> Self {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        let names = &["alice", "bob", "carol", "dave"];
        let users = write_users_file(fixture.directory.path(), "users.json", names);
        fixture.config.users_file = Some(users);
        let (serving, (public, internal, _)) =
            serve(users_file_builder(fixture.config.clone())).await;
        let alice = browser_session(internal, "alice").await;
        let bob = browser_session(internal, "bob").await;
        let carol = browser_session(internal, "carol").await;
        let dave = browser_session(internal, "dave").await;
        Self {
            fixture,
            serving,
            public: public.unwrap(),
            internal,
            alice,
            bob,
            carol,
            dave,
        }
    }

    async fn create_space(
        &self,
        name: &str,
        members: &[(&str, &str)],
        agent_name: &str,
    ) -> (String, String) {
        let body = json!({"name": name, "agent_ok": false, "agent_role": "contributor"});
        let created = json_call(self.internal, ("POST", SPACES), &self.alice, body, 201).await;
        let slug = created["slug"].as_str().unwrap().to_owned();
        let members_path = format!("{SPACES}/{slug}/members");
        for (person, role) in members {
            let body = json!({"person": person, "role": role});
            json_call(
                self.internal,
                ("POST", &members_path),
                &self.alice,
                body,
                201,
            )
            .await;
        }
        let prompt_path = format!("{SPACES}/{slug}/join-prompt?tool=other");
        let prompt = json_call(
            self.internal,
            ("GET", &prompt_path),
            &self.alice,
            Value::Null,
            200,
        )
        .await;
        let addrs = (self.public, self.internal);
        let token = oauth_agent_connection(addrs, &self.alice, &prompt, agent_name).await;
        let code = prompt["join_code"].as_str().unwrap();
        let space_id = prompt["space"]["id"].as_str().unwrap();
        join_space_agent(self.public, &token, space_id, (agent_name, code, 200)).await;
        (slug, token)
    }

    async fn member_ids(&self, space: &str) -> BTreeMap<String, String> {
        let path = format!("{SPACES}/{space}/members");
        let list = json_call(self.internal, ("GET", &path), &self.alice, Value::Null, 200).await;
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["person"]["username"].as_str().unwrap().to_owned(),
                    m["person"]["id"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    async fn stop(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

async fn new_task_pair(
    public: SocketAddr,
    space: &str,
    agent: &str,
    body: Value,
) -> (String, String) {
    let path = format!("/api{SPACES}/{space}/tasks");
    let created = json_call(public, ("POST", &path), agent, body, 201).await;
    (
        created["key"].as_str().unwrap().to_owned(),
        created["task_id"].as_str().unwrap().to_owned(),
    )
}

async fn new_task(public: SocketAddr, space: &str, agent: &str, body: Value) -> String {
    new_task_pair(public, space, agent, body).await.0
}

async fn finish_task(public: SocketAddr, space: &str, agent: &str, key: &str, body: Value) {
    let path = format!("/api{SPACES}/{space}/tasks/{key}/finish");
    json_call(public, ("POST", &path), agent, body, 200).await;
}

async fn ask(public: SocketAddr, space: &str, agent: &str, body: Value) -> String {
    let path = format!("/api{SPACES}/{space}/requests/ask");
    let created = json_call(public, ("POST", &path), agent, body, 201).await;
    created["id"].as_str().unwrap().to_owned()
}

async fn collect_group_keys(
    internal: SocketAddr,
    token: &str,
    space: &str,
    group: &str,
    first_cursor: Option<&str>,
) -> Vec<String> {
    let mut keys = Vec::new();
    let mut cursor = first_cursor.map(str::to_owned);
    while let Some(current) = cursor.take() {
        let path = format!("{SPACES}/{space}/tasks?group={group}&limit=2&cursor={current}");
        let page = json_call(internal, ("GET", &path), token, Value::Null, 200).await;
        for item in page["items"].as_array().unwrap() {
            keys.push(item["key"].as_str().unwrap().to_owned());
        }
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    keys
}

async fn seed_five_groups(world: &World, space: &str, agent: &str) {
    let ids = world.member_ids(space).await;
    let work = |title: &str| json!({"title": title});
    let (_, w1_id) = new_task_pair(world.public, space, agent, work("Work 1")).await;
    let (_, w2_id) = new_task_pair(world.public, space, agent, work("Work 2")).await;
    new_task(world.public, space, agent, work("Work 3")).await;
    for label in ["Wait 1", "Wait 2", "Wait 3"] {
        let key = new_task(world.public, space, agent, work(label)).await;
        let body = json!({"to": ids["alice"], "question": "Go?", "task_id": key, "wait": false});
        ask(world.public, space, agent, body).await;
    }
    let look_fail = new_task(world.public, space, agent, work("Fail")).await;
    let failed = json!({"state": "failed", "reason": "Broke"});
    finish_task(world.public, space, agent, &look_fail, failed).await;
    let look_wait = new_task(world.public, space, agent, work("Wait Bob")).await;
    let ask_bob =
        json!({"to": ids["bob"], "question": "Check?", "task_id": look_wait, "wait": true});
    ask(world.public, space, agent, ask_bob).await;
    for (title, blocked_by) in [
        ("Blocked", json!([w1_id])),
        ("Plan 1", json!([])),
        ("Plan 2", json!([])),
        ("Plan 3", json!([])),
    ] {
        let body = json!({"title": title, "parent": w2_id, "blocked_by": blocked_by});
        new_task(world.public, space, agent, body).await;
    }
    for (idx, reason) in ["Done 1", "Done 2", "Canceled"].into_iter().enumerate() {
        let key = new_task(world.public, space, agent, work(reason)).await;
        if idx < 2 {
            let body = json!({"state": "done", "result": {"headline": reason}});
            finish_task(world.public, space, agent, &key, body).await;
        } else {
            let path = format!("/api{SPACES}/{space}/tasks/{key}/cancel");
            let body = json!({"reason": {"code": "not_needed", "words": reason}});
            json_call(world.public, ("POST", &path), agent, body, 200).await;
        }
    }
}

async fn assert_group_pages(world: &World, space: &str, first: &Value) {
    let groups = first["groups"].as_array().unwrap();
    let names: Vec<_> = groups
        .iter()
        .map(|g| g["group"].as_str().unwrap())
        .collect();
    assert_eq!(names, EXPECTED_GROUPS);
    for entry in groups {
        let group = entry["group"].as_str().unwrap();
        let count = entry["count"].as_u64().unwrap();
        assert_eq!(count, 3, "{group}: {entry}");
        if group == "needs_a_look" {
            assert_eq!(entry["has_failed"], true);
        } else {
            assert!(entry.get("has_failed").is_none(), "{entry}");
        }
        let mut seen: BTreeSet<String> = first["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["group"] == group)
            .map(|item| item["key"].as_str().unwrap().to_owned())
            .collect();
        let rest = collect_group_keys(
            world.internal,
            &world.alice,
            space,
            group,
            entry["next_cursor"].as_str(),
        )
        .await;
        assert_eq!(seen.len() + rest.len(), count as usize, "{group}");
        for key in rest {
            assert!(seen.insert(key), "duplicate in {group}");
        }
    }
}

#[tokio::test]
async fn web_task_list_pages_every_group_with_exact_counts_and_has_failed() {
    let world = World::start().await;
    let (space, agent) = world
        .create_space("Work", &[("bob", "contributor")], "Harbor")
        .await;
    seed_five_groups(&world, &space, &agent).await;

    let path = format!("{SPACES}/{space}/tasks?limit=2");
    let first = json_call(
        world.internal,
        ("GET", &path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_group_pages(&world, &space, &first).await;

    let filtered_path = format!("{SPACES}/{space}/tasks?state=working&limit=2");
    let filtered = json_call(
        world.internal,
        ("GET", &filtered_path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    let look = filtered["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["group"] == "needs_a_look")
        .unwrap();
    assert_eq!(look["has_failed"], false);

    let bad_path = format!("{SPACES}/{space}/tasks?group=waiting_on_people");
    let bad = json_call(
        world.internal,
        ("GET", &bad_path),
        &world.alice,
        Value::Null,
        422,
    )
    .await;
    assert_eq!(bad["code"], "validation.failed");
    assert!(bad.to_string().contains("waiting_on_you"), "{bad}");
    world.stop().await;
}

#[tokio::test]
async fn web_task_list_prefers_readers_own_request_behind_older_one() {
    let world = World::start().await;
    let members = [
        ("bob", "contributor"),
        ("carol", "contributor"),
        ("dave", "viewer"),
    ];
    let (space, agent) = world.create_space("Shared", &members, "Harbor").await;
    let ids = world.member_ids(&space).await;
    let key = new_task(world.public, &space, &agent, json!({"title": "Dual ask"})).await;
    let older = ask(
        world.public,
        &space,
        &agent,
        json!({"to": ids["bob"], "question": "Older?", "task_id": key, "wait": true}),
    )
    .await;
    let newer = ask(
        world.public,
        &space,
        &agent,
        json!({"to": ids["alice"], "question": "Newer?", "task_id": key, "wait": false}),
    )
    .await;

    let path = format!("{SPACES}/{space}/tasks");
    let alice = json_call(
        world.internal,
        ("GET", &path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(alice["items"][0]["group"], "waiting_on_you");
    assert_eq!(alice["items"][0]["waiting_request"]["id"], newer);

    let carol = json_call(
        world.internal,
        ("GET", &path),
        &world.carol,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(carol["items"][0]["group"], "needs_a_look");
    assert_eq!(carol["items"][0]["waiting_request"]["id"], older);

    let dave = json_call(
        world.internal,
        ("GET", &path),
        &world.dave,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(dave["items"][0]["group"], "needs_a_look");
    assert_eq!(dave["items"][0]["waiting_request"]["id"], older);
    world.stop().await;
}

#[tokio::test]
async fn web_task_list_hides_unreadable_space_from_counts_and_rows() {
    let world = World::start().await;
    let (open, _) = world
        .create_space("Open", &[("bob", "contributor")], "Harbor")
        .await;
    let (secret, secret_agent) = world.create_space("Secret", &[], "Scout").await;
    new_task(
        world.public,
        &secret,
        &secret_agent,
        json!({"title": "Hidden work"}),
    )
    .await;
    let fail = new_task(
        world.public,
        &secret,
        &secret_agent,
        json!({"title": "Hidden fail"}),
    )
    .await;
    finish_task(
        world.public,
        &secret,
        &secret_agent,
        &fail,
        json!({"state": "failed", "reason": "Hidden"}),
    )
    .await;
    let wait = new_task(
        world.public,
        &secret,
        &secret_agent,
        json!({"title": "Hidden wait"}),
    )
    .await;
    let ids = world.member_ids(&secret).await;
    ask(
        world.public,
        &secret,
        &secret_agent,
        json!({"to": ids["alice"], "question": "Hidden?", "task_id": wait, "wait": true}),
    )
    .await;

    let secret_path = format!("{SPACES}/{secret}/tasks");
    let denied = json_call(
        world.internal,
        ("GET", &secret_path),
        &world.bob,
        Value::Null,
        404,
    )
    .await;
    assert_eq!(denied["code"], "not_found.generic");

    let open_path = format!("{SPACES}/{open}/tasks");
    let listed = json_call(
        world.internal,
        ("GET", &open_path),
        &world.bob,
        Value::Null,
        200,
    )
    .await;
    assert!(listed["items"].as_array().unwrap().is_empty());
    for entry in listed["groups"].as_array().unwrap() {
        assert_eq!(entry["count"], 0, "{entry}");
        if entry["group"] == "needs_a_look" {
            assert_eq!(entry["has_failed"], false);
        }
    }
    world.stop().await;
}
