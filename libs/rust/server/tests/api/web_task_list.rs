use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use lorebay_core::{NewTenant, TenantDetails, TenantKind};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection, seed_tenants,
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
}

impl World {
    async fn start(extra_tenants: Vec<NewTenant>) -> Self {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        if !extra_tenants.is_empty() {
            seed_tenants(&fixture, extra_tenants).await.unwrap();
        }
        let names = &["alice", "bob", "carol"];
        let users = write_users_file(fixture.directory.path(), "users.json", names);
        fixture.config.users_file = Some(users);
        let (serving, (public, internal, _)) =
            serve(users_file_builder(fixture.config.clone())).await;
        let alice = browser_session(internal, "alice").await;
        let bob = browser_session(internal, "bob").await;
        let carol = browser_session(internal, "carol").await;
        Self {
            fixture,
            serving,
            public: public.unwrap(),
            internal,
            alice,
            bob,
            carol,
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

struct Seeded {
    expected: BTreeMap<&'static str, Vec<String>>,
    failed_alice_ask: String,
    failed_key: String,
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

async fn collect_group_order(
    internal: SocketAddr,
    token: &str,
    space: &str,
    group: &str,
    first: &Value,
    first_cursor: Option<&str>,
) -> Vec<String> {
    let mut keys: Vec<String> = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["group"] == group)
        .map(|item| item["key"].as_str().unwrap().to_owned())
        .collect();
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

async fn seed_matrix_groups(world: &World, space: &str, agent: &str) -> Seeded {
    let ids = world.member_ids(space).await;
    let work = |title: &str| json!({"title": title});
    let (w1, w1_id) = new_task_pair(world.public, space, agent, work("Work 1")).await;
    let (w2, w2_id) = new_task_pair(world.public, space, agent, work("Work 2")).await;
    let w3 = new_task(world.public, space, agent, work("Work 3")).await;
    let ask_bob_work = json!({"to": ids["bob"], "question": "FYI?", "task_id": w3, "wait": false});
    ask(world.public, space, agent, ask_bob_work).await;
    let mut wait_keys = Vec::new();
    for label in ["Wait 1", "Wait 2"] {
        let key = new_task(world.public, space, agent, work(label)).await;
        let body = json!({"to": ids["alice"], "question": "Go?", "task_id": key, "wait": false});
        ask(world.public, space, agent, body).await;
        wait_keys.push(key);
    }
    let rev_alice = new_task(world.public, space, agent, work("Review Alice")).await;
    let rev_body = json!({"state": "done", "review": true, "reviewer": ids["alice"], "result": {"headline": "Ready"}});
    finish_task(world.public, space, agent, &rev_alice, rev_body).await;
    wait_keys.push(rev_alice);

    let (look_fail, failed_alice_ask, look_keys) =
        seed_needs_a_look(world, space, agent, (&ids, &w1_id, &w2_id)).await;
    let plan_keys = seed_planned(world, space, agent, (&ids, &w2_id)).await;
    let done_keys = seed_done(world, space, agent, &ids).await;
    let expected = BTreeMap::from([
        ("waiting_on_you", wait_keys),
        ("needs_a_look", look_keys),
        ("working", vec![w3, w2, w1]),
        ("planned", plan_keys),
        ("done", done_keys),
    ]);
    Seeded {
        expected,
        failed_alice_ask,
        failed_key: look_fail,
    }
}

async fn seed_needs_a_look(
    world: &World,
    space: &str,
    agent: &str,
    (ids, w1_id, w2_id): (&BTreeMap<String, String>, &str, &str),
) -> (String, String, Vec<String>) {
    let work = |title: &str| json!({"title": title});
    let fail = new_task(world.public, space, agent, work("Fail")).await;
    let failed = json!({"state": "failed", "reason": "Broke"});
    finish_task(world.public, space, agent, &fail, failed).await;
    let fail_ask =
        json!({"to": ids["alice"], "question": "Retry?", "task_id": fail, "wait": false});
    let fail_ask_id = ask(world.public, space, agent, fail_ask).await;
    let blocked_body = json!({"title": "Blocked", "parent": w2_id, "blocked_by": [w1_id]});
    let blocked = new_task(world.public, space, agent, blocked_body).await;
    let ret = new_task(world.public, space, agent, work("Returned")).await;
    let ret_done = json!({"state": "done", "review": true, "reviewer": ids["alice"], "result": {"headline": "Draft"}});
    finish_task(world.public, space, agent, &ret, ret_done).await;
    let ret_path = format!("{SPACES}/{space}/tasks/{ret}/return");
    let ret_body = json!({"version": 1, "reason": "Needs detail"});
    json_call(
        world.internal,
        ("POST", &ret_path),
        &world.alice,
        ret_body,
        200,
    )
    .await;
    let look_wait = new_task(world.public, space, agent, work("Wait Bob")).await;
    let ask_bob =
        json!({"to": ids["bob"], "question": "Check?", "task_id": look_wait, "wait": true});
    ask(world.public, space, agent, ask_bob).await;
    let rev_bob = new_task(world.public, space, agent, work("Review Bob")).await;
    let rev_body = json!({"state": "done", "review": true, "reviewer": ids["bob"], "result": {"headline": "Ready"}});
    finish_task(world.public, space, agent, &rev_bob, rev_body).await;
    (
        fail.clone(),
        fail_ask_id,
        vec![fail, blocked, ret, look_wait, rev_bob],
    )
}

async fn seed_planned(
    world: &World,
    space: &str,
    agent: &str,
    (ids, w2_id): (&BTreeMap<String, String>, &str),
) -> Vec<String> {
    let mut keys = Vec::new();
    for title in ["Plan 1", "Plan 2", "Plan 3"] {
        let body = json!({"title": title, "parent": w2_id, "blocked_by": []});
        keys.push(new_task(world.public, space, agent, body).await);
    }
    let ask_bob =
        json!({"to": ids["bob"], "question": "Scope?", "task_id": keys[2], "wait": false});
    ask(world.public, space, agent, ask_bob).await;
    keys
}

async fn seed_done(
    world: &World,
    space: &str,
    agent: &str,
    ids: &BTreeMap<String, String>,
) -> Vec<String> {
    let work = |title: &str| json!({"title": title});
    let d1 = new_task(world.public, space, agent, work("Done 1")).await;
    finish_task(
        world.public,
        space,
        agent,
        &d1,
        json!({"state": "done", "result": {"headline": "Done 1"}}),
    )
    .await;
    let old_ask = json!({"to": ids["alice"], "question": "Late?", "task_id": d1, "wait": false});
    ask(world.public, space, agent, old_ask).await;
    let d2 = new_task(world.public, space, agent, work("Done 2")).await;
    finish_task(
        world.public,
        space,
        agent,
        &d2,
        json!({"state": "done", "result": {"headline": "Done 2"}}),
    )
    .await;
    let canceled = new_task(world.public, space, agent, work("Canceled")).await;
    let path = format!("/api{SPACES}/{space}/tasks/{canceled}/cancel");
    json_call(
        world.public,
        ("POST", &path),
        agent,
        json!({"reason": {"code": "not_needed", "words": "Canceled"}}),
        200,
    )
    .await;
    vec![canceled, d2, d1]
}

async fn assert_group_pages(world: &World, space: &str, first: &Value, seeded: &Seeded) {
    let groups = first["groups"].as_array().unwrap();
    let names: Vec<_> = groups
        .iter()
        .map(|g| g["group"].as_str().unwrap())
        .collect();
    assert_eq!(names, EXPECTED_GROUPS);
    for entry in groups {
        let group = entry["group"].as_str().unwrap();
        let want = &seeded.expected[group];
        assert_eq!(
            entry["count"].as_u64().unwrap(),
            want.len() as u64,
            "{group}: {entry}"
        );
        if group == "needs_a_look" {
            assert_eq!(entry["has_failed"], true);
        } else {
            assert!(entry.get("has_failed").is_none(), "{entry}");
        }
        let got = collect_group_order(
            world.internal,
            &world.alice,
            space,
            group,
            first,
            entry["next_cursor"].as_str(),
        )
        .await;
        let unique: BTreeSet<_> = got.iter().collect();
        assert_eq!(unique.len(), got.len(), "duplicate in {group}: {got:?}");
        assert_eq!(&got, want, "order mismatch in {group}");
    }
    let fail_row = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"] == seeded.failed_key)
        .unwrap();
    assert_eq!(fail_row["waiting_request"]["id"], seeded.failed_alice_ask);
}

#[tokio::test]
async fn web_task_list_pages_every_group_with_exact_counts_and_has_failed() {
    let world = World::start(Vec::new()).await;
    let (space, agent) = world
        .create_space("Work", &[("bob", "contributor")], "Harbor")
        .await;
    let seeded = seed_matrix_groups(&world, &space, &agent).await;

    let path = format!("{SPACES}/{space}/tasks?limit=2");
    let first = json_call(
        world.internal,
        ("GET", &path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_group_pages(&world, &space, &first, &seeded).await;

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

    let bad_group = format!("{SPACES}/{space}/tasks?group=waiting_on_people");
    let bad = json_call(
        world.internal,
        ("GET", &bad_group),
        &world.alice,
        Value::Null,
        422,
    )
    .await;
    assert_eq!(bad["code"], "validation.failed");
    assert!(bad.to_string().contains("waiting_on_you"), "{bad}");

    let bad_cursor = format!("{SPACES}/{space}/tasks?person=nobody&cursor=invalid");
    let refused = json_call(
        world.internal,
        ("GET", &bad_cursor),
        &world.alice,
        Value::Null,
        422,
    )
    .await;
    assert_eq!(refused["code"], "validation.failed");
    world.stop().await;
}

#[tokio::test]
async fn web_task_list_prefers_readers_own_request_behind_older_one() {
    let world = World::start(Vec::new()).await;
    let members = [("bob", "contributor"), ("carol", "contributor")];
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

    // Demote Bob to Viewer while his request stays open: he must see needs_a_look, not waiting_on_you.
    let demote = format!("{SPACES}/{space}/members/bob");
    json_call(
        world.internal,
        ("PATCH", &demote),
        &world.alice,
        json!({"role": "viewer", "confirm": true}),
        200,
    )
    .await;
    let bob = json_call(world.internal, ("GET", &path), &world.bob, Value::Null, 200).await;
    assert_eq!(bob["items"][0]["group"], "needs_a_look");
    assert_eq!(bob["items"][0]["waiting_request"]["id"], older);
    world.stop().await;
}

async fn seed_hidden_tasks(world: &World, secret: &str, agent: &str) {
    let work = |title: &str| json!({"title": title});
    new_task(world.public, secret, agent, work("Hidden work")).await;
    let fail = new_task(world.public, secret, agent, work("Hidden fail")).await;
    finish_task(
        world.public,
        secret,
        agent,
        &fail,
        json!({"state": "failed", "reason": "Hidden"}),
    )
    .await;
    let wait = new_task(world.public, secret, agent, work("Hidden wait")).await;
    let ids = world.member_ids(secret).await;
    ask(
        world.public,
        secret,
        agent,
        json!({"to": ids["alice"], "question": "Hidden?", "task_id": wait, "wait": true}),
    )
    .await;
}

#[tokio::test]
async fn web_task_list_hides_unreadable_space_from_counts_and_rows() {
    let other_org = NewTenant::builder()
        .kind(TenantKind::Org)
        .creator_account_id(None)
        .id(Uuid::now_v7().to_string())
        .details(
            TenantDetails::new("Other".into(), "other".to_owned().try_into().unwrap()).unwrap(),
        )
        .creator_person_id(None)
        .build();
    let world = World::start(vec![other_org]).await;
    let (open, _) = world
        .create_space("Open", &[("bob", "contributor")], "Harbor")
        .await;
    let (secret, secret_agent) = world.create_space("Secret", &[], "Scout").await;
    seed_hidden_tasks(&world, &secret, &secret_agent).await;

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

    let other_path = "/v1/namespaces/other/spaces/secret/tasks";
    let cross_org = json_call(
        world.internal,
        ("GET", other_path),
        &world.bob,
        Value::Null,
        404,
    )
    .await;
    assert_eq!(cross_org["code"], "not_found.generic");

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
