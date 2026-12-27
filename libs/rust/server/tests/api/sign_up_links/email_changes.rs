use url::Position;

use super::*;

const NEW_EMAIL: &str = "alice-new@example.com";

impl SignUpServer {
    fn public_request(&self, path: &str) -> RequestBuilder {
        let base = &self.auth.bases.api;
        let authority = &base[Position::BeforeHost..Position::AfterPort];
        self.client
            .post(format!(
                "http://{}{}{path}",
                self.addresses.0.unwrap(),
                base.path().trim_end_matches('/')
            ))
            .header("Host", authority)
    }

    fn change_email(&self, session: &Value, email: &str, key: Uuid) -> RequestBuilder {
        self.request(Method::PATCH, "/v1/me/profile")
            .bearer_auth(session["access_token"].as_str().unwrap())
            .header("Idempotency-Key", key.to_string())
            .json(&json!({"email":email}))
    }

    fn confirm_email(&self, code: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/me/email-changes/confirm")
            .json(&json!({"code":code}))
    }

    async fn profile(&self, session: &Value) -> Value {
        answer(
            self.request(Method::GET, "/v1/me/profile")
                .bearer_auth(session["access_token"].as_str().unwrap()),
            StatusCode::OK,
        )
        .await
    }

    async fn email_change_code(&self, count: usize) -> String {
        let mail = self.mail(count).await;
        assert_eq!(mail.domain, "sec.example.com");
        assert_eq!(
            mail.subject.as_deref(),
            Some("Confirm your new email for Lorebay")
        );
        assert_eq!(mail.to.as_deref(), Some(NEW_EMAIL));
        let url = mail
            .text
            .as_deref()
            .unwrap()
            .split_whitespace()
            .filter_map(|word| Url::parse(word).ok())
            .find(|url| url.query_pairs().any(|(key, _)| key == "code"))
            .unwrap();
        assert!(
            url.query_pairs()
                .any(|(key, value)| key == "kind" && value == "email_change")
        );
        url.query_pairs()
            .find(|(key, _)| key == "code")
            .unwrap()
            .1
            .into_owned()
    }
}

#[tokio::test]
async fn email_change_completes_from_the_new_address_link() {
    let server = SignUpServer::start(|config| config.sign_in.fresh_for = Some("15m".into())).await;
    let session = server.administrator().await;
    let discovery = answer(server.request(Method::GET, "/v1/discovery"), StatusCode::OK).await;
    assert_eq!(
        discovery["capabilities"]["flow_modes"]["email_change"],
        "run"
    );
    let key = Uuid::now_v7();
    let changed = answer(
        server.change_email(&session, NEW_EMAIL, key),
        StatusCode::OK,
    )
    .await;
    assert_eq!(changed["email_change"]["links_sent"], json!([NEW_EMAIL]));
    let confirmation = server.email_change_code(1).await;
    assert_eq!(server.profile(&session).await["email"], EMAIL);
    answer(
        server.change_email(&session, NEW_EMAIL, key),
        StatusCode::OK,
    )
    .await;
    assert_eq!(server.mail.messages().len(), 1);
    answer_no_store(server.confirm_email(&confirmation), StatusCode::OK).await;
    assert_eq!(server.profile(&session).await["email"], NEW_EMAIL);
    assert!(server.profile(&session).await["email_change"].is_null());
    server
        .password(NEW_EMAIL, PASSWORD, StatusCode::CREATED)
        .await;
    server
        .password(EMAIL, PASSWORD, StatusCode::UNAUTHORIZED)
        .await;
    missing(server.confirm_email(&confirmation)).await;
    assert_eq!(server.mail(2).await.to.as_deref(), Some(EMAIL));
    server.close().await;
}

#[tokio::test]
async fn newer_email_change_ends_the_earlier_link() {
    let server = SignUpServer::start(|config| {
        config.sign_in.fresh_for = Some("15m".into());
        config.sign_in.advanced.links.emails_per_address_per_day = Some(2);
        config.sign_in.advanced.links.tries_per_hour = Some(3);
    })
    .await;
    let session = server.administrator().await;
    answer(
        server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
        StatusCode::OK,
    )
    .await;
    let first = server.email_change_code(1).await;
    answer(
        server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
        StatusCode::OK,
    )
    .await;
    let second = server.email_change_code(2).await;
    let suppressed = answer(
        server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
        StatusCode::OK,
    )
    .await;
    assert!(suppressed["email_change"].get("links_sent").is_none());
    let limited = server
        .change_email(&session, NEW_EMAIL, Uuid::now_v7())
        .send()
        .await
        .unwrap();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key("retry-after"));
    assert_eq!(
        limited.json::<Value>().await.unwrap()["code"],
        "sign_in.locked"
    );
    assert_eq!(server.mail.messages().len(), 2);
    missing(server.confirm_email(&first)).await;
    answer(server.confirm_email(&second), StatusCode::OK).await;
    server.close().await;
}

#[tokio::test]
async fn email_change_to_an_address_in_use_is_refused() {
    let server = SignUpServer::start(|config| {
        config.sign_in.fresh_for = Some("15m".into());
        config.sign_in.advanced.links.tries_per_hour = Some(2);
        config.identity.sign_up = SignUpMode::Open;
    })
    .await;
    let session = server.administrator().await;
    answer(
        server.signup(NEW_EMAIL, "another-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let confirmation = code(&server.mail(1).await);
    answer(server.confirm(&confirmation), StatusCode::CREATED).await;
    for _ in 0..2 {
        assert_eq!(
            answer(
                server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
                StatusCode::CONFLICT
            )
            .await["code"],
            "profile.email_unavailable"
        );
    }
    let limited = server
        .change_email(&session, NEW_EMAIL, Uuid::now_v7())
        .send()
        .await
        .unwrap();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key("retry-after"));
    assert_eq!(
        limited.json::<Value>().await.unwrap()["code"],
        "sign_in.locked"
    );
    let profile = server.profile(&session).await;
    assert_eq!(profile["email"], EMAIL);
    assert!(profile["email_change"].is_null());
    assert_eq!(server.mail.messages().len(), 1);
    server.close().await;
}

#[tokio::test]
async fn recovery_ends_a_waiting_email_change() {
    let server = SignUpServer::start(|config| config.sign_in.fresh_for = Some("15m".into())).await;
    let session = server.administrator().await;
    answer(
        server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
        StatusCode::OK,
    )
    .await;
    let confirmation = server.email_change_code(1).await;
    answer(
        server
            .request(Method::POST, "/v1/me/recovery-links")
            .json(&json!({"email":EMAIL})),
        StatusCode::OK,
    )
    .await;
    let mail = server.mail(2).await;
    let url = mail
        .text
        .as_deref()
        .unwrap()
        .split_whitespace()
        .filter_map(|word| Url::parse(word).ok())
        .find(|url| url.query_pairs().any(|(key, _)| key == "code"))
        .unwrap();
    let recovery = url
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned();
    let recovered = answer(
        server
            .request(Method::POST, "/v1/me/sessions")
            .json(&json!({"method":"recovery", "code":recovery})),
        StatusCode::CREATED,
    )
    .await;
    answer(server.request(Method::PATCH, "/v1/me/password")
        .bearer_auth(recovered["access_token"].as_str().unwrap()).header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"password":"the replacement password", "recovery_reference":recovered["recovery_reference"]})), StatusCode::OK).await;
    missing(server.confirm_email(&confirmation)).await;
    let profile = server.profile(&recovered).await;
    assert_eq!(profile["email"], EMAIL);
    assert!(profile["email_change"].is_null());
    server.close().await;
}

#[tokio::test]
async fn confirmed_email_change_takes_an_address_from_an_unconfirmed_sign_up() {
    let server = SignUpServer::start(|config| {
        config.sign_in.fresh_for = Some("15m".into());
        config.identity.sign_up = SignUpMode::Open;
    })
    .await;
    let session = server.administrator().await;
    answer(
        server.signup(NEW_EMAIL, "waiting-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let waiting = code(&server.mail(1).await);
    answer(
        server.change_email(&session, NEW_EMAIL, Uuid::now_v7()),
        StatusCode::OK,
    )
    .await;
    let confirmation = server.email_change_code(2).await;
    answer(server.confirm_email(&confirmation), StatusCode::OK).await;
    missing(server.confirm(&waiting)).await;
    server
        .password(NEW_EMAIL, PASSWORD, StatusCode::CREATED)
        .await;
    server
        .password("waiting-person", PASSWORD, StatusCode::UNAUTHORIZED)
        .await;
    answer(
        server.signup("other@example.com", "waiting-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    server.close().await;
}

#[tokio::test]
async fn email_change_asks_for_a_fresh_sign_in() {
    let server = SignUpServer::start(|_| {}).await;
    let session = server.administrator().await;
    let key = Uuid::now_v7();
    assert_eq!(
        answer(
            server
                .request(Method::PATCH, "/v1/me/profile")
                .bearer_auth(session["access_token"].as_str().unwrap())
                .json(&json!({"email":NEW_EMAIL})),
            StatusCode::UNPROCESSABLE_ENTITY
        )
        .await["code"],
        "validation.failed"
    );
    let stale = answer(
        server.change_email(&session, NEW_EMAIL, key),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(stale["code"], "session.fresh_sign_in_required");
    assert!(server.profile(&session).await["email_change"].is_null());
    assert!(server.mail.messages().is_empty());
    let renewed = answer(server.request(Method::POST, "/v1/me/sessions")
        .json(&json!({"method":"password", "login":EMAIL, "password":PASSWORD, "fresh_challenge":stale["challenge"]})), StatusCode::CREATED).await;
    answer(
        server.change_email(&renewed, NEW_EMAIL, key),
        StatusCode::OK,
    )
    .await;
    server.email_change_code(1).await;
    server.close().await;
}

#[tokio::test]
async fn email_change_from_the_cli_is_refused() {
    let server = SignUpServer::start(|config| config.sign_in.fresh_for = Some("15m".into())).await;
    let session = server.administrator().await;
    let codes = answer(
        server
            .public_request("/oauth/device")
            .form(&[("client_id", "lorebay-cli")]),
        StatusCode::OK,
    )
    .await;
    answer(
        server
            .request(
                Method::POST,
                &format!(
                    "/v1/me/device-requests/{}",
                    codes["user_code"].as_str().unwrap()
                ),
            )
            .bearer_auth(session["access_token"].as_str().unwrap())
            .json(&json!({"decision":"confirm", "namespace":"team"})),
        StatusCode::OK,
    )
    .await;
    let cli = answer(
        server.public_request("/oauth/token").form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", "lorebay-cli"),
            ("device_code", codes["device_code"].as_str().unwrap()),
        ]),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        answer(
            server.change_email(&cli, NEW_EMAIL, Uuid::now_v7()),
            StatusCode::FORBIDDEN
        )
        .await["code"],
        "caller.browser_only"
    );
    assert!(server.profile(&session).await["email_change"].is_null());
    assert!(server.mail.messages().is_empty());
    server.close().await;
}

#[tokio::test]
async fn email_change_needs_an_email_notifier() {
    let server = SignUpServer::start(|config| config.notifier = Default::default()).await;
    let discovery = answer(server.request(Method::GET, "/v1/discovery"), StatusCode::OK).await;
    assert!(discovery["capabilities"]["flow_modes"]["email_change"].is_null());
    assert_eq!(
        answer(server.confirm_email("unknown"), StatusCode::NOT_IMPLEMENTED).await["code"],
        "server.feature_unsupported"
    );
    server.close().await;
}
