use std::net::SocketAddr;

use anyhow::Result;
use lorebay_server::Server;
use lorebay_testkit::assert_isolation_problem as problem;
use reqwest::{Client, Response, StatusCode};
use serde_json::json;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::bot_checks::get;
use crate::helpers::Fixture;
use crate::listeners::{configure, serve};

const ATTEMPTS: &str = "/v1/me/sign-in-attempts";

#[tokio::test]
async fn sign_in_attempt_returns_not_implemented_while_surface_is_off() -> Result<()> {
    let client = Client::builder().no_proxy().build()?;
    let server = Served::start("sign_in").await;
    let refused = client
        .post(format!("http://{}{ATTEMPTS}", server.internal))
        .header("Idempotency-Key", "invalid")
        .body("{")
        .send()
        .await?;
    assert_unreleased(refused).await?;
    server.stop().await;

    let server = Served::start("social_sign_in").await;
    let refused = client
        .post(format!("http://{}/v1/me/sessions", server.internal))
        .json(&json!({"method":"hosted", "provider":null}))
        .send()
        .await?;
    assert_unreleased(refused).await?;
    let hidden = client
        .post(format!("http://{}/api{ATTEMPTS}", server.public))
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"login":"nobody"}))
        .send()
        .await?;
    problem(hidden, StatusCode::NOT_FOUND, "not_found.generic").await?;
    let internal = get(&client, server.internal, "/openapi.json").await?;
    assert!(internal["paths"][ATTEMPTS]["post"].is_object());
    let create = &internal["components"]["schemas"]["CreateSessionRequest"];
    assert!(create.to_string().contains("\"provider\""), "{create}");
    let public = get(&client, server.public, "/api/v1/openapi.json").await?;
    assert!(public["paths"].get(ATTEMPTS).is_none());
    assert!(public["paths"]["/v1/me/sessions"]["post"].is_null());
    server.stop().await;
    Ok(())
}

async fn assert_unreleased(response: Response) -> Result<()> {
    let body = problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await?;
    assert!(body.get("exit_code").is_none(), "{body}");
    Ok(())
}

struct Served {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    public: SocketAddr,
    internal: SocketAddr,
}

impl Served {
    async fn start(unreleased: &str) -> Self {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.release.insert(unreleased.into(), false);
        let (serving, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
        Self {
            fixture,
            serving,
            public: public.unwrap(),
            internal,
        }
    }

    async fn stop(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}
