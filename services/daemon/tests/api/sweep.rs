use anyhow::Result;
use lorebay_testkit::{NamespaceMode, TestConfig};
use reqwest::{Method, StatusCode};

use crate::helpers::server::start;

#[tokio::test]
async fn read_namespace_refuses_another_accounts_personal_space() -> Result<()> {
    let server = start(TestConfig::from_environment(NamespaceMode::OrgAndPersonal)).await?;
    let alice = server.host.make_person("alice", Some("owner")).await?;
    let bob = server.host.make_person("bob", Some("contributor")).await?;
    let path = format!("/v1/namespaces/{}", alice.personal.slug);
    let own = server
        .request(Method::GET, &path, Some(&alice.browser))
        .send()
        .await?;
    assert_eq!(own.status(), StatusCode::OK);
    let other = server
        .request(Method::GET, &path, Some(&bob.browser))
        .send()
        .await?;
    lorebay_testkit::assert_isolation_problem(other, StatusCode::NOT_FOUND, "not_found.generic")
        .await?;
    server.finish().await
}
