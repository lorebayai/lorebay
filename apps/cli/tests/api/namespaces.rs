use std::process::Output;

use reqwest::Method;
use serde_json::Value;

use crate::helpers::{Server, api, assert_json_error, assert_success, body, list_items};

#[tokio::test]
async fn namespace_list_prints_personal_namespace_before_org() {
    let server = Server::start().await;
    server.login().await;
    let items = read(&server, "/namespaces").await["items"].clone();
    let personal = &items[0];
    assert_eq!(personal["kind"], "personal");
    assert_eq!(items[1]["slug"], "team");
    let text = server.run(&["namespace", "list"]).await;
    assert_success(&text);
    assert_eq!(
        stdout(&text),
        format!(
            "Slug\tName\tKind\tRole\tWaiting\tID\n{}\t{}\tpersonal\t\t0\t{}\nteam\tTeam\torg\tadmin\t0\t{}\n",
            personal["slug"].as_str().unwrap(),
            personal["name"].as_str().unwrap(),
            personal["id"].as_str().unwrap(),
            items[1]["id"].as_str().unwrap(),
        )
    );
    let json = server.run(&["namespace", "list", "--json"]).await;
    assert_success(&json);
    assert_eq!(list_items(&json), *items.as_array().unwrap());
}

#[tokio::test]
async fn namespace_show_prints_record_with_plain_permissions() {
    let server = Server::start().await;
    server.login().await;
    let record = read(&server, "/namespaces/team").await;
    let permissions: Vec<_> = record["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert!(!permissions.is_empty());
    let text = server.run(&["namespace", "show", "team"]).await;
    assert_success(&text);
    assert_eq!(
        stdout(&text),
        format!(
            "Name: Team\nSlug: team\nKind: org\nAddress: {}\nRole: admin\nPermissions: {}\nID: {}\n",
            record["address"].as_str().unwrap(),
            permissions.join(", "),
            record["id"].as_str().unwrap(),
        )
    );
    let json = server.run(&["namespace", "show", "team", "--json"]).await;
    assert_success(&json);
    assert_eq!(body(&json), record);
}

#[tokio::test]
async fn namespace_show_refuses_namespace_without_sign_in() {
    let server = Server::start().await;
    server.login().await;
    let items = read(&server, "/namespaces").await["items"].clone();
    let personal = items[0]["slug"].as_str().unwrap();
    let refused = server.run(&["namespace", "show", personal, "--json"]).await;
    assert_json_error(&refused, 4, "not_found.generic");
    let conflicting = server
        .run(&[
            "namespace",
            "show",
            "team",
            "--namespace",
            personal,
            "--json",
        ])
        .await;
    assert_json_error(&conflicting, 2, "cli.usage");
}

async fn read(server: &Server, path: &str) -> Value {
    let token = server.credentials()["access_token"].clone();
    server
        .json(Method::GET, &api(path), Value::Null, token.as_str())
        .await
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}
