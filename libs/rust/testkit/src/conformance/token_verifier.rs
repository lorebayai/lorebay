/// Expands the token verifier contract using a factory that runs an async scenario with its driver.
#[macro_export]
macro_rules! conformance_token_verifier {
    ($make:ident, $driver:ident) => {
        mod token_verifier_conformance {
            use super::{$make, $driver};
            $crate::__token_shared_scenarios!($make, $driver);
        }
    };
    ($make:ident, $driver:ident, oidc) => {
        mod token_verifier_conformance {
            use super::TestSigningKey;
            use super::{$make, $driver};
            use ::std::time::Duration;
            use ::tokio::time::{Instant, advance, pause, resume};
            $crate::__token_shared_scenarios!($make, $driver);

            #[::tokio::test]
            async fn verify_refreshes_rotated_issuer_keys() -> Result<()> {
                $make(async |driver: &$driver| {
                    let claims = driver.claims("alice", "password").await?;
                    let hosted = driver.issuer()?;
                    let old = hosted.key.sign(&claims)?;
                    driver.record(&old, driver.device()).await?;
                    let published_at = Instant::now();
                    let before = hosted.issuer.requests();
                    let new = TestSigningKey::new("rotated")?;
                    hosted.issuer.publish(&[&new]);
                    let rotated = new.sign(&claims)?;
                    assert!(driver.verify(&rotated).await?.is_some());
                    assert_eq!(hosted.issuer.requests(), before + 1);
                    let old_still_valid = driver.verify(&old).await?.is_some();
                    check_cache_lifecycle(driver, &claims, &new).await?;
                    assert!(old_still_valid, "a previously accepted token stays valid until expiry after its key leaves JWKS");
                    assert!(driver.verify(&old).await?.is_some());
                    let retention = Duration::from_secs(driver.harness.state.config.access_token_lifetime_seconds)
                        .saturating_add(Duration::from_secs(600));
                    let remaining = retention.saturating_sub(published_at.elapsed());
                    pause();
                    advance(remaining + Duration::from_secs(2)).await;
                    resume();
                    assert!(driver.verify(&old).await?.is_none(), "withdrawn key expires from its last publication, even after other keys are refetched");
                    assert!(driver.verify(&rotated).await?.is_some());
                    Ok(())
                }).await
            }

            async fn check_cache_lifecycle(
                driver: &$driver,
                claims: &::serde_json::Value,
                key: &TestSigningKey,
            ) -> Result<()> {
                let hosted = driver.issuer()?;
                pause();
                advance(Duration::from_secs(31)).await;
                resume();
                let unknown = TestSigningKey::new("unknown")?.sign(claims)?;
                let before = hosted.issuer.requests();
                driver.harness.take_records();
                driver.events.take();
                assert!(driver.verify(&unknown).await?.is_none());
                assert_eq!(hosted.issuer.requests(), before + 1);
                assert!(driver.harness.take_records().is_empty());
                assert!(driver.events.take().is_empty());
                pause();
                advance(Duration::from_secs(600)).await;
                resume();
                let token = key.sign(claims)?;
                let before = hosted.issuer.requests();
                assert!(driver.verify(&token).await?.is_some());
                assert_eq!(hosted.issuer.requests(), before + 1);
                hosted.issuer.unavailable(true);
                pause();
                advance(Duration::from_secs(600)).await;
                resume();
                assert!(
                    driver.verify(&token).await.is_err(),
                    "fetch failure is a dependency error"
                );
                hosted.issuer.unavailable(false);
                pause();
                advance(Duration::from_secs(31)).await;
                resume();
                assert!(driver.verify(&token).await?.is_some());
                Ok(())
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __token_shared_scenarios {
    ($make:ident, $driver:ident) => {
        use ::anyhow::{Context as _, Result};
        use ::axum::http::{Method, StatusCode};
        use ::lorebay_auth::{SessionsEnd, token_verifier};
        use ::serde_json::{Value, json};
        use ::uuid::Uuid;

        #[::tokio::test]
        async fn verify_names_recorded_account_and_session() -> Result<()> {
            $make(async |driver: &$driver| {
                let verifier = token_verifier(&driver.harness.parts)?;
                let mut issuers = vec![
                    driver
                        .harness
                        .state
                        .bases
                        .api
                        .as_str()
                        .trim_end_matches('/')
                        .to_owned(),
                ];
                if let Some(hosted) = &driver.hosted {
                    issuers.push(hosted.issuer.url.clone());
                    check_hosted_first_use(driver).await?;
                }
                assert_eq!(verifier.capabilities().issuers, issuers);
                let session = driver.sign_in("bob").await?;
                let verified = driver
                    .verify(&session.bearer)
                    .await?
                    .context("live token")?;
                driver.assert_verified(&verified, &session);
                if driver.hosted.is_none() {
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

        async fn check_hosted_first_use(driver: &$driver) -> Result<()> {
            driver
                .provider_account("first-use", "first-use@example.com")
                .await?;
            let claims = driver.claims("first-use", "password").await?;
            let bearer = driver.issuer()?.key.sign(&claims)?;
            let records = driver.harness.snapshot_records();
            assert!(driver.verify(&bearer).await?.is_none());
            assert_eq!(driver.harness.snapshot_records().len(), records.len());
            assert!(driver.events.take().is_empty());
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
            $make(async |driver: &$driver| {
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
            $make(async |driver: &$driver| {
                let session = driver.sign_in("alice").await?;
                driver.assert_verified(
                    &driver
                        .verify(&session.bearer)
                        .await?
                        .context("live session")?,
                    &session,
                );
                if driver.hosted.is_some() {
                    check_hosted_claims(driver).await?;
                    check_hosted_refusals(driver, session.account, &session.bearer).await?;
                }
                driver.end(&session).await?;
                let profile = driver
                    .request(
                        Method::GET,
                        "/me/profile",
                        Value::Null,
                        Some(&session.bearer),
                    )
                    .await?;
                assert_eq!(profile.status(), StatusCode::UNAUTHORIZED);
                if driver.hosted.is_some() {
                    driver
                        .delete_for_refusal(session.account, &session.bearer)
                        .await?;
                }
                Ok(())
            })
            .await
        }

        async fn check_hosted_claims(driver: &$driver) -> Result<()> {
            driver.events.take();
            let mut claims = driver.claims("bob", "password").await?;
            claims[driver.amr_claim()] = json!([
                {"method": "otp", "timestamp": driver.now().timestamp() - 5},
                {"method": "social", "timestamp": driver.now().timestamp() - 10}
            ]);
            let bearer = driver.issuer()?.key.sign(&claims)?;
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
                driver.time_json(driver.now().timestamp() - 10)?
            );
            let account =
                Uuid::parse_str(&driver.verify(&bearer).await?.context("recorded")?.account)?;
            driver.assert_account_event("account.signed_in", "CreateSession", account,
                json!({"first_sign_in": true, "new_browser": false, "browser": "chrome", "system": "linux"}));
            check_hosted_devices(driver, &bearer, account).await
        }

        async fn check_hosted_devices(
            driver: &$driver,
            bearer: &::lorebay_types::Secret<String>,
            account: Uuid,
        ) -> Result<()> {
            let before = driver.harness.snapshot_records().len();
            let repeated = driver
                .read_session(driver.session_request(bearer, driver.device()).await?)
                .await?;
            assert_eq!(repeated["outcome"], "done");
            assert_eq!(driver.harness.snapshot_records().len(), before);
            assert!(driver.events.take().is_empty());
            for (device, new_device) in [
                (driver.device(), false),
                ("AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI", true),
            ] {
                let session = driver.hosted_sign_in("bob", "password", device).await?;
                assert_eq!(session.summary["new_device"], new_device);
                driver.assert_account_event("account.signed_in", "CreateSession", account,
                    json!({"first_sign_in": false, "new_browser": new_device, "browser": "chrome", "system": "linux"}));
            }
            Ok(())
        }

        async fn check_hosted_refusals(
            driver: &$driver,
            account: Uuid,
            bearer: &::lorebay_types::Secret<String>,
        ) -> Result<()> {
            for offset in [-86401, 61] {
                let mut claims = driver.claims("alice", "password").await?;
                claims["auth_time"] = json!(driver.now().timestamp() + offset);
                driver
                    .assert_session_problem(&driver.issuer()?.key.sign(&claims)?, "session.ended")
                    .await?;
            }
            let mut claims = driver.claims("alice", "password").await?;
            claims
                .as_object_mut()
                .context("claims object")?
                .remove(driver.amr_claim());
            driver
                .assert_session_problem(&driver.issuer()?.key.sign(&claims)?, "session.ended")
                .await?;
            let claims = driver.claims("alice", "password").await?;
            let unrecorded = driver.issuer()?.key.sign(&claims)?;
            let cutoff = driver.now().timestamp();
            driver.set_seconds(cutoff + 1)?;
            driver
                .inbound()
                .delete_account_sessions(account, None, SessionsEnd::SignedOutElsewhere)
                .await?;
            driver
                .assert_session_problem(&unrecorded, "session.ended")
                .await?;
            driver
                .assert_session_problem(bearer, "session.ended")
                .await?;
            let mut idle = driver.claims("bob", "password").await?;
            let idle_bearer = driver.issuer()?.key.sign(&idle)?;
            driver.record(&idle_bearer, driver.device()).await?;
            driver.set_seconds(cutoff + 401 * 86400)?;
            idle["exp"] = json!(driver.now().timestamp() + 3600);
            let idle_bearer = driver.issuer()?.key.sign(&idle)?;
            driver.assert_ended(&idle_bearer).await?;
            driver
                .assert_session_problem(&idle_bearer, "session.ended")
                .await?;
            driver.set_seconds(cutoff + 2)?;
            Ok(())
        }
    };
}
