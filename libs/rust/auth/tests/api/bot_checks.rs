use std::collections::BTreeMap;
use std::fs::{File, read_to_string, write};
use std::net::IpAddr;
use std::sync::Arc;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::{
    BotCheck, BotCheckCapabilities, BotCheckConfig, BotCheckProvider, default_bot_check,
};
use lorebay_config::{SectionSources, load_sections};
use lorebay_types::{Clock, Secret};
use serde_json::json;
use tracing::subscriber::with_default;
use url::form_urlencoded;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::helpers::{AuthHarness, auth_json, past_org_id, with_database};

#[tokio::test]
async fn bot_providers_accept_only_successful_verification() {
    let remote = "192.0.2.31".parse().unwrap();
    for (provider, name) in [
        (BotCheckProvider::Turnstile, "turnstile"),
        (BotCheckProvider::Hcaptcha, "hcaptcha"),
    ] {
        let server = MockServer::start().await;
        let config = BotCheckConfig::builder()
            .provider(provider)
            .site_key(Some("widget-key".into()))
            .secret_key(Some(Secret::from("verify-key".to_owned())))
            .verify_url(Some(format!("{}/siteverify", server.uri())))
            .build();
        let check = default_bot_check(&config);
        assert_eq!(check.capabilities().provider.as_deref(), Some(name));
        assert_eq!(check.site_key(), Some("widget-key"));
        let redirect = format!("{}/verify-again", server.uri());
        for (status, body, accepted) in [
            (200, json!({"success":true}), true),
            (200, json!({"success":false}), false),
            (200, json!([true]), false),
            (503, json!({"success":true}), false),
            (302, json!({"success":true}), false),
        ] {
            let mut reply = ResponseTemplate::new(status).set_body_json(body);
            if status == 302 {
                reply = reply.insert_header("Location", redirect.as_str());
            }
            Mock::given(method("POST"))
                .and(path("/siteverify"))
                .respond_with(reply)
                .expect(1)
                .mount(&server)
                .await;
            assert_eq!(
                check.verify("challenge+token", Some(remote)).await.unwrap(),
                accepted
            );
            let requests = server.received_requests().await.unwrap();
            assert_eq!(
                requests.len(),
                1,
                "verification keeps the form at the configured destination"
            );
            let form: BTreeMap<_, _> = form_urlencoded::parse(&requests[0].body).collect();
            for (field, value) in [
                ("secret", "verify-key"),
                ("response", "challenge+token"),
                ("remoteip", "192.0.2.31"),
            ] {
                assert_eq!(form.get(field).map(AsRef::as_ref), Some(value));
            }
            assert_eq!(
                form.get("sitekey").map(AsRef::as_ref),
                (provider == BotCheckProvider::Hcaptcha).then_some("widget-key")
            );
            server.verify().await;
            server.reset().await;
        }
    }
}

#[test]
fn bot_config_disables_checks_when_settings_are_invalid() {
    let directory = tempfile::tempdir().unwrap();
    let config_file = directory.path().join("config.json");
    let log_file = directory.path().join("startup.log");
    for (settings, keys) in [
        (json!({"provider":"invalid"}), &["provider"][..]),
        (json!({"provider":"hcaptcha"}), &["site_key", "secret_key"]),
        (
            json!({"provider":"turnstile","site_key":false,"secret_key":" ","verify_url":"relative"}),
            &["site_key", "secret_key", "verify_url"],
        ),
        (
            json!({"provider":"turnstile","site_key":"widget-key","secret_key":"verify-key","verify_url":"relative"}),
            &["verify_url"],
        ),
    ] {
        write(&config_file, settings.to_string()).unwrap();
        let config: BotCheckConfig = load_sections(
            &SectionSources::builder()
                .env_prefix("LOREBAY")
                .json_file(Some(config_file.clone()))
                .build(),
        )
        .unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(File::create(&log_file).unwrap())
            .finish();
        let fallback = with_default(subscriber, || default_bot_check(&config));
        assert!(fallback.capabilities().provider.is_none());
        let log = read_to_string(&log_file).unwrap();
        for key in keys {
            assert_eq!(
                log.matches(&format!("key=bot_check.{key}")).count(),
                1,
                "operators get one diagnostic per bad setting"
            );
        }
        assert!(
            !log.contains("verify-key"),
            "startup diagnostics keep credentials private"
        );
    }
    assert!(
        default_bot_check(&BotCheckConfig::default())
            .capabilities()
            .provider
            .is_none()
    );
}

struct TestVerifier;

impl BotCheck for TestVerifier {
    fn capabilities(&self) -> BotCheckCapabilities {
        BotCheckCapabilities::builder()
            .provider(Some("test".into()))
            .site_key(self.site_key().map(str::to_owned))
            .build()
    }

    fn site_key(&self) -> Option<&str> {
        Some("widget-key")
    }

    fn verify<'a>(&'a self, token: &'a str, _: Option<IpAddr>) -> BoxFuture<'a, Result<bool>> {
        Box::pin(ready(Ok(token == "accepted")))
    }
}

#[tokio::test]
async fn password_sign_in_checks_challenge_before_lockout() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, mut parts) = harness.apply_org(org, "team", &["alice"]).await?;
        let path = (Method::POST, "/me/sessions");
        let password = json!({"method":"password","login":"alice","password":"test-password"});
        for token in [json!("accepted"), json!(null)] {
            let mut input = password.clone();
            input["bot_check"] = token;
            input["z_extra"] = json!(true);
            let refusal = auth_json(
                &auth,
                path.clone(),
                input,
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refusal["code"], "validation.failed");
            assert_eq!(refusal["errors"][0]["field"], "bot_check");
        }

        parts.insert::<Arc<dyn BotCheck>>(Arc::new(TestVerifier));
        let auth = lorebay_auth::state(&parts)?;
        harness.clock.set(harness.clock.now());
        let sign_in = |body, status| auth_json(&auth, path.clone(), body, None, status);
        let mut valid = password;
        valid["bot_check"] = json!("accepted");
        let mut wrong = valid.clone();
        wrong["password"] = json!("incorrect");
        for _ in 0..5 {
            let refusal = sign_in(wrong.clone(), StatusCode::UNAUTHORIZED).await?;
            assert_eq!(refusal["code"], "sign_in.failed");
        }
        let locked = sign_in(valid.clone(), StatusCode::TOO_MANY_REQUESTS).await?;
        assert_eq!(locked["code"], "sign_in.locked");
        valid["bot_check"] = json!("refused");
        let refusal = sign_in(valid, StatusCode::UNPROCESSABLE_ENTITY).await?;
        assert_eq!(refusal["code"], "bot_check.failed");
        Ok(())
    })
    .await
}
