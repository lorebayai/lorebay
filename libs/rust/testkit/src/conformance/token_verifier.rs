/// Expands local or OIDC TokenVerifier contracts with the seeded fixture of `conformance_account_store!`.
///
/// Both profiles need `new_signing_key` for invalid-signature checks, including the local profile.
/// The OIDC profile additionally uses the hosted-only primitives. Shared scenarios verify tokens
/// through `state().token_verifier` and use `dispatch` to record sessions and read profiles. OIDC
/// scenarios control JWKS through FakeIssuer and advance Tokio time; the driver clock stays separate.
#[macro_export]
macro_rules! conformance_token_verifier {
    ($make:ident, $driver:ident) => {
        mod token_verifier_conformance {
            use super::{$make, $driver};
            use ::anyhow::{Context as _, Result};
            use ::axum::http::{Method, StatusCode};
            use ::lorebay_auth::SessionsEnd;
            use ::lorebay_types::SESSION_ENDED_CODE;
            use ::lorebay_types::Secret;
            use ::serde_json::{Value, json};
            use ::uuid::Uuid;
            use identity_support::{Scenario, TOKEN_LIFETIME_SECONDS};

            const HOSTED: bool = false;
            const SECOND_DEVICE: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI";
            $crate::__identity_scenario_support!(
                $driver,
                false,
                __identity_token_support
            );
            $crate::__token_shared_scenarios!(
                $make,
                $driver,
                false
            );
        }
    };
    ($make:ident, $driver:ident, oidc) => {
        mod token_verifier_conformance {
            use super::{$make, $driver};
            use ::anyhow::{Context as _, Result};
            use ::axum::http::{Method, StatusCode};
            use ::lorebay_auth::SessionsEnd;
            use ::lorebay_types::SESSION_ENDED_CODE;
            use ::lorebay_types::Secret;
            use ::serde_json::{Value, json};
            use ::std::time::Duration;
            use ::tokio::time::{Instant, advance, pause, resume};
            use ::uuid::Uuid;
            use identity_support::{Scenario, TOKEN_LIFETIME_SECONDS};

            const HOSTED: bool = true;
            const SECOND_DEVICE: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI";
            const JWKS_CACHE_TTL: Duration = Duration::from_secs(600);
            const REFETCH_COOLDOWN_WAIT: Duration = Duration::from_secs(31);
            const RETENTION_MARGIN: Duration = Duration::from_secs(5);
            const EXPIRY_MARGIN: Duration = Duration::from_secs(1);
            $crate::__identity_scenario_support!(
                $driver,
                true,
                __identity_token_support
            );
            $crate::__token_shared_scenarios!(
                $make,
                $driver,
                true
            );

            #[::tokio::test]
            async fn verify_refreshes_rotated_issuer_keys() -> Result<()> {
                $make(async |port: &$driver| {
                    let driver = &Scenario { port };
                    let claims = driver.claims("alice", "password").await?;
                    let hosted = driver.issuer()?;
                    let prior = driver.sign_outside(&claims)?;
                    let before_record = Instant::now();
                    driver.record(&prior, driver.device()).await?;
                    let after_record = Instant::now();
                    let before = hosted.requests();
                    let new = driver.new_signing_key("rotated")?;
                    hosted.publish(&[&new]);
                    let rotated = new.sign(&claims)?;
                    assert!(driver.verify(&rotated).await?.is_some());
                    assert_eq!(hosted.requests(), before + 1);
                    assert!(driver.verify(&prior).await?.is_some(), "a previously accepted token stays valid after its key leaves JWKS");
                    let retention = Duration::from_secs(driver.state().config.access_token_lifetime_seconds)
                        .saturating_add(JWKS_CACHE_TTL);
                    let before_expiry = before_record + retention - RETENTION_MARGIN;
                    pause();
                    advance(before_expiry.saturating_duration_since(Instant::now())).await;
                    resume();
                    assert!(driver.verify(&prior).await?.is_some());
                    pause();
                    let after_expiry = after_record + retention + EXPIRY_MARGIN;
                    advance(after_expiry.saturating_duration_since(Instant::now())).await;
                    resume();
                    assert!(
                        driver.verify(&prior).await?.is_none(),
                        "withdrawn key expires from its last publication, even after other keys are refetched"
                    );
                    assert!(driver.verify(&rotated).await?.is_some());
                    check_cache_lifecycle(driver, &claims, &rotated).await?;
                    Ok(())
                }).await
            }

            async fn check_cache_lifecycle(
                driver: &Scenario<'_>,
                claims: &Value,
                token: &Secret<String>,
            ) -> Result<()> {
                let hosted = driver.issuer()?;
                pause();
                advance(REFETCH_COOLDOWN_WAIT).await;
                resume();
                let unknown = driver.new_signing_key("unknown")?.sign(claims)?;
                let before = hosted.requests();
                driver.take_records();
                driver.take_events();
                assert!(driver.verify(&unknown).await?.is_none());
                assert_eq!(hosted.requests(), before + 1);
                assert!(driver.take_records().is_empty());
                assert!(driver.take_events().is_empty());
                pause();
                advance(JWKS_CACHE_TTL).await;
                resume();
                let before = hosted.requests();
                assert!(driver.verify(token).await?.is_some());
                assert_eq!(hosted.requests(), before + 1);
                hosted.unavailable(true);
                pause();
                advance(JWKS_CACHE_TTL).await;
                resume();
                assert!(
                    driver.verify(token).await.is_err(),
                    "fetch failure is a dependency error"
                );
                hosted.unavailable(false);
                pause();
                advance(REFETCH_COOLDOWN_WAIT).await;
                resume();
                assert!(driver.verify(token).await?.is_some());
                Ok(())
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __token_shared_scenarios {
    ($make:ident, $driver:ident, $hosted:literal) => {
        #[::tokio::test]
        async fn verify_names_recorded_account_and_session() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let verifier = &driver.state().token_verifier;
                let mut issuers = vec![
                    driver
                        .state()
                        .bases
                        .api
                        .as_str()
                        .trim_end_matches('/')
                        .to_owned(),
                ];
                if HOSTED {
                    let hosted = driver.issuer()?;
                    issuers.push(hosted.url.clone());
                    check_hosted_first_use(driver).await?;
                }
                assert_eq!(verifier.capabilities().issuers, issuers);
                let session = driver.sign_in("bob").await?;
                let verified = driver
                    .verify(&session.bearer)
                    .await?
                    .context("live token")?;
                driver.assert_verified(&verified, &session);
                if !HOSTED {
                    let claims = driver.token_claims(&session.bearer)?;
                    assert_eq!(claims["sub"], session.account.to_string());
                    assert_eq!(claims["sid"], session.summary["id"]);
                }
                let claims = driver.unrecorded_claims(&session)?;
                assert!(
                    driver
                        .verify(&driver.sign_claims(&session.bearer, &claims)?)
                        .await?
                        .is_none()
                );
                let profile = driver.profile(&session.bearer).await?;
                assert_eq!(profile["id"], session.account.to_string());
                assert_eq!(profile["username"], "bob");
                Ok(())
            })
            .await
        }

        async fn check_hosted_first_use(driver: &Scenario<'_>) -> Result<()> {
            driver
                .provider_account("first-use", "first-use@example.com")
                .await?;
            let claims = driver.claims("first-use", "password").await?;
            let bearer = driver.sign_outside(&claims)?;
            let records = driver.snapshot_records();
            assert!(driver.verify(&bearer).await?.is_none());
            assert_eq!(driver.snapshot_records().len(), records.len());
            assert!(driver.take_events().is_empty());
            let session = driver.record(&bearer, driver.device()).await?;
            let verified = driver.verify(&bearer).await?.context("recorded token")?;
            assert_ne!(claims["sub"], verified.account);
            driver.assert_verified(&verified, &session);
            let outside = driver.sign_in("alice").await?;
            let local = driver.local_sign_in("alice").await?;
            assert_eq!(local.account, outside.account);
            assert_ne!(local.summary["id"], outside.summary["id"]);
            driver.assert_verified(
                &driver
                    .verify(&local.bearer)
                    .await?
                    .context("local issuer coexists")?,
                &local,
            );
            driver.assert_verified(
                &driver
                    .verify(&outside.bearer)
                    .await?
                    .context("outside issuer coexists")?,
                &outside,
            );
            Ok(())
        }

        #[::tokio::test]
        async fn verify_refuses_invalid_or_expired_token() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                for invalid in driver.invalid_tokens(&session)? {
                    assert!(driver.verify(&invalid).await?.is_none());
                    driver.assert_verified(
                        &driver
                            .verify(&session.bearer)
                            .await?
                            .context("counterpart stays valid")?,
                        &session,
                    );
                }
                let mut claims = driver.token_claims(&session.bearer)?;
                claims["exp"] = json!(driver.now().timestamp() - 59);
                let leeway = driver.sign_claims(&session.bearer, &claims)?;
                driver.assert_verified(
                    &driver.verify(&leeway).await?.context("60 second leeway")?,
                    &session,
                );
                claims["exp"] = json!(driver.now().timestamp() - 60);
                assert!(
                    driver
                        .verify(&driver.sign_claims(&session.bearer, &claims)?)
                        .await?
                        .is_none()
                );
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn create_session_preserves_claims_and_refuses_ended_session() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                driver.assert_verified(
                    &driver
                        .verify(&session.bearer)
                        .await?
                        .context("live session")?,
                    &session,
                );
                if HOSTED {
                    check_hosted_claims(driver).await?;
                    check_hosted_refusals(driver, session.account, &session.bearer).await?;
                }
                if !HOSTED {
                    use identity_support::{CLIENT_AGENT, TEST_PASSWORD, response_json};

                    driver.assert_account_event("account.signed_in", "CreateSession", session.account,
                        json!({"first_sign_in": true, "new_browser": false, "browser": null, "system": null}));
                    assert_eq!(driver.profile(&session.bearer).await?["id"], session.account.to_string());
                    assert!(driver.take_events().is_empty());

                    let wrong = driver.password_session_request("alice", "wrong-password", SECOND_DEVICE, None).await?;
                    driver.assert_problem(wrong, StatusCode::UNAUTHORIZED, "sign_in.failed").await?;
                    assert!(driver.take_events().is_empty());
                    for (device, agent, new_device, browser, system) in [
                        (driver.device(), CLIENT_AGENT, false, Some("chrome"), Some("linux")),
                        (SECOND_DEVICE, "UnknownAgent/1.0", true, None, None),
                    ] {
                        let response = driver.password_session_request("alice", TEST_PASSWORD, device, Some(agent)).await?;
                        assert_eq!(response_json(response, StatusCode::CREATED).await?["session"]["new_device"], new_device);
                        driver.assert_account_event("account.signed_in", "CreateSession", session.account,
                            json!({"first_sign_in": false, "new_browser": new_device, "browser": browser, "system": system}));
                    }
                    driver.end(&session).await?;
                }
                let profile = driver
                    .request(
                        Method::GET,
                        "/me/profile",
                        Value::Null,
                        Some(&session.bearer),
                    )
                    .await?;
                driver
                    .assert_problem(profile, StatusCode::UNAUTHORIZED, SESSION_ENDED_CODE)
                    .await?;
                if HOSTED {
                    driver
                        .delete_for_refusal(session.account, &session.bearer)
                        .await?;
                }
                Ok(())
            })
            .await
        }

        async fn check_hosted_claims(driver: &Scenario<'_>) -> Result<()> {
            driver.take_events();
            let mut claims = driver.claims("bob", "password").await?;
            claims[driver.amr_claim()] = json!([
                {"method": "otp", "timestamp": driver.now().timestamp() - 5},
                {"method": "social", "timestamp": driver.now().timestamp() - 10},
                {"method": "social", "timestamp": driver.now().timestamp() - 30}
            ]);
            let bearer = driver.sign_outside(&claims)?;
            let (first, repeat) = ::tokio::join!(
                driver.session_request(&bearer, driver.device()),
                driver.session_request(&bearer, driver.device()),
            );
            let (first, repeat) = (first?, repeat?);
            let mut statuses = [first.status(), repeat.status()];
            statuses.sort();
            assert_eq!(statuses, [StatusCode::OK, StatusCode::CREATED]);
            let first = driver.read_session(first).await?;
            let repeat = driver.read_session(repeat).await?;
            assert_eq!(first, repeat);
            assert_eq!(first["session"]["method"], "social");
            assert_eq!(first["session"]["new_device"], true);
            assert_eq!(
                first["session"]["signed_in_at"],
                driver.time_json(driver.now().timestamp() - 30)?
            );
            let verified = driver.verify(&bearer).await?.context("recorded")?;
            assert_eq!(
                verified.qualifying_sign_in.context("qualifying sign-in")?.at.timestamp(),
                driver.now().timestamp() - 10
            );
            let account = Uuid::parse_str(&verified.account)?;
            driver.assert_account_event("account.signed_in", "CreateSession", account,
                json!({"first_sign_in": true, "new_browser": false, "browser": "chrome", "system": "linux"}));
            check_hosted_devices(driver, &bearer, account).await?;
            for amr in [
                json!(["social", "recovery"]),
                json!([{"method": "social", "timestamp": driver.now().timestamp() + 30}]),
            ] {
                let mut claims = driver.claims("bob", "password").await?;
                claims[driver.amr_claim()] = amr;
                let bearer = driver.sign_outside(&claims)?;
                driver.record(&bearer, driver.device()).await?;
                assert!(driver.verify(&bearer).await?.context("recorded")?.qualifying_sign_in.is_none());
            }
            Ok(())
        }

        async fn check_hosted_devices(
            driver: &Scenario<'_>,
            bearer: &Secret<String>,
            account: Uuid,
        ) -> Result<()> {
            let before = driver.snapshot_records().len();
            let repeated = driver
                .read_session(driver.session_request(bearer, driver.device()).await?)
                .await?;
            assert_eq!(repeated["outcome"], "done");
            assert_eq!(driver.snapshot_records().len(), before);
            assert!(driver.take_events().is_empty());
            for (device, new_device) in [(driver.device(), false), (SECOND_DEVICE, true)] {
                let mut claims = driver.claims("bob", "password").await?;
                let signed_in_at = driver.now().timestamp() - 30;
                claims["auth_time"] = json!(signed_in_at);
                let session = driver
                    .record(&driver.sign_outside(&claims)?, device)
                    .await?;
                assert_eq!(session.summary["method"], "password");
                assert_eq!(
                    session.summary["signed_in_at"],
                    driver.time_json(signed_in_at)?
                );
                assert_eq!(session.summary["new_device"], new_device);
                driver.assert_account_event("account.signed_in", "CreateSession", account,
                    json!({"first_sign_in": false, "new_browser": new_device, "browser": "chrome", "system": "linux"}));
            }
            Ok(())
        }

        async fn check_hosted_refusals(
            driver: &Scenario<'_>,
            account: Uuid,
            bearer: &Secret<String>,
        ) -> Result<()> {
            for offset in [-86401, 61] {
                let mut claims = driver.claims("alice", "password").await?;
                claims["auth_time"] = json!(driver.now().timestamp() + offset);
                driver
                    .assert_problem(
                        driver
                            .session_request(&driver.sign_outside(&claims)?, driver.device())
                            .await?,
                        StatusCode::UNAUTHORIZED,
                        SESSION_ENDED_CODE,
                    )
                    .await?;
            }
            let mut claims = driver.claims("alice", "password").await?;
            claims
                .as_object_mut()
                .context("claims object")?
                .remove(driver.amr_claim());
            driver
                .assert_problem(
                    driver
                        .session_request(&driver.sign_outside(&claims)?, driver.device())
                        .await?,
                    StatusCode::UNAUTHORIZED,
                    SESSION_ENDED_CODE,
                )
                .await?;
            let claims = driver.claims("alice", "password").await?;
            let unrecorded = driver.sign_outside(&claims)?;
            let cutoff = driver.now().timestamp();
            driver.set_seconds(cutoff + 1)?;
            driver
                .inbound()
                .delete_account_sessions(account, None, SessionsEnd::SignedOutElsewhere, driver.now())
                .await?;
            driver.assert_ended(bearer).await?;
            driver
                .assert_problem(
                    driver.session_request(&unrecorded, driver.device()).await?,
                    StatusCode::UNAUTHORIZED,
                    SESSION_ENDED_CODE,
                )
                .await?;
            driver
                .assert_problem(
                    driver.session_request(bearer, driver.device()).await?,
                    StatusCode::UNAUTHORIZED,
                    SESSION_ENDED_CODE,
                )
                .await?;
            assert!(driver.verify(&unrecorded).await?.is_none());
            check_idle_session(driver, cutoff).await?;
            driver.set_seconds(cutoff + 2)?;
            Ok(())
        }
        async fn check_idle_session(driver: &Scenario<'_>, cutoff: i64) -> Result<()> {
            let mut idle = driver.claims("bob", "password").await?;
            let idle_bearer = driver.sign_outside(&idle)?;
            driver.record(&idle_bearer, driver.device()).await?;
            driver.set_seconds(cutoff + 401 * 86400)?;
            idle["exp"] = json!(driver.now().timestamp() + TOKEN_LIFETIME_SECONDS);
            let idle_bearer = driver.sign_outside(&idle)?;
            driver.assert_ended(&idle_bearer).await?;
            driver
                .assert_problem(
                    driver
                        .session_request(&idle_bearer, driver.device())
                        .await?,
                    StatusCode::UNAUTHORIZED,
                    SESSION_ENDED_CODE,
                )
                .await?;
            Ok(())
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_token_support {
    (imports) => {
        use ::jsonwebtoken::decode_header;
        use ::lorebay_auth::{OutsideAccount, SessionsEnd, delete_account};
        use ::lorebay_core::{CallerError, Position, Refs};
        use ::lorebay_types::CALLER_ACCOUNT_DELETED_CODE;
    };
    (types) => {};
    () => {
        impl Scenario<'_> {
            pub async fn read_session(&self, response: Response) -> Result<Value> {
                let status = response.status();
                assert!(matches!(status, StatusCode::OK | StatusCode::CREATED));
                assert_eq!(response.headers()["cache-control"], "no-store");
                assert_eq!(response.headers()["pragma"], "no-cache");
                let value = response_json(response, status).await?;
                assert_eq!(value.as_object().context("session response")?.len(), 2);
                assert_eq!(value["outcome"], "done");
                assert_eq!(
                    value["session"]
                        .as_object()
                        .context("session summary")?
                        .len(),
                    4
                );
                Uuid::parse_str(value["session"]["id"].as_str().context("session UUID")?)?;
                Ok(value)
            }

            pub async fn delete_for_refusal(
                &self,
                account: Uuid,
                bearer: &Secret<String>,
            ) -> Result<()> {
                delete_account(self.state(), account).await?;
                let error = self
                    .verify(bearer)
                    .await
                    .err()
                    .context("deleted account must be a typed refusal")?;
                assert!(matches!(
                    error.downcast_ref::<CallerError>(),
                    Some(CallerError::AccountDeleted)
                ));
                self.assert_problem(
                    self.session_request(bearer, DEVICE).await?,
                    StatusCode::UNAUTHORIZED,
                    CALLER_ACCOUNT_DELETED_CODE,
                )
                .await?;
                Ok(())
            }

            pub fn invalid_tokens(&self, session: &SessionToken) -> Result<Vec<Secret<String>>> {
                let claims = self.token_claims(&session.bearer)?;
                let header = decode_header(session.bearer.expose())?;
                let bad_key =
                    self.new_signing_key(header.kid.as_deref().context("missing kid")?)?;
                let mut tokens = vec![bad_key.sign(&claims)?, Secret::from("malformed".to_owned())];
                for (claim, value) in [
                    ("exp", json!(self.now().timestamp() - 61)),
                    ("iss", json!("https://untrusted.example.com")),
                    ("aud", json!(["untrusted-audience"])),
                    ("sub", json!("not-an-account-uuid")),
                    ("sid", json!("not-a-session-uuid")),
                ] {
                    let mut changed = claims.clone();
                    changed[claim] = value;
                    if HOSTED && claim == "sid" {
                        let names = &self.state().config.issuers[0].claims;
                        changed[&names.session] = json!("unrecorded-provider-session");
                    }
                    tokens.push(self.sign_claims(&session.bearer, &changed)?);
                }
                Ok(tokens)
            }

            pub fn assert_verified(&self, verified: &Verified, session: &SessionToken) {
                assert_eq!(verified.account, session.account.to_string());
                assert_eq!(json!(verified.session), session.summary["id"]);
                assert_eq!(json!(verified.method), session.summary["method"]);
                assert_eq!(
                    verified.audiences,
                    vec![
                        self.state()
                            .bases
                            .api
                            .as_str()
                            .trim_end_matches('/')
                            .to_owned()
                    ]
                );
                assert!(verified.tenant.is_none());
            }

            pub async fn end(&self, session: &SessionToken) -> Result<()> {
                self.set_seconds(self.now().timestamp() + 1)?;
                self.inbound()
                    .delete_account_sessions(
                        session.account,
                        None,
                        SessionsEnd::SignedOutElsewhere,
                        self.now(),
                    )
                    .await?;
                self.assert_ended(&session.bearer).await
            }

            pub fn unrecorded_claims(&self, session: &SessionToken) -> Result<Value> {
                let mut claims = self.token_claims(&session.bearer)?;
                let name = if HOSTED { self.session_claim() } else { "sid" };
                claims[name] = json!(Uuid::now_v7());
                Ok(claims)
            }

            $crate::__identity_lifecycle_support!();
        }
    };
}
