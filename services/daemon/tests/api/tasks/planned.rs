use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::helpers::{
    NEWEST_VERSION, Server, TEST_PASSWORD, agent_path, assert_problem, authorize_for, call,
    call_error, create_space, invoke, join_agent_in_space, knowledge_key, list_page, login,
    named_agent_id, namespace_space_path, request, task_key,
};
use crate::knowledge::helpers as knowledge;
use crate::requests::inbox::wait_for_inbox_update;

use super::helpers::{SPACE, abandon, create, read, setup, tasks_path};

#[tokio::test]
async fn plan_task_links_blockers_and_knowledge_until_blocker_ends_done() {
    let (server, person, agent) = setup().await;
    let helper = authorize_for(&server, &person, "Helper agent").await;
    let parent = create(&server, &agent, SPACE, "Parent").await;
    let blocker = create(&server, &agent, SPACE, "Books").await;
    let seeded = knowledge::seed(&server, &person, "vendor-list").await;

    let planned = plan_with(
        &server,
        &agent,
        &parent,
        json!({"title":"Suppliers","brief":"One list of every supplier.",
            "blocked_by":[task_key(2)],"knowledge":["vendor-list"]}),
    )
    .await;

    let task = read(&server, &person, &task_key(3)).await;
    assert_eq!(task["brief"], "One list of every supplier.");
    assert_eq!(task["blocked_by"][0]["key"], task_key(2));
    assert_eq!(task["blocked_by"][0]["state"], "working");
    assert_eq!(
        task["knowledge"],
        json!([{"id":seeded["id"],"path":"vendor-list","removed":false,"short_link":seeded["short_link"]}])
    );
    assert_eq!(
        read(&server, &person, &task_key(2)).await["blocks"][0]["key"],
        task_key(3)
    );
    let listed = read_list(&server, &person).await;
    assert_eq!(flag_kinds(&listed[&task_key(3)]), ["blocked"]);
    let claim = format!("{}/{}/claim", tasks_path(), task_key(3));
    let claimed = request(&server, &helper, Method::POST, &claim, json!({})).await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let claimed: Value = claimed.json().await.unwrap();
    assert_eq!(claimed["blocked_by"][0]["key"], task_key(2));
    let tool = |mark: &Value| mark["name"].clone();
    assert_eq!(tool(&claimed["agent_vendor"]), "Helper agent");
    assert_eq!(tool(&claimed["planner_agent_vendor"]), "Research agent");
    assert_eq!(
        tool(&claimed["blocked_by"][0]["agent_vendor"]),
        "Research agent"
    );

    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":blocker["task_id"],"state":"done","result":{"headline":"Closed"}}),
    )
    .await;
    let task = read(&server, &person, planned["key"].as_str().unwrap()).await;
    assert_eq!(flag_kinds(&task), Vec::<String>::new());
    server.stop().await;
}

#[tokio::test]
async fn plan_task_creates_nothing_when_brief_or_link_is_refused() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Other").await;
    let parent = create(&server, &agent, SPACE, "Parent").await;
    let far = authorize_for(&server, &person, "Far agent").await;
    join_agent_in_space(&server, &person, &far, "other", "Far agent").await;
    let elsewhere = create(&server, &far, "other", "Far").await;
    knowledge::seed(&server, &person, "vendor-list").await;

    for (extra, field) in [
        (json!({"blocked_by":[elsewhere["task_id"]]}), "blocked_by"),
        (json!({"knowledge":["unknown"]}), "knowledge"),
        (json!({"knowledge":[knowledge_key(1)]}), "knowledge"),
        (json!({"brief":"x".repeat(4001)}), "brief"),
    ] {
        let mut body = json!({"title":"Refused","parent":parent["task_id"]});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let response = request(&server, &agent, Method::POST, &tasks_path(), body).await;
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
    }

    assert_eq!(read_list(&server, &person).await.len(), 1);
    server.stop().await;
}

#[tokio::test]
async fn cancel_task_tells_planner_or_goal_pursuer_once_that_blocked_task_needs_new_plan() {
    let (server, person, agent) = setup().await;
    let holder = authorize_for(&server, &person, "Holder agent").await;
    let parent = create(&server, &agent, SPACE, "Parent").await;
    let blocker = create(&server, &holder, SPACE, "Books").await;
    plan_with(
        &server,
        &agent,
        &parent,
        json!({"title":"Suppliers","blocked_by":[blocker["key"]]}),
    )
    .await;

    cancel(&server, &holder, &blocker).await;

    let task = read(&server, &person, &task_key(3)).await;
    assert_eq!(flag_kinds(&task), ["upstream_canceled"]);
    assert!(flag_kinds(&read_list(&server, &person).await[&task_key(3)]).is_empty());
    let told = arrived(&server, &agent, &parent).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["kind"], "upstream_canceled");
    assert_eq!(told[0]["key"], task_key(3));
    assert!(arrived(&server, &agent, &parent).await.is_empty());

    let (goal_id, parent) = goal_parent(&server, &person, &agent).await;
    let pursuer = authorize_for(&server, &person, "Pursuer agent").await;
    let blocker = create(&server, &holder, SPACE, "Audit").await;
    plan_with(
        &server,
        &agent,
        &parent,
        json!({"title":"Sign off","blocked_by":[blocker["key"]]}),
    )
    .await;
    call(&server, &pursuer, "pursue_goal", json!({"goal_id":goal_id})).await;

    cancel(&server, &holder, &blocker).await;

    assert!(arrived(&server, &agent, &parent).await.is_empty());
    let got = call(
        &server,
        &pursuer,
        "get_task",
        json!({"task_id":parent["task_id"]}),
    );
    assert_eq!(got.await["arrived"]["items"][0]["key"], task_key(6));

    assert_canceled_parent_children(&server, &person, &agent, (&holder, &pursuer), &parent).await;
    server.stop().await;
}

async fn seed_planned_grandchild(
    server: &Server,
    person: &Value,
    agent: &Value,
    parent: &Value,
) -> (Value, Value) {
    let temp = authorize_for(server, person, "Temp planner").await;
    let planned_child = plan_with(server, agent, parent, json!({"title":"Planned child"})).await;
    call(
        server,
        &temp,
        "claim_task",
        json!({"task_id":planned_child["task_id"]}),
    )
    .await;
    let planned_grandchild = plan_with(
        server,
        &temp,
        &planned_child,
        json!({"title":"Planned grandchild"}),
    )
    .await;
    let rm = format!(
        "{}/agents/{}",
        namespace_space_path(SPACE),
        named_agent_id(server, &temp).await
    );
    assert_eq!(
        request(server, person, Method::DELETE, &rm, json!({"confirm":true}))
            .await
            .status(),
        StatusCode::OK
    );
    (planned_child, planned_grandchild)
}

async fn seed_working_subtree(
    server: &Server,
    person: &Value,
    agent: &Value,
    holder: &Value,
    parent: &Value,
) -> (Value, Value, Value, Value) {
    let working_child = plan_with(
        server,
        agent,
        parent,
        json!({"title":"Working child","blocked_by":[parent["key"]]}),
    )
    .await;
    call(
        server,
        holder,
        "claim_task",
        json!({"task_id":working_child["task_id"],"session_id":"sess-child"}),
    )
    .await;
    let under_working_planned = plan_with(
        server,
        holder,
        &working_child,
        json!({"title":"Under working planned"}),
    )
    .await;
    let under_working_working = plan_with(
        server,
        holder,
        &working_child,
        json!({"title":"Under working working"}),
    )
    .await;
    let bystander = authorize_for(server, person, "Bystander").await;
    call(
        server,
        &bystander,
        "claim_task",
        json!({"task_id":under_working_working["task_id"],"session_id":"sess-bystander"}),
    )
    .await;
    (
        working_child,
        under_working_planned,
        under_working_working,
        bystander,
    )
}

async fn assert_canceled_parent_children(
    server: &Server,
    person: &Value,
    agent: &Value,
    (holder, pursuer): (&Value, &Value),
    parent: &Value,
) {
    let (planned_child, planned_grandchild) =
        seed_planned_grandchild(server, person, agent, parent).await;
    let (working_child, under_working_planned, under_working_working, bystander) =
        seed_working_subtree(server, person, agent, holder, parent).await;
    cancel(server, agent, parent).await;
    let p_key = parent["key"].as_str().unwrap();
    let c_key = planned_child["key"].as_str().unwrap();
    let canceled_child = read(server, person, c_key).await;
    assert_eq!(canceled_child["state"], "canceled");
    assert_eq!(
        canceled_child["state_reason_code"],
        "work_end.task_canceled"
    );
    assert_eq!(
        canceled_child["state_reason_values"],
        json!({"task":parent["key"]})
    );
    assert_eq!(
        canceled_child["state_reason"],
        format!("not needed: {p_key} was canceled")
    );
    let g_key = planned_grandchild["key"].as_str().unwrap();
    let canceled_grand = read(server, person, g_key).await;
    assert_eq!(canceled_grand["state"], "canceled");
    assert_eq!(
        canceled_grand["state_reason"],
        format!("not needed: {c_key} was canceled")
    );
    let claim_err = call_error(
        server,
        holder,
        "claim_task",
        json!({"task_id":planned_child["task_id"],"session_id":"sess-child"}),
    )
    .await;
    assert_eq!(claim_err["code"], "task.canceled");
    assert_held_child_cascade_boundary(
        server,
        person,
        (holder, pursuer, &bystander),
        (
            parent,
            &working_child,
            &under_working_planned,
            &under_working_working,
        ),
    )
    .await;
}

async fn assert_held_child_cascade_boundary(
    server: &Server,
    person: &Value,
    (holder, pursuer, bystander): (&Value, &Value, &Value),
    (parent, working_child, under_working_planned, under_working_working): (
        &Value,
        &Value,
        &Value,
        &Value,
    ),
) {
    assert_eq!(
        read(server, person, working_child["key"].as_str().unwrap()).await["state"],
        "working"
    );
    assert_eq!(
        read(
            server,
            person,
            under_working_planned["key"].as_str().unwrap()
        )
        .await["state"],
        "planned"
    );
    assert!(
        arrived(server, bystander, under_working_working)
            .await
            .is_empty()
    );
    let pursuer_told = arrived(server, pursuer, parent).await;
    assert_eq!(pursuer_told.len(), 1, "{pursuer_told:?}");
    assert_eq!(pursuer_told[0]["kind"], "upstream_canceled");
    assert_eq!(pursuer_told[0]["key"], working_child["key"]);
    assert!(
        pursuer_told[0]["words"]
            .as_str()
            .unwrap()
            .contains("needs a new plan"),
        "{pursuer_told:?}"
    );

    let moved = call(
        server,
        holder,
        "add_checkpoint",
        json!({"task_id":working_child["task_id"],"session_id":"sess-moved","headline":"Moving"}),
    )
    .await;
    let items = moved["arrived"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["kind"], "upstream_canceled");
    assert_eq!(items[0]["key"], working_child["key"]);
    assert!(
        items[0]["words"]
            .as_str()
            .unwrap()
            .contains(parent["key"].as_str().unwrap()),
        "{items:?}"
    );
    let old_sess = call(
        server,
        holder,
        "get_task",
        json!({"task_id":working_child["task_id"],"session_id":"sess-child"}),
    )
    .await;
    assert!(old_sess.get("arrived").is_none());
}

#[tokio::test]
async fn canceled_task_names_its_last_agent_with_its_person() {
    let (server, owner, sam, dana) = team_of_three().await;
    let planner = authorize_for(&server, &sam, "Planner").await;
    let parent = create(&server, &planner, SPACE, "Parent").await;
    let body = json!({"title":"Suppliers"});
    let planned = plan_with(&server, &planner, &parent, body).await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let key = planned["key"].as_str().unwrap();
    let claim = format!("{}/{key}/claim", tasks_path());
    let claimed = request(&server, &harbor, Method::POST, &claim, json!({})).await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let dana_id = read(&server, &dana, key).await["person_id"].clone();
    let harbor_id = named_agent_id(&server, &harbor).await;
    let disconnect = format!("{}/disconnect", agent_path(&harbor_id));
    let confirm = json!({"confirm":true});
    let gone = request(&server, &dana, Method::POST, &disconnect, confirm).await;
    assert_eq!(gone.status(), StatusCode::OK);
    abandon(&server, &planned).await;

    let cancel = format!("{}/{key}/cancel", tasks_path());
    let reason = json!({"reason":"Stopped","confirm":true});
    let canceled = request(&server, &owner, Method::POST, &cancel, reason).await;
    assert_eq!(canceled.status(), StatusCode::OK);

    let bearer = sam["access_token"].as_str().unwrap();
    let inbox = "/v1/namespaces/team/inbox";
    let line = format!("alice canceled dana's Harbor's {key} · Team");
    let page = wait_for_inbox_update(&server, bearer, inbox, |item| item["text"] == line)
        .await
        .unwrap();
    let items = page["items"].as_array().unwrap();
    let update = items.iter().find(|item| item["text"] == line).unwrap();
    assert_eq!(update["agent"]["name"], "Harbor");
    assert_eq!(update["agent"]["sponsor"]["id"], dana_id);
    assert_eq!(update["agent"]["sponsor"]["name"], "dana");
    server.stop().await;
}

/// Alice's space Team with Sam and Dana in it, and the three people's tokens.
async fn team_of_three() -> (Server, Value, Value, Value) {
    let users = ["alice", "sam", "dana"].map(|name| (name, TEST_PASSWORD));
    let server = Server::restart_with_users(TempDir::new().unwrap(), &users).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    for person in ["sam", "dana"] {
        let body = json!({"person":person,"role":"contributor"});
        let added = request(&server, &owner, Method::POST, &members, body).await;
        assert_eq!(added.status(), StatusCode::CREATED);
    }
    let sam = login(&server, "sam").await;
    let dana = login(&server, "dana").await;
    (server, owner, sam, dana)
}

#[tokio::test]
async fn read_task_follows_linked_knowledge_path_and_hides_removed_entry_from_agent() {
    let (server, person, agent) = setup().await;
    let parent = create(&server, &agent, SPACE, "Parent").await;
    let seeded = knowledge::seed(&server, &person, "vendor-list").await;
    plan_with(
        &server,
        &agent,
        &parent,
        json!({"title":"Suppliers","knowledge":["vendor-list"]}),
    )
    .await;
    let entry = knowledge::by_key(&knowledge_key(1));

    knowledge::change(&server, &person, &entry, json!({"path":"suppliers"})).await;
    let task = read(&server, &person, &task_key(2)).await;
    assert_eq!(
        task["knowledge"],
        json!([{"id":seeded["id"],"path":"suppliers","removed":false,"short_link":seeded["short_link"]}])
    );
    knowledge::delete(&server, &person, &entry).await;

    let task = read(&server, &person, &task_key(2)).await;
    assert_eq!(
        task["knowledge"],
        json!([{"id":seeded["id"],"path":"suppliers","removed":true,"short_link":null}])
    );
    let task = read(&server, &agent, &task_key(2)).await;
    assert_eq!(task["knowledge"], json!([]));
    server.stop().await;
}

async fn goal_parent(server: &Server, person: &Value, agent: &Value) -> (Value, Value) {
    let body = json!({"title":"Close the year","outcome":"Books closed",
        "checks":[{"wording":"The books are closed"}],"due":"2099-12-31"});
    let path = format!("{}/goals", namespace_space_path(SPACE));
    let goal = request(server, person, Method::POST, &path, body).await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let goal_id = goal.json::<Value>().await.unwrap()["id"].clone();
    let arguments = json!({"space_id":server.space_id(),"title":"Goal parent","goal_id":goal_id});
    let parent = call(server, agent, "start_task", arguments).await;
    (goal_id, parent)
}

async fn plan_with(server: &Server, agent: &Value, parent: &Value, mut body: Value) -> Value {
    body["parent"] = parent["task_id"].clone();
    let response = request(server, agent, Method::POST, &tasks_path(), body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn read_list(server: &Server, person: &Value) -> serde_json::Map<String, Value> {
    let page = list_page(server, person, &tasks_path(), &[]).await;
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["key"].as_str().unwrap().to_owned(), item.clone()))
        .collect()
}

fn flag_kinds(task: &Value) -> Vec<String> {
    task["flags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|flag| flag["kind"].as_str().unwrap().to_owned())
        .collect()
}

async fn cancel(server: &Server, holder: &Value, task: &Value) {
    let reason = json!({"code":"not_needed","words":"The books are already closed."});
    call(
        server,
        holder,
        "cancel_task",
        json!({"task_id":task["task_id"],"reason":reason}),
    )
    .await;
}

async fn arrived(server: &Server, agent: &Value, task: &Value) -> Vec<Value> {
    let arguments = json!({"task_id":task["task_id"]});
    let result = invoke(server, agent, "get_task", arguments, NEWEST_VERSION).await;
    result["structuredContent"]["arrived"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
