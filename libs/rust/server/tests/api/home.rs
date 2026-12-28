use anyhow::Result;
use lorebay_testkit::{
    AuthKind, NamespaceMode, PersonHandle, RunningServer, TestConfig, TokenHandle, TwoTenants,
    assert_isolation_problem as problem, call_isolation_tool, read_isolation_json as read,
    two_tenants,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::reference_host::{body, start};
use crate::helpers::{Fixture, browser_session, json_call, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

#[tokio::test]
async fn create_home_layout_returns_same_home_when_called_twice() -> Result<()> {
    let (server, tenants) = served().await?;
    let path = layout(&tenants);

    let first = send(&server, Method::POST, &path, &tenants.alice, json!({})).await?;
    let first = body(first, StatusCode::CREATED).await?;
    let second = send(&server, Method::POST, &path, &tenants.alice, json!({})).await?;
    let second = body(second, StatusCode::OK).await?;

    assert_eq!(second["layout"], first["layout"]);
    server.finish().await
}

#[tokio::test]
async fn create_home_layout_applies_follow_along_when_reader_views_every_space() -> Result<()> {
    let (server, tenants) = served().await?;
    let spaces = space(&server, &tenants).await?;
    let member = json!({"person":tenants.bob.username,"role":"viewer"});
    let members = format!("{spaces}/members");
    let added = send(&server, Method::POST, &members, &tenants.alice, member).await?;
    anyhow::ensure!(added.status().is_success(), "{}", added.text().await?);

    let path = layout(&tenants);
    let created = send(&server, Method::POST, &path, &tenants.bob, json!({})).await?;
    let created = body(created, StatusCode::CREATED).await?;

    assert_eq!(created["layout"]["template"], "follow_along");
    server.finish().await
}

#[tokio::test]
async fn change_home_layout_returns_layout_changed_when_revision_is_stale() -> Result<()> {
    let (server, tenants) = served().await?;
    let path = layout(&tenants);
    let created = send(&server, Method::POST, &path, &tenants.alice, json!({})).await?;
    let created = body(created, StatusCode::CREATED).await?;
    let first = json!({"remove":created["layout"]["widgets"][0]["id"]});
    let removed = send(&server, Method::PATCH, &path, &tenants.alice, first).await?;
    body(removed, StatusCode::OK).await?;

    let stale = json!({"revision":created["layout"]["revision"],"widgets":[],"pins":[]});
    let response = send(&server, Method::PATCH, &path, &tenants.alice, stale).await?;

    problem(response, StatusCode::CONFLICT, "home.layout_changed").await?;
    server.finish().await
}

#[tokio::test]
async fn change_home_layout_applies_add_and_remove_to_current_layout() -> Result<()> {
    let (server, tenants) = served().await?;
    let spaces = space(&server, &tenants).await?;
    let entry = json!({"path":"guide.md","summary":"Guide","content":"Steps"});
    let knowledge = format!("{spaces}/knowledge");
    let entry = send(&server, Method::POST, &knowledge, &tenants.alice, entry).await?;
    let entry = body(entry, StatusCode::CREATED).await?;
    let path = layout(&tenants);
    let created = send(&server, Method::POST, &path, &tenants.alice, json!({})).await?;
    let created = body(created, StatusCode::CREATED).await?;
    let home = path.trim_end_matches("/layout");
    let pin = json!({"add":{"kind":"entry","id":entry["id"]}});
    let pins = format!("{home}/pins");
    let pinned = send(&server, Method::PATCH, &pins, &tenants.alice, pin).await?;
    let pinned = body(pinned, StatusCode::OK).await?;

    let add = json!({"add":{"kind":"live_now","size":"m"}});
    let added = send(&server, Method::PATCH, &path, &tenants.alice, add).await?;
    body(added, StatusCode::OK).await?;
    let first = json!({"remove":created["layout"]["widgets"][0]["id"]});
    let removed = send(&server, Method::PATCH, &path, &tenants.alice, first).await?;
    let removed = body(removed, StatusCode::OK).await?;

    let mut expected = kinds(&created);
    expected.remove(0);
    expected.push("live_now".into());
    assert_eq!(kinds(&removed), expected);
    let template = format!("{home}/template");
    let decide = json!({"template":"decide"});
    let changed = send(&server, Method::PATCH, &template, &tenants.alice, decide).await?;
    let changed = body(changed, StatusCode::OK).await?;
    assert_eq!(changed["layout"]["pins"], pinned["layout"]["pins"]);
    server.finish().await
}

#[tokio::test]
async fn change_home_layout_saves_widgets_and_pin_order_when_person_left_filtered_space()
-> Result<()> {
    let (server, tenants) = served().await?;
    let (kept, slug) = shared_spaces(&server, &tenants).await?;
    let path = layout(&tenants);
    let created = send(&server, Method::POST, &path, &tenants.bob, json!({})).await?;
    let created = body(created, StatusCode::CREATED).await?;
    assert_eq!(kinds(&created)[0], "since_you_looked");
    pin_entries(&server, &tenants, &kept).await?;
    let add = json!({"add":{"kind":"live_now","size":"m","filters":{"spaces":[slug]}}});
    let added = send(&server, Method::PATCH, &path, &tenants.bob, add).await?;
    let added = body(added, StatusCode::OK).await?;
    let org = &tenants.org_a.as_ref().unwrap().slug;
    let member = format!(
        "/v1/namespaces/{org}/spaces/{slug}/members/{}",
        tenants.bob.username
    );
    let confirm = json!({"confirm":true});
    let removed = send(&server, Method::DELETE, &member, &tenants.alice, confirm).await?;
    anyhow::ensure!(removed.status().is_success(), "{}", removed.text().await?);

    let layout = &added["layout"];
    let mut widgets: Vec<Value> = layout["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|widget| json!({"id":widget["id"],"size":widget["size"],"filters":widget["filters"]}))
        .collect();
    widgets.last_mut().unwrap()["size"] = json!("l");
    widgets.rotate_right(1);
    widgets.push(json!({"kind":"pinned","size":"s","filters":{}}));
    let pins = [&layout["pins"][1]["id"], &layout["pins"][0]["id"]];
    let save = json!({"revision":layout["revision"],"widgets":widgets,"pins":pins});
    let saved = send(&server, Method::PATCH, &path, &tenants.bob, save).await?;
    let saved = body(saved, StatusCode::OK).await?;

    let mut expected = kinds(&added);
    expected.rotate_right(1);
    expected.push("pinned".into());
    assert_eq!(kinds(&saved), expected);
    assert_eq!(saved["layout"]["widgets"][0]["size"], "l");
    assert_eq!(saved["layout"]["pins"][0]["id"], *pins[0]);
    let twice = json!([widgets[0], widgets[0]]);
    let twice = json!({"revision":saved["layout"]["revision"],"widgets":twice,"pins":pins});
    let response = send(&server, Method::PATCH, &path, &tenants.bob, twice).await?;
    problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    server.finish().await
}

#[tokio::test]
async fn change_home_layout_returns_layout_changed_when_saved_widget_loses_its_space() -> Result<()>
{
    let (server, tenants) = served().await?;
    let (kept, slug) = shared_spaces(&server, &tenants).await?;
    let path = layout(&tenants);
    let created = send(&server, Method::POST, &path, &tenants.bob, json!({})).await?;
    body(created, StatusCode::CREATED).await?;
    let kept_slug = kept.rsplit_once('/').unwrap().1;
    let mut added = Value::Null;
    for spaces in [json!([slug]), json!([slug, kept_slug])] {
        let add = json!({"add":{"kind":"feed","size":"s","filters":{"spaces":spaces}}});
        let response = send(&server, Method::PATCH, &path, &tenants.bob, add).await?;
        added = body(response, StatusCode::OK).await?;
    }
    let layout = &added["layout"];
    let count = layout["widgets"].as_array().unwrap().len();
    let both = &layout["widgets"][count - 1];
    let left = format!("{}/{slug}", kept.rsplit_once('/').unwrap().0);
    let confirm = json!({"confirm":true});
    let archive = format!("{left}/archive");
    let archived = send(&server, Method::POST, &archive, &tenants.alice, confirm).await?;
    anyhow::ensure!(archived.status().is_success(), "{}", archived.text().await?);
    let confirm = json!({"confirm":true,"name":"Leaving"});
    let deleted = send(&server, Method::DELETE, &left, &tenants.alice, confirm).await?;
    anyhow::ensure!(deleted.status().is_success(), "{}", deleted.text().await?);

    let read = send(&server, Method::GET, &path, &tenants.bob, json!({})).await?;
    let read = body(read, StatusCode::OK).await?;
    let widgets = read["layout"]["widgets"].as_array().unwrap();
    assert_eq!(widgets.len(), count - 1);
    assert_eq!(
        widgets[count - 2]["filters"]["spaces"],
        json!([both["filters"]["spaces"][1]])
    );
    let stale: Vec<Value> = layout["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|widget| json!({"id":widget["id"],"size":widget["size"],"filters":widget["filters"]}))
        .collect();
    let save = json!({"revision":layout["revision"],"widgets":stale,"pins":[]});
    let response = send(&server, Method::PATCH, &path, &tenants.bob, save).await?;
    problem(response, StatusCode::CONFLICT, "home.layout_changed").await?;
    server.finish().await
}

#[tokio::test]
async fn change_home_pins_returns_too_many_pins_when_person_holds_configured_number() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.release.insert("home".into(), true);
    fixture.config.spaces.advanced.home_pins = Some(3);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    let space = json!({"name":"Pins"});
    let space = json_call(internal, ("POST", spaces), &alice, space, 201).await;
    let knowledge = format!("{spaces}/{}/knowledge", space["slug"].as_str().unwrap());
    let mut pins = Vec::new();
    for name in ["one.md", "two.md", "three.md", "four.md"] {
        let entry = json!({"path":name,"summary":"Guide","content":"Steps"});
        let entry = json_call(internal, ("POST", &knowledge), &alice, entry, 201).await;
        pins.push(json!({"add":{"kind":"entry","id":entry["id"]}}));
    }
    let layout = ("POST", "/v1/namespaces/team/home/layout");
    json_call(internal, layout, &alice, json!({}), 201).await;
    let path = ("PATCH", "/v1/namespaces/team/home/pins");
    for pin in &pins[..3] {
        json_call(internal, path, &alice, pin.clone(), 200).await;
    }

    let refused = json_call(internal, path, &alice, pins[3].clone(), 409).await;

    assert_eq!(refused["code"], "home.too_many_pins");
    assert_eq!(
        refused["detail"],
        "Home holds up to 3 pins. Unpin one to pin another."
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_home_layout_returns_browser_only_when_caller_uses_cli_token() -> Result<()> {
    let (server, tenants) = served().await?;
    let org = tenants.org_a.as_ref().unwrap();
    let cli: TokenHandle = server
        .host
        .mint_token(&tenants.alice, org, AuthKind::CliDevice)
        .await?;

    let response = server
        .request(Method::GET, &layout(&tenants), Some(&cli))
        .send()
        .await?;

    problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await?;
    server.finish().await
}

#[tokio::test]
async fn space_layout_refuses_callers_before_it_reads_their_key() -> Result<()> {
    let (server, tenants) = served().await?;
    let org = tenants.org_a.as_ref().unwrap();
    let space = space(&server, &tenants).await?;
    let path = format!("{space}/layout");
    let cli: TokenHandle = server
        .host
        .mint_token(&tenants.alice, org, AuthKind::CliDevice)
        .await?;
    let read = server.request(Method::GET, &path, Some(&cli)).send();
    problem(read.await?, StatusCode::FORBIDDEN, "caller.browser_only").await?;
    let member = json!({"person":tenants.bob.username,"role":"admin"});
    let members = format!("{space}/members");
    let added = send(&server, Method::POST, &members, &tenants.alice, member).await?;
    anyhow::ensure!(added.status().is_success(), "{}", added.text().await?);
    let own = format!("/v1/namespaces/{}/spaces", tenants.personal_b.slug);
    let new = json!({"name":"Own reading"});
    let created = send(&server, Method::POST, &own, &tenants.bob, new).await?;
    let created = body(created, StatusCode::CREATED).await?;
    let own = format!("{own}/{}/layout", created["slug"].as_str().unwrap());
    let keys = [Uuid::now_v7().to_string(), Uuid::now_v7().to_string()];
    let save = async |path: &str, key: &str, size: &str| {
        let widgets = json!([{"kind":"goals","size":size,"instance_id":null,"filters":{}}]);
        let request = server.request(Method::PATCH, path, Some(&tenants.bob.browser));
        let request = request.header("Idempotency-Key", key);
        let request = request.json(&json!({"revision":0,"widgets":widgets}));
        request.send().await
    };
    body(save(&own, &keys[0], "l").await?, StatusCode::OK).await?;
    body(save(&path, &keys[1], "l").await?, StatusCode::OK).await?;

    // A slug that isn't the caller's reads their own tenant, which holds this space.
    let elsewhere = own.replacen(&tenants.personal_b.slug, &tenants.personal_c.slug, 1);
    let wrong = save(&elsewhere, &keys[0], "m").await?;
    problem(wrong, StatusCode::NOT_FOUND, "not_found.generic").await?;
    let demoted = format!("{members}/{}", tenants.bob.username);
    let role = json!({"role":"contributor"});
    let changed = send(&server, Method::PATCH, &demoted, &tenants.alice, role).await?;
    anyhow::ensure!(changed.status().is_success(), "{}", changed.text().await?);
    for size in ["l", "m"] {
        let refused = body(save(&path, &keys[1], size).await?, StatusCode::FORBIDDEN).await?;
        assert_eq!(refused["code"], "access.role_not_allowed");
        assert_eq!(
            refused["detail"],
            "Only Owners and Admins of Home reading can change this."
        );
    }
    server.finish().await
}

#[tokio::test]
async fn hide_setup_card_returns_role_not_allowed_when_demoted_lead_repeats_a_dismiss() -> Result<()>
{
    let (server, tenants) = served().await?;
    let space = space(&server, &tenants).await?;
    let member = json!({"person":tenants.bob.username,"role":"admin"});
    let members = format!("{space}/members");
    let added = send(&server, Method::POST, &members, &tenants.alice, member).await?;
    anyhow::ensure!(added.status().is_success(), "{}", added.text().await?);
    let path = format!("{space}/setup-card/hide");
    let hide = async |key: &str, input: Value| {
        let request = server.request(Method::POST, &path, Some(&tenants.bob.browser));
        request
            .header("Idempotency-Key", key)
            .json(&input)
            .send()
            .await
    };
    let key = Uuid::now_v7().to_string();
    let dismiss = json!({"for_everyone":true});
    body(hide(&key, dismiss.clone()).await?, StatusCode::OK).await?;
    let demoted = format!("{members}/{}", tenants.bob.username);
    let role = json!({"role":"contributor"});
    let changed = send(&server, Method::PATCH, &demoted, &tenants.alice, role).await?;
    anyhow::ensure!(changed.status().is_success(), "{}", changed.text().await?);
    let undo = json!({"for_everyone":true,"hidden":false});
    let undone = send(&server, Method::POST, &path, &tenants.alice, undo).await?;
    body(undone, StatusCode::OK).await?;

    let repeated = body(hide(&key, dismiss).await?, StatusCode::FORBIDDEN).await?;

    assert_eq!(repeated["code"], "access.role_not_allowed");
    let layout = format!("{space}/layout?page=overview");
    let read = send(&server, Method::GET, &layout, &tenants.alice, json!({})).await?;
    let read = body(read, StatusCode::OK).await?;
    assert_eq!(read["setup_card"]["dismissed"], Value::Null);
    let own = Uuid::now_v7().to_string();
    body(hide(&own, json!({})).await?, StatusCode::OK).await?;
    server.finish().await
}

#[tokio::test]
async fn get_figure_serves_returned_failed_and_preserves_done_lately() -> Result<()> {
    let (server, tenants) = served().await?;
    let space = space(&server, &tenants).await?;
    let found = send(&server, Method::GET, &space, &tenants.alice, json!({})).await?;
    let found = body(found, StatusCode::OK).await?;
    let (id, slug) = (
        found["id"].as_str().unwrap(),
        found["slug"].as_str().unwrap(),
    );
    let org = &tenants.org_a.as_ref().unwrap().slug;
    let figures = format!("/v1/namespaces/{org}/figures");
    let get =
        async |path: String| send(&server, Method::GET, &path, &tenants.alice, json!({})).await;

    let served = get(format!("{figures}/done-lately?space={slug}&space_id={id}")).await?;
    let member = json!({"person":tenants.bob.username,"role":"viewer"});
    let members = format!("{space}/members");
    let added = send(&server, Method::POST, &members, &tenants.alice, member).await?;
    anyhow::ensure!(added.status().is_success(), "{}", added.text().await?);
    let returned = send(
        &server,
        Method::GET,
        &format!("{figures}/returned-failed?space_id={id}"),
        &tenants.bob,
        json!({}),
    )
    .await?;
    let unserved = get(format!("{figures}/agent-activity")).await?;
    let unknown = get(format!("{figures}/done-lately?since=1")).await?;
    let other = uuid::Uuid::now_v7();
    let beside = get(format!(
        "{figures}/done-lately?space={slug}&space_id={other}"
    ))
    .await?;

    for refused in [format!("goals=all&space={slug}"), "goals=theirs".to_owned()] {
        let answer = get(format!("{figures}/done-lately?{refused}")).await?;
        problem(
            answer,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await?;
    }
    let every = get(format!("{figures}/done-lately?goals=all")).await?;
    body(every, StatusCode::OK).await?;
    assert_eq!(body(served, StatusCode::OK).await?["subject"]["id"], id);
    let returned = body(returned, StatusCode::OK).await?;
    assert_eq!(returned["subject"]["id"], id);
    assert_eq!(returned["window"]["unit"], "day");
    assert_eq!(returned["items"], json!([]));
    assert_task_outcomes(&server, &tenants.bob, org, (id, slug)).await?;
    let unsupported = "server.feature_unsupported";
    problem(unserved, StatusCode::NOT_IMPLEMENTED, unsupported).await?;
    problem(unknown, StatusCode::BAD_REQUEST, "validation.malformed").await?;
    problem(beside, StatusCode::NOT_FOUND, "not_found.generic").await?;
    server.finish().await
}

async fn assert_task_outcomes(
    server: &RunningServer,
    bob: &lorebay_testkit::PersonHandle,
    org: &str,
    (id, slug): (&str, &str),
) -> Result<()> {
    let base = format!("/v1/namespaces/{org}/spaces");
    let get = async |path: String| send(server, Method::GET, &path, bob, json!({})).await;
    let by_id = body(
        get(format!("{base}/{id}/tasks/outcomes")).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(by_id["space"]["id"], id);
    assert_eq!(by_id["items"], json!([]));
    assert!(by_id["next_cursor"].is_null());
    let by_slug = body(
        get(format!("{base}/{slug}/tasks/outcomes")).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(by_slug["space"]["id"], id);
    let bad = get(format!("{base}/{id}/tasks/outcomes?since=1")).await?;
    problem(bad, StatusCode::BAD_REQUEST, "validation.malformed").await?;
    Ok(())
}

#[tokio::test]
async fn get_agent_spend_serves_the_space_subject_and_refuses_agent_selectors() -> Result<()> {
    let (server, tenants) = served().await?;
    let space = space(&server, &tenants).await?;
    let found = send(&server, Method::GET, &space, &tenants.alice, json!({})).await?;
    let found = body(found, StatusCode::OK).await?;
    let id = found["id"].as_str().unwrap();
    let org = &tenants.org_a.as_ref().unwrap().slug;
    let route = format!("/v1/namespaces/{org}/figures/agent-spend");
    let get = async |path: &str| send(&server, Method::GET, path, &tenants.alice, json!({})).await;
    let answer = body(
        get(&format!("{route}?space_id={id}")).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(answer["figure"], "agent-spend");
    assert_eq!(answer["subject"]["id"], id);
    assert_eq!(answer["window"]["unit"], "day");
    assert_eq!(answer["items"], json!([]));
    let spec = body(get("/v1/openapi.json").await?, StatusCode::OK).await?;
    let parameters =
        spec["paths"]["/v1/namespaces/{namespace}/figures/agent-spend"]["get"]["parameters"]
            .as_array()
            .unwrap();
    let mut query: Vec<_> = parameters
        .iter()
        .filter(|parameter| parameter["in"] == "query")
        .map(|parameter| parameter["name"].as_str().unwrap())
        .collect();
    query.sort_unstable();
    assert_eq!(query, ["cursor", "limit", "space", "space_id"]);
    for path in [
        route.clone(),
        format!("{route}?space_id={id}&agent=Scout"),
        format!("{route}?space_id={id}&agents={id}"),
    ] {
        problem(
            get(&path).await?,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
    }
    server.finish().await
}

#[tokio::test]
async fn list_namespace_files_serves_results_to_a_person_only() -> Result<()> {
    let (server, tenants) = served().await?;
    let org = tenants.org_a.as_ref().unwrap();
    let files = format!("/v1/namespaces/{}/files", org.slug);
    let results = format!("{files}?view=results&limit=5");
    let filtered = format!("{results}&folder=ops");
    let agent = server
        .host
        .mint_token(&tenants.alice, org, AuthKind::AgentSignIn)
        .await?;
    let prompt = format!("{}/join-prompt?tool=other", space(&server, &tenants).await?);
    let prompt = read(&server, &prompt, &tenants.alice.browser).await?;
    let join = json!({"name":"Scout","code":prompt["join_code"]});
    call_isolation_tool(&server, org, &agent, "join_space", join).await?;

    let served = send(&server, Method::GET, &results, &tenants.alice, json!({})).await?;
    let missing = send(&server, Method::GET, &files, &tenants.alice, json!({})).await?;
    let filtered = send(&server, Method::GET, &filtered, &tenants.alice, json!({})).await?;
    let refused = server
        .request(Method::GET, &results, Some(&agent))
        .send()
        .await?;

    body(served, StatusCode::OK).await?;
    problem(
        missing,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    problem(filtered, StatusCode::BAD_REQUEST, "validation.malformed").await?;
    problem(refused, StatusCode::FORBIDDEN, "caller.person_only").await?;
    server.finish().await
}

/// Two of Alice's spaces with Bob in both, the second joined last and holding a goal.
async fn shared_spaces(server: &RunningServer, tenants: &TwoTenants) -> Result<(String, String)> {
    let kept = space(server, tenants).await?;
    let spaces = kept.rsplit_once('/').unwrap().0;
    let left = json!({"name":"Leaving"});
    let left = send(server, Method::POST, spaces, &tenants.alice, left).await?;
    let left = body(left, StatusCode::CREATED).await?;
    let slug = left["slug"].as_str().unwrap().to_owned();
    let left = format!("{spaces}/{slug}");
    let goal = json!({"title":"Ship", "outcome":"It ships",
        "checks":[{"wording":"It works"}], "due":"2099-12-31"});
    let goals = format!("{left}/goals");
    let goal = send(server, Method::POST, &goals, &tenants.alice, goal).await?;
    body(goal, StatusCode::CREATED).await?;
    for space in [&kept, &left] {
        let member = json!({"person":tenants.bob.username,"role":"contributor"});
        let members = format!("{space}/members");
        let added = send(server, Method::POST, &members, &tenants.alice, member).await?;
        anyhow::ensure!(added.status().is_success(), "{}", added.text().await?);
    }
    Ok((kept, slug))
}

/// Bob pins two entries of the space.
async fn pin_entries(server: &RunningServer, tenants: &TwoTenants, space: &str) -> Result<()> {
    let path = layout(tenants);
    let pins = format!("{}/pins", path.trim_end_matches("/layout"));
    for name in ["one.md", "two.md"] {
        let entry = json!({"path":name,"summary":"Guide","content":"Steps"});
        let knowledge = format!("{space}/knowledge");
        let entry = send(server, Method::POST, &knowledge, &tenants.alice, entry).await?;
        let entry = body(entry, StatusCode::CREATED).await?;
        let pin = json!({"add":{"kind":"entry","id":entry["id"]}});
        let pinned = send(server, Method::PATCH, &pins, &tenants.bob, pin).await?;
        body(pinned, StatusCode::OK).await?;
    }
    Ok(())
}

async fn served() -> Result<(RunningServer, TwoTenants)> {
    let server = start(TestConfig::from_environment(NamespaceMode::OrgAndPersonal)).await?;
    let tenants = two_tenants(&server).await?;
    Ok((server, tenants))
}

fn layout(tenants: &TwoTenants) -> String {
    let org = tenants.org_a.as_ref().unwrap();
    format!("/v1/namespaces/{}/home/layout", org.slug)
}

/// Alice's new space in her org, as its path.
async fn space(server: &RunningServer, tenants: &TwoTenants) -> Result<String> {
    let org = tenants.org_a.as_ref().unwrap();
    let path = format!("/v1/namespaces/{}/spaces", org.slug);
    let new = json!({"name":"Home reading"});
    let created = send(server, Method::POST, &path, &tenants.alice, new).await?;
    let created = body(created, StatusCode::CREATED).await?;
    Ok(format!("{path}/{}", created["slug"].as_str().unwrap()))
}

async fn send(
    server: &RunningServer,
    method: Method,
    path: &str,
    person: &PersonHandle,
    input: Value,
) -> Result<reqwest::Response> {
    let request = server.request(method, path, Some(&person.browser));
    Ok(request.json(&input).send().await?)
}

fn kinds(home: &Value) -> Vec<String> {
    let widgets = home["layout"]["widgets"].as_array().into_iter().flatten();
    widgets
        .filter_map(|widget| widget["kind"].as_str().map(str::to_owned))
        .collect()
}
