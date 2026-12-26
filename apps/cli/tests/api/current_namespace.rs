use std::fs;

use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::cli_sign_in::logout_detail;
use crate::helpers::{
    CREDENTIALS_FILE, SECOND_USERNAME, Server, api, ask_question_request, assert_json_error,
    assert_success, body, create, create_task, how_to_choose, list_items,
};

#[tokio::test]
async fn commands_keep_working_after_org_slug_changes() {
    let mut server = Server::signed_in().await;
    let space = create(&server, "Plans").await;
    let id = server.team_id().await;
    server.rename_org("acme").await;

    let listed = server.run(&["namespace", "list"]).await;

    assert_success(&listed);
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let row = listed.lines().find(|line| line.ends_with(&id)).unwrap();
    assert!(row.starts_with("acme\t"), "{row}");
    let spaces = server
        .run(&["space", "list", "--namespace", "acme", "--json"])
        .await;
    assert_success(&spaces);
    assert_eq!(list_items(&spaces)[0]["slug"], space);
}

#[tokio::test]
async fn login_and_space_use_make_their_namespace_current() {
    let (server, personal) = two_namespaces().await;
    assert_eq!(current(&server).await, "team");
    let arguments = ["space", "create", "Plans", "--namespace", &personal];
    assert_success(&server.run(&arguments).await);

    let used = server
        .run(&["space", "use", &format!("{personal}/plans")])
        .await;

    assert_success(&used);
    assert_eq!(current(&server).await, personal);
    server.login_in("team").await;
    assert_eq!(current(&server).await, "team");
}

#[tokio::test]
async fn namespace_flag_picks_by_slug_or_id_for_one_command() {
    let (server, personal) = two_namespaces().await;
    let personal_id = server.namespace_id(None, &personal).await;

    for name in [&personal, &personal_id] {
        let shown = server.run(&["status", "--namespace", name, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["sign_in"]["namespace"]["slug"], personal);
    }

    assert_eq!(current(&server).await, "team");
    let refused = server
        .run(&["space", "list", "--namespace", "nowhere", "--json"])
        .await;
    let error = assert_json_error(&refused, 2, "cli.usage");
    assert_eq!(error["detail"], how_to_choose(&format!("{personal}, team")));
}

#[tokio::test]
async fn logout_names_the_next_current_only_when_it_changes() {
    let (server, personal) = two_namespaces().await;

    let signed_out = server.run(&["logout"]).await;

    assert_success(&signed_out);
    assert_eq!(
        String::from_utf8_lossy(&signed_out.stdout),
        format!(
            "{} Commands on this device now act in {personal}.\n",
            logout_detail(&server)
        )
    );
    server.login_in("team").await;
    let other = server
        .run(&["logout", "--namespace", &personal, "--json"])
        .await;
    assert_success(&other);
    assert_eq!(body(&other), json!({"detail": logout_detail(&server)}));
    assert_eq!(current(&server).await, "team");
}

#[tokio::test]
async fn logout_of_current_of_three_leaves_none_until_one_is_left() {
    let (server, personal) = three_namespaces().await;

    assert_success(&server.run(&["logout"]).await);

    let others = how_to_choose(&format!("{personal}, {SECOND_USERNAME}"));
    assert_eq!(refusal(&server, 2, "cli.usage").await, others);
    let second = server
        .run(&["logout", "--namespace", SECOND_USERNAME])
        .await;
    assert_success(&second);
    assert_eq!(current(&server).await, personal);
}

#[tokio::test]
async fn sign_in_ended_by_server_switches_nothing() {
    let (server, personal) = two_namespaces().await;
    end_sign_in(&server, "team").await;

    let met = refusal(&server, 3, "cli_sign_in.ended").await;

    let others = how_to_choose(&personal);
    assert!(met.ends_with(&others), "{met}");
    assert_eq!(refusal(&server, 2, "cli.usage").await, others);
}

#[tokio::test]
async fn logout_after_server_ended_current_makes_none_current() {
    let (server, personal) = three_namespaces().await;
    end_sign_in(&server, "team").await;
    refusal(&server, 3, "cli_sign_in.ended").await;

    let arguments = ["logout", "--namespace", SECOND_USERNAME];
    assert_success(&server.run(&arguments).await);

    let others = how_to_choose(&personal);
    assert_eq!(refusal(&server, 2, "cli.usage").await, others);
}

#[tokio::test]
async fn reference_to_another_namespace_than_flag_changes_nothing() {
    let (server, personal, space) = two_namespaces_with_task().await;
    let reference = format!("team/{space}#T-1");
    let personal_reference = format!("{personal}/{space}#T-1");
    let comment = ["comment", "add", &reference, "--body", "Stray", "--json"];

    for extra in [&[][..], &["--space", &space]] {
        let arguments = [&comment, extra, &["--namespace", &personal]].concat();
        assert_json_error(&server.run(&arguments).await, 4, "not_found.generic");
    }

    for target in [&reference, &personal_reference] {
        let listed = server.run(&["comment", "list", target, "--json"]).await;
        assert_success(&listed);
        assert!(list_items(&listed).is_empty());
    }
}

#[tokio::test]
async fn reference_beside_space_slug_keeps_its_namespace() {
    let (server, personal, space) = two_namespaces_with_task().await;
    use_space(&server, &personal).await;
    let reference = format!("team/{space}#T-1");

    let shown = server
        .run(&["task", "show", &reference, "--space", &space, "--json"])
        .await;

    assert_success(&shown);
    assert_eq!(body(&shown)["title"], "Team task");
}

#[tokio::test]
async fn old_org_slug_reaches_its_org_while_another_is_current() {
    let (mut server, personal, space) = two_namespaces_with_task().await;
    server.rename_org("acme").await;
    assert_eq!(current(&server).await, "acme");
    use_space(&server, &personal).await;
    let address = format!("{}/team/{space}/tasks/T-1", server.url);

    for reference in [format!("team/{space}#T-1"), address] {
        let shown = server.run(&["task", "show", &reference, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["title"], "Team task");
    }

    assert_eq!(current(&server).await, personal);
}

#[tokio::test]
async fn short_link_of_another_namespace_is_decided_there() {
    let (server, personal, space) = two_namespaces_with_task().await;
    let agent = server.agent("Asker").await;
    let question = ask_question_request(&server, &space, &agent).await;
    use_space(&server, &personal).await;
    let link = question["short_link"].as_str().unwrap();

    let answered = server
        .run(&["request", "answer", link, "Stable", "--json"])
        .await;

    assert_success(&answered);
    assert_eq!(body(&answered)["status"], "resolved");
    assert_eq!(current(&server).await, personal);
}

#[tokio::test]
async fn short_link_opens_after_server_ended_current_sign_in() {
    let (server, personal, space) = two_namespaces_with_task().await;
    let agent = server.agent("Asker").await;
    let question = ask_question_request(&server, &space, &agent).await;
    use_space(&server, &personal).await;
    end_sign_in(&server, &personal).await;
    let link = question["short_link"].as_str().unwrap();

    let opened = server.run(&["open", link, "--json"]).await;

    assert_success(&opened);
    assert_eq!(
        refusal(&server, 2, "cli.usage").await,
        how_to_choose("team")
    );
}

#[tokio::test]
async fn agent_names_its_org_by_new_slug_old_slug_or_id() {
    let (mut server, personal, space) = two_namespaces_with_task().await;
    let tokens = server.agent("Harbor").await;
    let agent = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(&server, Some(&tokens), (Some(&agent), Some(&space)), "a").await;
    let id = server.team_id().await;
    use_space(&server, &personal).await;
    server.rename_org("acme").await;

    for name in ["acme", "team", &id] {
        let reference = format!("{name}/{space}#T-1");
        let shown = run_shell(&server, &env, &["task", "show", &reference, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["title"], "Team task");
    }

    let reference = format!("acme/{space}#T-1");
    for command in [
        &["task", "show", &reference],
        &["namespace", "show", "acme"],
    ] {
        let arguments = [&command[..], &["--namespace", &personal, "--json"]].concat();
        let refused = run_shell(&server, &env, &arguments).await;
        assert_json_error(&refused, 2, "cli.usage");
    }
}

#[tokio::test]
async fn credentials_of_an_earlier_build_ask_for_one_sign_in() {
    let server = Server::signed_in().await;
    let path = server.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let current = saved.as_object_mut().unwrap().remove("current").unwrap();
    saved["current_server"] = current["server"].clone();
    fs::write(&path, saved.to_string()).unwrap();
    refusal(&server, 3, "cli.login_required").await;

    server.login().await;

    assert_success(&server.run(&["space", "list"]).await);
}

/// Signed in to the personal namespace, then to the org, which is current.
async fn two_namespaces() -> (Server, String) {
    let release = json!({"comments": true, "personal_spaces": true, "short_links": true});
    let server = Server::configured(json!({"release": release})).await;
    let personal = server.username.clone();
    server.login_in(&personal).await;
    server.login_in("team").await;
    (server, personal)
}

/// As `two_namespaces`, with a second person's namespace signed in between.
async fn three_namespaces() -> (Server, String) {
    let server = Server::start().await;
    let personal = server.username.clone();
    server.login_in(&personal).await;
    let login = server.device_signing_in().await;
    server
        .decide_device_in(&login.code, "confirm", SECOND_USERNAME, SECOND_USERNAME)
        .await;
    assert_success(&login.finish().await);
    server.login_in("team").await;
    (server, personal)
}

/// Both namespaces have a space `plans` holding `T-1`.
async fn two_namespaces_with_task() -> (Server, String, String) {
    let (server, personal) = two_namespaces().await;
    let space = create(&server, "Plans").await;
    let agent = server.agent("Planner").await;
    create_task(&server, &space, &agent, "Team task").await;
    let arguments = ["space", "create", "Plans", "--namespace", &personal];
    assert_success(&server.run(&arguments).await);
    let personal_agent = server
        .agent_in("Personal planner", &personal, &personal)
        .await;
    server
        .json(
            Method::POST,
            &api(&format!("/namespaces/{personal}/spaces/{space}/tasks")),
            json!({"title": "Personal task"}),
            personal_agent["access_token"].as_str(),
        )
        .await;
    (server, personal, space)
}

async fn use_space(server: &Server, namespace: &str) {
    let space = format!("{namespace}/plans");
    assert_success(&server.run(&["space", "use", &space]).await);
}

/// The slug of the namespace commands that name none act in.
async fn current(server: &Server) -> String {
    let status = server.run(&["status", "--json"]).await;
    assert_success(&status);
    let slug = &body(&status)["sign_in"]["namespace"]["slug"];
    slug.as_str().unwrap().to_owned()
}

/// Ends the saved sign-in of `namespace` on the server, as another device would.
async fn end_sign_in(server: &Server, namespace: &str) {
    let path = server.home().join(CREDENTIALS_FILE);
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let entries = saved["sign_ins"].as_array().unwrap();
    let entry = entries.iter().find(|entry| entry["namespace"] == namespace);
    let token = entry.unwrap()["access_token"].as_str();
    server
        .json(Method::DELETE, &api("/sign-in"), Value::Null, token)
        .await;
}

/// The sentence a command that names no namespace is refused with.
async fn refusal(server: &Server, exit: i32, code: &str) -> String {
    let refused = server.run(&["space", "list", "--json"]).await;
    let error = assert_json_error(&refused, exit, code);
    error["detail"].as_str().unwrap().to_owned()
}
