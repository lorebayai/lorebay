use anyhow::Result;
use lorebay_testkit::{
    AuthKind, NamespaceMode, PersonHandle, RunningServer, TestConfig, TokenHandle, TwoTenants,
    assert_isolation_problem as problem, two_tenants,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::reference_host::{body, start};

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
