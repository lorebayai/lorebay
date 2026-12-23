use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, Server, assert_json_error, assert_success, body, list_items, terminal_answer,
};

#[tokio::test]
async fn person_remove_prints_the_list_and_removes_only_when_confirmed() {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna", "bobby", "carol"]).await;
    server.enable_username_changes().await;
    let (anna, bobby) = (
        person_id(&server, "anna").await,
        person_id(&server, "bobby").await,
    );
    for id in [&anna, &bobby] {
        let change = ["person", "change", id, "--name", "Sam Lee"];
        assert_success(&server.run(&change).await);
    }

    let shared = ["person", "remove", "sam lee", "--yes", "--json"];
    let error = assert_json_error(&server.run(&shared).await, 2, "validation.failed");
    let detail = error["detail"].as_str().unwrap();
    assert!(
        detail.contains(&anna) && detail.contains(&bobby),
        "{detail}"
    );
    let remove = ["person", "remove", "carol"];
    let without_terminal = server.run(&remove).await;
    let refused = terminal_answer(&server, &remove, b"n\n").await;
    for output in [without_terminal, refused] {
        assert_eq!(output.status.code(), Some(2));
        let shown = String::from_utf8_lossy(&output.stderr);
        assert!(shown.starts_with("Removing carol from Team:\n  carol loses access"));
    }

    let by_id = ["person", "remove", "--id", &anna];
    let confirmed = terminal_answer(&server, &by_id, b"y\n").await;
    assert_success(&confirmed);
    let done = format!("Sam Lee removed from Team by {} · ", server.username);
    assert!(String::from_utf8_lossy(&confirmed.stdout).starts_with(&done));
    let carol = person_id(&server, "carol").await;
    let yes = server
        .run(&["person", "remove", "carol", "--yes", "--json"])
        .await;
    assert_success(&yes);
    assert_eq!(body(&yes)["id"], json!(carol));
    assert!(body(&yes)["preview"].is_array());
    assert_eq!(body(&yes)["outcome"], json!("done"));
}

#[tokio::test]
async fn person_remove_prints_the_servers_refusal() {
    let server = Server::signed_in().await;
    let remove = ["person", "remove", SECOND_USERNAME, "--yes", "--json"];
    assert_json_error(&server.run(&remove).await, 1, "person.users_file");

    server.login_as(SECOND_USERNAME).await;
    let owner = ["person", "remove", &server.username, "--yes", "--json"];
    let refused = server.run_as(SECOND_USERNAME, &owner).await;
    assert_json_error(&refused, 1, "access.role_not_allowed");
}

async fn person_id(server: &Server, username: &str) -> String {
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let person: Value = list_items(&listed)
        .into_iter()
        .find(|person| person["username"] == username)
        .unwrap_or_default();
    person["id"].as_str().unwrap_or_default().to_owned()
}
