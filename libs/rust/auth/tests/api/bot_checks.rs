use std::collections::BTreeMap;
use std::fs::{File, read_to_string, write};

use lorebay_auth::{BotCheckConfig, BotCheckProvider, default_bot_check};
use lorebay_config::{SectionSources, load_sections};
use lorebay_types::Secret;
use serde_json::json;
use tracing::subscriber::with_default;
use url::form_urlencoded;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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
        for (status, success) in [(200, true), (200, false), (503, true), (302, true)] {
            let reply = ResponseTemplate::new(status).set_body_json(json!({"success": success}));
            let reply = if status == 302 {
                reply.insert_header("Location", redirect.as_str())
            } else {
                reply
            };
            Mock::given(method("POST"))
                .and(path("/siteverify"))
                .respond_with(reply)
                .expect(1)
                .mount(&server)
                .await;
            assert_eq!(
                check.verify("challenge+token", Some(remote)).await.unwrap(),
                status == 200 && success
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
    for (settings, key) in [
        (json!({"provider":"invalid"}), "provider"),
        (json!({"provider":"hcaptcha"}), "site_key"),
        (
            json!({"provider":"turnstile","site_key":"widget-key"}),
            "secret_key",
        ),
        (
            json!({"provider":"turnstile","site_key":"widget-key","secret_key":"verify-key","verify_url":"relative"}),
            "verify_url",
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
        assert!(
            log.contains(&format!("key=bot_check.{key}")),
            "operators can identify the bad setting"
        );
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
