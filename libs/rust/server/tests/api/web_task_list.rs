use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use chrono::Utc;
use lorebay_core::{
    Caller, NewSpace, NewTenant, OrgRole, PersonDetails, TenantDetails, TenantKind, add_person,
    create_space,
};
use lorebay_database::{Database, DatabaseOptions};
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DbErr, StatementBuilder};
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

async fn db_connect(world: &World) -> Database {
    let url = world.fixture.config.database_url.clone().unwrap();
    let options = DatabaseOptions::from_url(url).unwrap();
    Database::connect(&options).await.unwrap()
}

async fn db_exec(db: &Database, stmt: impl StatementBuilder + Send) {
    db.write(async |tx| {
        tx.execute(&stmt).await?;
        Ok::<_, DbErr>(())
    })
    .await
    .unwrap();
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

async fn review_task(
    public: SocketAddr,
    space: &str,
    agent: &str,
    reviewer: &str,
    title: &str,
) -> String {
    let key = new_task(public, space, agent, json!({"title": title})).await;
    let body = json!({"state": "done", "review": true, "reviewer": reviewer, "result": {"headline": title}});
    finish_task(public, space, agent, &key, body).await;
    key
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

async fn seed_stable_groups(
    world: &World,
    space: &str,
    agent: &str,
    alice: &str,
) -> BTreeMap<&'static str, Vec<String>> {
    let (w1, w1_id) = new_task_pair(world.public, space, agent, json!({"title": "Parent"})).await;
    let mut waiting = Vec::new();
    for title in ["Wait 1", "Wait 2", "Wait 3"] {
        waiting.push(review_task(world.public, space, agent, alice, title).await);
    }
    let fail1 = new_task(world.public, space, agent, json!({"title": "Fail 1"})).await;
    let fail_body = json!({"state": "failed", "reason": "Broke"});
    finish_task(world.public, space, agent, &fail1, fail_body).await;
    let fail2 = new_task(world.public, space, agent, json!({"title": "Fail 2"})).await;
    let fail2_body = json!({"state": "failed", "reason": "Again"});
    finish_task(world.public, space, agent, &fail2, fail2_body).await;
    let ret = review_task(world.public, space, agent, alice, "Returned").await;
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
    let mut planned = Vec::new();
    for title in ["Plan 1", "Plan 2", "Plan 3"] {
        let body = json!({"title": title, "parent": w1_id, "blocked_by": []});
        planned.push(new_task(world.public, space, agent, body).await);
    }
    let mut done = Vec::new();
    for title in ["Done 1", "Done 2", "Done 3"] {
        let key = new_task(world.public, space, agent, json!({"title": title})).await;
        let body = json!({"state": "done", "result": {"headline": title}});
        finish_task(world.public, space, agent, &key, body).await;
        done.push(key);
    }
    done.reverse();
    BTreeMap::from([
        ("waiting_on_you", waiting),
        ("needs_a_look", vec![fail1, fail2, ret]),
        ("working", vec![w1]),
        ("planned", planned),
        ("done", done),
    ])
}

async fn assert_group_pages(
    world: &World,
    space: &str,
    first: &Value,
    expected: &BTreeMap<&'static str, Vec<String>>,
) {
    let groups = first["groups"].as_array().unwrap();
    let names: Vec<_> = groups
        .iter()
        .map(|g| g["group"].as_str().unwrap())
        .collect();
    assert_eq!(names, EXPECTED_GROUPS);
    for entry in groups {
        let group = entry["group"].as_str().unwrap();
        let want = &expected[group];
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
}

#[tokio::test]
async fn web_task_list_pages_stable_groups_with_exact_counts() {
    let world = World::start(Vec::new()).await;
    let (space, agent) = world.create_space("Work", &[], "Harbor").await;
    let ids = world.member_ids(&space).await;
    let expected = seed_stable_groups(&world, &space, &agent, ids["alice"].as_str()).await;
    let path = format!("{SPACES}/{space}/tasks?limit=2");
    let first = json_call(
        world.internal,
        ("GET", &path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    assert_group_pages(&world, &space, &first, &expected).await;
    world.stop().await;
}
#[tokio::test]
async fn web_task_list_refuses_keyword_over_search_limit() {
    let world = World::start(Vec::new()).await;
    let (space, _) = world.create_space("Search", &[], "Harbor").await;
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
    demote_member_confirmed(&world, &space, "bob").await;
    let bob = json_call(world.internal, ("GET", &path), &world.bob, Value::Null, 200).await;
    assert_eq!(bob["items"][0]["group"], "needs_a_look");
    assert_eq!(bob["items"][0]["waiting_request"]["id"], older);
    world.stop().await;
}

async fn demote_member_confirmed(world: &World, space: &str, member: &str) {
    let demote = format!("{SPACES}/{space}/members/{member}");
    let preview = json_call(
        world.internal,
        ("PATCH", &demote),
        &world.alice,
        json!({"role": "viewer", "confirm": false}),
        422,
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap().to_owned();
    json_call(
        world.internal,
        ("PATCH", &demote),
        &world.alice,
        json!({"role": "viewer", "confirm": true, "confirmation": confirmation}),
        200,
    )
    .await;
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
