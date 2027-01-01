use serde_json::Value;

use crate::helpers::{Fixture, browser_session, json_call, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

#[tokio::test]
async fn get_returned_failed_without_space_refuses_agent_filter() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;

    let unsupported = json_call(
        internal,
        (
            "GET",
            "/v1/namespaces/team/figures/returned-failed?agent=alpha",
        ),
        &alice,
        Value::Null,
        501,
    )
    .await;
    assert_eq!(unsupported["code"], "server.feature_unsupported");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}
