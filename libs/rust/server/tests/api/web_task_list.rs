use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use chrono::{TimeDelta, Utc};
use lorebay_core::{
    Caller, NewSpace, NewTenant, OrgRole, PersonDetails, TenantDetails, TenantKind, add_person,
    create_space,
};
use lorebay_database::{Database, DatabaseOptions};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbErr, ExprTrait, StatementBuilder};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection, seed_library,
    seed_tenants, users_file_builder, write_users_file,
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

struct DbCtx<'a> {
    db: &'a Database,
    tenant_id: Uuid,
    space_id: Uuid,
}

struct Seeded {
    expected: BTreeMap<&'static str, Vec<String>>,
    failed_alice_ask: String,
    failed_key: String,
    rev_bob: String,
    fail_match: String,
    expired_done: String,
    expired_canceled: String,
}

async fn db_connect(world: &World) -> Database {
    let url = world.fixture.config.database_url.clone().unwrap();
    let options = DatabaseOptions::from_url(url).unwrap();
    Database::connect(&options).await.unwrap()
}

fn key_number(key: &str) -> i64 {
    key.strip_prefix("T-").unwrap().parse().unwrap()
}

async fn space_ids(world: &World, db: &Database, space: &str) -> (Uuid, Uuid) {
    let path = format!("{SPACES}/{space}");
    let body = json_call(
        world.internal,
        ("GET", &path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    let space_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let stmt = Query::select()
        .column(Alias::new("tenant_id"))
        .from(Alias::new("space"))
        .and_where(Expr::col(Alias::new("id")).eq(space_id))
        .to_owned();
    let row = db.connection().query_one(&stmt).await.unwrap().unwrap();
    let tenant_id: Uuid = row.try_get_by_index(0).unwrap();
    (tenant_id, space_id)
}

async fn db_exec(db: &Database, stmt: impl StatementBuilder + Send) {
    db.write(async |tx| {
        tx.execute(&stmt).await?;
        Ok::<_, DbErr>(())
    })
    .await
    .unwrap();
}

async fn mark_quiet(ctx: &DbCtx<'_>, key: &str) {
    let stmt = Query::update()
        .table(Alias::new("space_task"))
        .value(Alias::new("quiet"), true)
        .and_where(Expr::col(Alias::new("space_id")).eq(ctx.space_id))
        .and_where(Expr::col(Alias::new("number")).eq(key_number(key)))
        .to_owned();
    db_exec(ctx.db, stmt).await;
}

async fn expire_task(ctx: &DbCtx<'_>, key: &str) {
    let old_time = (Utc::now() - TimeDelta::days(30)).fixed_offset();
    let stmt = Query::update()
        .table(Alias::new("space_task"))
        .value(Alias::new("state_changed_at"), old_time)
        .and_where(Expr::col(Alias::new("space_id")).eq(ctx.space_id))
        .and_where(Expr::col(Alias::new("number")).eq(key_number(key)))
        .to_owned();
    db_exec(ctx.db, stmt).await;
}

async fn task_uuid(ctx: &DbCtx<'_>, key: &str) -> Uuid {
    let stmt = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("space_task"))
        .and_where(Expr::col(Alias::new("space_id")).eq(ctx.space_id))
        .and_where(Expr::col(Alias::new("number")).eq(key_number(key)))
        .to_owned();
    let row = ctx.db.connection().query_one(&stmt).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

async fn block_task(ctx: &DbCtx<'_>, task_key: &str, blocked_by_key: &str) {
    let task_id = task_uuid(ctx, task_key).await;
    let blocked_by = task_uuid(ctx, blocked_by_key).await;
    let created = (Utc::now() - TimeDelta::seconds(5)).fixed_offset();
    let stmt = Query::insert()
        .into_table(Alias::new("space_task_blocker"))
        .columns([
            Alias::new("tenant_id"),
            Alias::new("space_id"),
            Alias::new("task_id"),
            Alias::new("blocked_by_id"),
            Alias::new("created_at"),
        ])
        .values_panic([
            ctx.tenant_id.into(),
            ctx.space_id.into(),
            task_id.into(),
            blocked_by.into(),
            created.into(),
        ])
        .to_owned();
    db_exec(ctx.db, stmt).await;
}

async fn seed_achievement_request(world: &World, space: &str) {
    let goals = format!("{SPACES}/{space}/goals");
    let body = json!({"title": "Ship board", "outcome": "Done", "checks": [{"wording": "Ready"}], "due": "2099-12-31"});
    let goal = json_call(world.internal, ("POST", &goals), &world.alice, body, 201).await;
    let key = goal["key"].as_str().unwrap();
    let finding = format!("{goals}/{key}/checks/C-1/findings");
    let pass = json!({"verdict": "pass", "note": "Verified", "wording_version": 1});
    json_call(world.internal, ("POST", &finding), &world.alice, pass, 201).await;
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
    world: &World,
    space: &str,
    (group, first, first_cursor): (&str, &Value, Option<&str>),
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
        let page = json_call(
            world.internal,
            ("GET", &path),
            &world.alice,
            Value::Null,
            200,
        )
        .await;
        for item in page["items"].as_array().unwrap() {
            keys.push(item["key"].as_str().unwrap().to_owned());
        }
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    keys
}

async fn seed_matrix_groups(world: &World, db: &Database, space: &str, agent: &str) -> Seeded {
    let (tenant_id, space_id) = space_ids(world, db, space).await;
    let ctx = DbCtx {
        db,
        tenant_id,
        space_id,
    };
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
    // Planned task that is both blocked and has a reader ask stays in waiting_on_you, not needs_a_look rank 1.
    let plan_ask_body =
        json!({"title": "Plan ask blocked", "parent": w2_id, "blocked_by": [w1_id]});
    let plan_ask_blocked = new_task(world.public, space, agent, plan_ask_body).await;
    let plan_ask = json!({"to": ids["alice"], "question": "Unblock?", "task_id": plan_ask_blocked, "wait": false});
    ask(world.public, space, agent, plan_ask).await;
    wait_keys.push(plan_ask_blocked);

    let (failed_key, failed_alice_ask, rev_bob, fail_match, look_keys) =
        seed_needs_a_look(world, &ctx, (space, agent), (&ids, &w1, &w1_id, &w2_id)).await;
    let plan_keys = seed_planned(world, space, agent, (&ids, &w2_id)).await;
    let (done_keys, expired_done, expired_canceled) =
        seed_done(world, &ctx, (space, agent), &ids).await;
    seed_achievement_request(world, space).await;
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
        failed_key,
        rev_bob,
        fail_match,
        expired_done,
        expired_canceled,
    }
}

async fn cancel_task(public: SocketAddr, space: &str, agent: &str, key: &str) {
    let path = format!("/api{SPACES}/{space}/tasks/{key}/cancel");
    let body = json!({"reason": {"code": "not_needed", "words": "Canceled"}});
    json_call(public, ("POST", &path), agent, body, 200).await;
}

async fn fail_task(public: SocketAddr, space: &str, agent: &str, (key, reason): (&str, &str)) {
    let body = json!({"state": "failed", "reason": reason});
    finish_task(public, space, agent, key, body).await;
}

async fn seed_needs_a_look(
    world: &World,
    ctx: &DbCtx<'_>,
    (space, agent): (&str, &str),
    (ids, w1, w1_id, w2_id): (&BTreeMap<String, String>, &str, &str, &str),
) -> (String, String, String, String, Vec<String>) {
    let work = |title: &str| json!({"title": title});
    let fail = new_task(world.public, space, agent, work("Fail")).await;
    fail_task(world.public, space, agent, (&fail, "Broke")).await;
    let fail_ask =
        json!({"to": ids["alice"], "question": "Retry?", "task_id": fail, "wait": false});
    let fail_ask_id = ask(world.public, space, agent, fail_ask).await;
    let bq = new_task(world.public, space, agent, work("Blocked quiet")).await;
    mark_quiet(ctx, &bq).await;
    block_task(ctx, &bq, w1).await;
    let blocked_body = json!({"title": "Blocked", "parent": w2_id, "blocked_by": [w1_id]});
    let blocked = new_task(world.public, space, agent, blocked_body).await;
    let quiet = new_task(world.public, space, agent, work("Quiet")).await;
    mark_quiet(ctx, &quiet).await;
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
    // Checked as space Owner alice, this review waiting on bob exercises also_decide staying in rank 4.
    let rev_bob = new_task(world.public, space, agent, work("Review Bob")).await;
    let rev_body = json!({"state": "done", "review": true, "reviewer": ids["bob"], "result": {"headline": "Ready"}});
    finish_task(world.public, space, agent, &rev_bob, rev_body).await;
    let fail_match = new_task(world.public, space, agent, work(&format!("See {rev_bob}"))).await;
    fail_task(world.public, space, agent, (&fail_match, "Follow-up")).await;
    let order = vec![
        fail.clone(),
        fail_match.clone(),
        bq,
        blocked,
        quiet,
        ret,
        look_wait,
        rev_bob.clone(),
    ];
    (fail, fail_ask_id, rev_bob, fail_match, order)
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

async fn done_task(public: SocketAddr, space: &str, agent: &str, title: &str) -> String {
    let key = new_task(public, space, agent, json!({"title": title})).await;
    let body = json!({"state": "done", "result": {"headline": title}});
    finish_task(public, space, agent, &key, body).await;
    key
}

async fn seed_done(
    world: &World,
    ctx: &DbCtx<'_>,
    (space, agent): (&str, &str),
    ids: &BTreeMap<String, String>,
) -> (Vec<String>, String, String) {
    let d1 = done_task(world.public, space, agent, "Done 1").await;
    let old_ask = json!({"to": ids["alice"], "question": "Late?", "task_id": d1, "wait": false});
    ask(world.public, space, agent, old_ask).await;
    let d2 = done_task(world.public, space, agent, "Done 2").await;
    let canceled = new_task(world.public, space, agent, json!({"title": "Canceled"})).await;
    cancel_task(world.public, space, agent, &canceled).await;
    let expired_done = done_task(world.public, space, agent, "Expired done").await;
    expire_task(ctx, &expired_done).await;
    let expired_canceled = new_task(
        world.public,
        space,
        agent,
        json!({"title": "Expired canceled"}),
    )
    .await;
    cancel_task(world.public, space, agent, &expired_canceled).await;
    expire_task(ctx, &expired_canceled).await;
    (vec![canceled, d2, d1], expired_done, expired_canceled)
}

fn item_keys(body: &Value) -> Vec<&str> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect()
}

async fn assert_exact_key_ranked_page(world: &World, space: &str, seeded: &Seeded) {
    let all_path = format!("{SPACES}/{space}/tasks?keyword={}&limit=1", seeded.rev_bob);
    let all = json_call(
        world.internal,
        ("GET", &all_path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    let look = all["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["group"] == "needs_a_look")
        .unwrap();
    assert_eq!(look["count"], 2);
    assert_eq!(look["has_failed"], true);

    let q_path = format!(
        "{SPACES}/{space}/tasks?keyword={}&group=needs_a_look&limit=1",
        seeded.rev_bob
    );
    let page1 = json_call(
        world.internal,
        ("GET", &q_path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(item_keys(&page1), vec![seeded.rev_bob.as_str()]);
    let cursor = page1["next_cursor"].as_str().unwrap();
    let p2_path = format!(
        "{SPACES}/{space}/tasks?keyword={}&group=needs_a_look&limit=1&cursor={cursor}",
        seeded.rev_bob
    );
    let page2 = json_call(
        world.internal,
        ("GET", &p2_path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(item_keys(&page2), vec![seeded.fail_match.as_str()]);
    assert!(
        page2.get("next_cursor").is_none_or(Value::is_null),
        "{page2}"
    );
}

async fn assert_expired_exact_key(world: &World, space: &str, seeded: &Seeded) {
    for expired in [&seeded.expired_done, &seeded.expired_canceled] {
        let path = format!("{SPACES}/{space}/tasks?keyword={expired}&group=done");
        let found = json_call(
            world.internal,
            ("GET", &path),
            &world.alice,
            Value::Null,
            200,
        )
        .await;
        assert_eq!(item_keys(&found), vec![expired.as_str()]);
    }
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
        let got =
            collect_group_order(world, space, (group, first, entry["next_cursor"].as_str())).await;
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

async fn assert_group_refusals(world: &World, space: &str) {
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

    let long_keyword = format!("{SPACES}/{space}/tasks?keyword={}", "a".repeat(201));
    let too_long = json_call(
        world.internal,
        ("GET", &long_keyword),
        &world.alice,
        Value::Null,
        422,
    )
    .await;
    assert_eq!(too_long["code"], "validation.failed");
    assert_eq!(too_long["errors"][0]["field"], "keyword");
    assert!(too_long.to_string().contains("201"), "{too_long}");
    assert!(too_long.to_string().contains("200"), "{too_long}");
}

#[tokio::test]
async fn web_task_list_pages_every_group_with_exact_counts_and_has_failed() {
    let world = World::start(Vec::new()).await;
    let (space, agent) = world
        .create_space("Work", &[("bob", "contributor")], "Harbor")
        .await;
    let db = db_connect(&world).await;
    let seeded = seed_matrix_groups(&world, &db, &space, &agent).await;
    db.connection().clone().close().await.unwrap();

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
    assert_exact_key_ranked_page(&world, &space, &seeded).await;
    assert_expired_exact_key(&world, &space, &seeded).await;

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
    assert_group_refusals(&world, &space).await;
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

async fn insert_other_org_task(db: &Database, tenant: Uuid, space: Uuid, owner: Uuid) {
    let now = Utc::now().fixed_offset();
    let cols = [
        "id",
        "tenant_id",
        "space_id",
        "number",
        "link_token",
        "random_id",
        "person_id",
        "last_holder_write_at",
        "quiet",
        "state_changed_at",
        "created_at",
        "title",
        "text_folded",
        "state",
        "result_version",
        "last_activity_at",
        "checkpoint_count",
        "result_revision",
    ];
    let stmt = Query::insert()
        .into_table(Alias::new("space_task"))
        .columns(cols.into_iter().map(Alias::new))
        .values_panic([
            Uuid::now_v7().into(),
            tenant.into(),
            space.into(),
            1_i64.into(),
            "othertk1".into(),
            Uuid::now_v7().into(),
            owner.into(),
            now.into(),
            false.into(),
            now.into(),
            now.into(),
            "Cross-org task".into(),
            "cross-org task".into(),
            "planned".into(),
            0_i64.into(),
            now.into(),
            0_i64.into(),
            0_i64.into(),
        ])
        .to_owned();
    db_exec(db, stmt).await;
}

async fn seed_other_org_space(world: &World, other_org_id: &str) -> String {
    let db = db_connect(world).await;
    let library = seed_library(&world.fixture, &db).await.unwrap();
    let owner_id = Uuid::now_v7().to_string();
    let details = PersonDetails::new("zara".into(), "Zara".into()).unwrap();
    library
        .run_write(async |w| add_person(w, other_org_id, TenantKind::Org, &owner_id, details).await)
        .await
        .unwrap();
    let caller = Caller::builder()
        .tenant_id(other_org_id.to_owned())
        .tenant_kind(TenantKind::Org)
        .person_id(owner_id.clone())
        .org_role(Some(OrgRole::Admin))
        .agent(None)
        .agent_sign_in_id(None)
        .build();
    let new_space = NewSpace::new("Other Space".into(), None).unwrap();
    let (space, _) = library
        .run_write(async |w| create_space(w, &caller, new_space).await)
        .await
        .unwrap();
    insert_other_org_task(
        &db,
        Uuid::parse_str(other_org_id).unwrap(),
        Uuid::parse_str(&space.id).unwrap(),
        Uuid::parse_str(&owner_id).unwrap(),
    )
    .await;
    db.connection().clone().close().await.unwrap();
    space.slug
}

#[tokio::test]
async fn web_task_list_hides_unreadable_space_from_counts_and_rows() {
    let other_org_id = Uuid::now_v7().to_string();
    let other_org = NewTenant::builder()
        .kind(TenantKind::Org)
        .creator_account_id(None)
        .id(other_org_id.clone())
        .details(
            TenantDetails::new("Other".into(), "other".to_owned().try_into().unwrap()).unwrap(),
        )
        .creator_person_id(Some(Uuid::now_v7().to_string()))
        .build();
    let world = World::start(vec![other_org]).await;
    let other_slug = seed_other_org_space(&world, &other_org_id).await;
    let (open, _) = world
        .create_space("Open", &[("bob", "contributor")], "Harbor")
        .await;
    let (secret, secret_agent) = world.create_space("Secret", &[], "Scout").await;
    seed_hidden_tasks(&world, &secret, &secret_agent).await;

    for hidden in [
        "/v1/namespaces/other".to_owned(),
        format!("{SPACES}/{secret}/tasks"),
        format!("/v1/namespaces/other/spaces/{other_slug}/tasks"),
        format!("/v1/namespaces/other/spaces/{open}/tasks"),
    ] {
        let denied = json_call(
            world.internal,
            ("GET", &hidden),
            &world.bob,
            Value::Null,
            404,
        )
        .await;
        assert_eq!(denied["code"], "not_found.generic", "{hidden}");
    }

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
