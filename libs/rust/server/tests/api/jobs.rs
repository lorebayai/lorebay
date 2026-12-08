use std::time::Duration;

use lorebay_config::SectionsError;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::{Server, ServerConfig, Timers};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::json;
use tokio::time::{sleep, timeout};

use crate::helpers::Fixture;
use crate::listeners::{configuration_sources, configure, request, serve};

#[tokio::test]
async fn core_timers_set_from_config() {
    let mut fixture = Fixture::new().await;
    let mut sources = configuration_sources(&fixture, json!({}));
    let config = ServerConfig::load(&sources).unwrap();
    assert_eq!(
        values(&config.timers),
        [
            1800, 14400, 1800, 14400, 86400, 86400, 3888000, 7776000, 604800
        ]
    );
    for (name, value) in [
        ("CLAIM_LEASE", "1s"),
        ("QUIET", "2m"),
        ("QUIET_EARLY", "3h"),
        ("REQUEST_REMINDER", "4d"),
        ("LAPSE", "5s"),
        ("DIGEST", "6m"),
        ("SIGN_IN_UNUSED", "7h"),
        ("SIGN_IN_DISCONNECT", "8d"),
        ("OAUTH_CLIENT_UNUSED", "1s"),
    ] {
        sources
            .environment
            .insert(format!("LOREBAY__TIMERS__{name}"), value.into());
    }
    let config = ServerConfig::load(&sources).unwrap();
    assert_eq!(
        values(&config.timers),
        [1, 120, 10800, 345600, 5, 360, 25200, 691200, 1]
    );
    for value in ["30", "5w", "0s", "3651d", "1.5h"] {
        let bad = configuration_sources(&fixture, json!({"timers":{"claim_lease":value}}));
        let error = ServerConfig::load(&bad).unwrap_err();
        assert!(matches!(error, SectionsError::Invalid { key, .. } if key == "timers.claim_lease"));
    }
    for value in [Duration::ZERO, Duration::from_secs(315_360_001)] {
        let mut bad = fixture.config.clone();
        bad.timers.claim_lease = value;
        let error = Server::builder(bad).build().await.unwrap_err();
        assert!(
            matches!(error.downcast_ref::<SectionsError>(), Some(SectionsError::Invalid { key, .. }) if key == "timers.claim_lease")
        );
    }
    timer_reaches_cleanup(&mut fixture).await;
    fixture.close().await;
}

fn values(timers: &Timers) -> [u64; 9] {
    [
        timers.claim_lease,
        timers.quiet,
        timers.quiet_early,
        timers.request_reminder,
        timers.lapse,
        timers.digest,
        timers.sign_in_unused,
        timers.sign_in_disconnect,
        timers.oauth_client_unused,
    ]
    .map(|duration| duration.as_secs())
}

async fn timer_reaches_cleanup(fixture: &mut Fixture) {
    configure(&mut fixture.config);
    let mut sources = configuration_sources(
        fixture,
        json!({
            "listen_address":fixture.config.listen_address,
            "internal_listen_address":fixture.config.internal_listen_address,
            "render_listen_address":fixture.config.render_listen_address,
            "credential_cleanup_interval_seconds":1,
        }),
    );
    sources
        .environment
        .insert("LOREBAY__TIMERS__OAUTH_CLIENT_UNUSED".into(), "1s".into());
    let config = ServerConfig::load(&sources).unwrap();
    let (serving, (public, _, _)) = serve(Server::builder(config.clone())).await;
    let response = request(public.unwrap(), "POST", "/api/oauth/register",
        r#"{"client_name":"timer-client","redirect_uris":["http://127.0.0.1:8123/callback"],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#).await;
    assert!(response.starts_with("HTTP/1.1 201 Created"), "{response}");
    let body: serde_json::Value =
        serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert!(!body["client_id"].as_str().unwrap().is_empty());
    assert_eq!(body["client_name"], "timer-client");
    let database =
        Database::connect(&DatabaseOptions::from_url(config.database_url.unwrap()).unwrap())
            .await
            .unwrap();
    let query = Query::select()
        .column(Alias::new("client_id"))
        .from(Alias::new("oauth_client"))
        .and_where(Expr::col(Alias::new("client_name")).eq("timer-client"))
        .to_owned();
    assert!(
        database
            .connection()
            .query_one(&query)
            .await
            .unwrap()
            .is_some()
    );
    timeout(Duration::from_secs(10), async {
        loop {
            let row = database.connection().query_one(&query).await.unwrap();
            if row.is_none() {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("configured unused-client timer must reach cleanup");
    database.connection().clone().close().await.unwrap();
    serving.abort();
    let _ = serving.await;
}
