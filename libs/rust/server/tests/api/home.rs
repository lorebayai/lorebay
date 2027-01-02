use anyhow::Result;
use lorebay_testkit::{
    AuthKind, NamespaceMode, PersonHandle, RunningServer, TestConfig, TokenHandle, TwoTenants,
    assert_isolation_problem as problem, two_tenants,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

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
async fn change_home_layout_saves_and_resizes_space_filter_when_name_limit_is_twenty() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.release.insert("home".into(), true);
    fixture.config.texts.advanced.name = Some(20);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let space = json_call(
        internal,
        ("POST", "/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Planning"}),
        201,
    )
    .await;
    let path = "/v1/namespaces/team/home/layout";
    let home = json_call(internal, ("POST", path), &alice, json!({}), 201).await;
    let filters = json!({"spaces":[space["id"]]});
    let save = json!({
        "revision":home["layout"]["revision"],
        "widgets":[{"kind":"waiting_on_you","size":"s","filters":filters}],
        "pins":[]
    });
    let saved = json_call(internal, ("PATCH", path), &alice, save, 200).await;
    let mut widgets = saved["layout"]["widgets"].clone();
    assert_eq!(widgets[0]["filters"], filters);
    widgets[0]["size"] = json!("l");
    let resize = json!({
        "revision":saved["layout"]["revision"],"widgets":widgets,"pins":[]
    });

    json_call(internal, ("PATCH", path), &alice, resize, 200).await;

    let read = json_call(internal, ("GET", path), &alice, json!({}), 200).await;
    assert_eq!(read["layout"]["widgets"][0]["size"], "l");
    assert_eq!(read["layout"]["widgets"][0]["filters"], filters);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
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
async fn trim_status_is_private_to_the_space() -> Result<()> {
    let (server, tenants) = served().await?;
    let org = tenants.org_a.as_ref().unwrap();
    let spaces = format!("/v1/namespaces/{}/spaces", org.id);
    let created = send(
        &server,
        Method::POST,
        &spaces,
        &tenants.alice,
        json!({"name":"Archives"}),
    )
    .await?;
    let space = body(created, StatusCode::CREATED).await?;
    let id = space["id"].as_str().unwrap();
    let path = format!("{spaces}/{id}/files/versions/trim");

    let owner = send(&server, Method::GET, &path, &tenants.alice, json!({})).await?;
    assert_eq!(
        body(owner, StatusCode::OK).await?,
        json!({"space_id":id,"run":null})
    );
    let outsider = send(&server, Method::GET, &path, &tenants.carol, json!({})).await?;
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    let signed_out = server.request(Method::GET, &path, None).send().await?;
    assert_eq!(signed_out.status(), StatusCode::UNAUTHORIZED);
    server.finish().await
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
