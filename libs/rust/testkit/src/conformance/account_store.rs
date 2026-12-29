/// Expands AccountStore contracts with a factory running a fresh async callback borrowing its driver.
///
/// Seed `alice` and `bob` with password `test-password`, no enrolled second step, and, for hosted
/// profiles, email addresses `<username>@example.com`. The read-only profile needs bootstrap org
/// `test-org`; the hosted profile starts without it and permits creating it through `create_org`.
/// The factory keeps the database, per-scenario files, and server alive and joins the server at the end.
///
/// Common primitives (async methods return `anyhow::Result`):
/// - `state() -> &AuthState`, `account_store() -> Arc<dyn AccountStore>`;
/// - async `dispatch(Request<Body>) -> Result<Response>`;
/// - `set_time(SystemTime)`, `take_events() -> Vec<Event>`;
/// - `take_records()` / `snapshot_records() -> Vec<Vec<OperationWriteRecord>>`;
/// - async `create_org(Uuid, &str)` / `personal_tenant(&str) -> Result<Tenant>`,
///   `people_in(&str) -> Result<Vec<Person>>`;
/// - `sign_local(&Secret<String>, &Value) -> Result<Secret<String>>`;
/// - `new_signing_key(&str) -> Result<TestSigningKey>` also supports invalid-signature checks in the
///   local TokenVerifier profile; `TestSigningKey` comes from `identity_fixture!`.
///
/// Hosted-only primitives:
/// - `issuer() -> Result<&FakeIssuer>` (the public type from `identity_fixture!`);
/// - `sign_outside(&Value) -> Result<Secret<String>>`;
/// - async `provider_request(&str, Value) -> Result<Value>` (map action `"refuse_next"` with
///   `{"subject", "refusal": "lost_answer" | "platform_failure"}` to the platform's own fault hook,
///   and `"link_identity"` with `{"subject", "provider", "address"}` to link an identity and return
///   it as the store lists it),
///   `issue(&Value) -> Result<Secret<String>>`,
///   `credentials(&str) -> Result<(Secret<String>, Secret<String>)>` (CLI and agent tokens).
///
/// The driver provides environment primitives; the macro owns assertions and subscenarios.
#[macro_export]
macro_rules! conformance_account_store {
    ($make:ident, $driver:ident) => {
        mod account_store_conformance {
            use super::{$driver, $make};
            use ::anyhow::{Context as _, Result};
            use ::axum::http::Method;
            use ::lorebay_auth::{
                AccountChangeError, AccountFeature, AccountFlow, EmailChangeReason, FlowMode,
                NewAccount, NewSetupLink, OrgRole, OutsideIdentity, PasswordChangeReason,
                SecondStep, SetupLinkError, create_setup_link,
            };
            use ::lorebay_http::{DEFAULT_WRITE_REPLAY, IdempotencyKey};
            use ::lorebay_types::Secret;
            use ::lorebay_types::Unsupported;
            use ::serde_json::Value;
            use ::serde_json::json;
            use ::uuid::Uuid;
            use identity_support::{Scenario, TEST_ORG, TEST_PASSWORD};
            $crate::__identity_scenario_support!($driver, false, __identity_readonly_support);
            $crate::__account_shared_scenarios!(
                $make,
                $driver,
                false,
                &[],
                &[AccountFeature::Password]
            );
            $crate::__account_read_only_scenario!($make, $driver);
        }
    };
    ($make:ident, $driver:ident, database) => {
        mod account_store_conformance {
            use super::{$driver, $make};
            use ::anyhow::{Context as _, Result};
            use ::lorebay_auth::{
                AccountChangeError, AccountFeature, AccountFlow, EndedCounts, FlowMode,
                PasswordChangeReason, SecondStep,
            };
            use ::lorebay_http::{DEFAULT_WRITE_REPLAY, IdempotencyKey};
            use ::lorebay_types::Secret;
            use identity_support::{Scenario, TEST_PASSWORD};
            $crate::__identity_scenario_support!($driver, false, __identity_readonly_support);
            $crate::__account_shared_scenarios!(
                $make,
                $driver,
                false,
                &[
                    (AccountFlow::SessionToken, FlowMode::Run),
                    (AccountFlow::SignUp, FlowMode::Run)
                ],
                &[
                    AccountFeature::SignUp,
                    AccountFeature::Password,
                    AccountFeature::EmailVerified,
                    AccountFeature::UsernameChange,
                    AccountFeature::SetupLinks,
                ]
            );
            $crate::__account_database_scenarios!($make, $driver);
        }
    };
    ($make:ident, $driver:ident, hosted) => {
        mod account_store_conformance {
            use super::{$driver, $make};
            use ::anyhow::{Context as _, Result};
            use ::axum::http::{Method, StatusCode};
            use ::chrono::TimeDelta;
            use ::lorebay_auth::{
                AccountChangeError, AccountFeature, AccountFlow, EmailChangeReason, EndedCounts,
                FlowMode, InboundError, LinkedEvent, NewSetupLink, OrgRole, OutsideAccount,
                PasswordChangeReason, SecondStep, SessionsEnd, SignInEvent, SignUpMode,
                create_setup_link,
            };
            use ::lorebay_core::{
                CliSignInEndReason, Event, Position, WriteOperation, read_events,
            };
            use ::lorebay_http::{DEFAULT_WRITE_REPLAY, IdempotencyKey};
            use ::lorebay_types::Secret;
            use ::serde_json::json;
            use ::std::time::Duration;
            use ::uuid::Uuid;
            use identity_support::SessionToken;
            use identity_support::{OFFERED_ORG, Scenario, TEST_ORG, TEST_PASSWORD};
            $crate::__identity_scenario_support!($driver, true, __identity_account_support);
            $crate::__account_shared_scenarios!(
                $make,
                $driver,
                true,
                &[
                    (AccountFlow::EmailChange, FlowMode::Hosted),
                    (AccountFlow::Recovery, FlowMode::Hosted),
                    (AccountFlow::SessionToken, FlowMode::Hosted),
                    (AccountFlow::SignUp, FlowMode::Hosted),
                    (AccountFlow::SocialSignIn, FlowMode::Hosted),
                ],
                &[
                    AccountFeature::SignUp,
                    AccountFeature::Password,
                    AccountFeature::Recovery,
                    AccountFeature::EmailChange,
                    AccountFeature::EmailVerified,
                    AccountFeature::UsernameChange,
                    AccountFeature::SetupLinks,
                ]
            );
            $crate::__account_hosted_scenarios!($make, $driver);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_shared_scenarios {
    ($make:ident, $driver:ident, $hosted:literal, $modes:expr, $features:expr) => {
        #[::tokio::test]
        async fn check_password_names_matching_account() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let password = Secret::from(TEST_PASSWORD.to_owned());
                let account = driver
                    .account_store()
                    .check_password(None, "alice", &password)
                    .await?
                    .context("known account")?;
                assert_eq!(
                    driver
                        .account_store()
                        .check_password(None, "alice", &password)
                        .await?,
                    Some(account.clone())
                );
                assert!(
                    driver
                        .account_store()
                        .check_password(None, "alice", &Secret::from("wrong-password".to_owned()))
                        .await?
                        .is_none()
                );
                assert!(
                    driver
                        .account_store()
                        .check_password(None, "unknown", &password)
                        .await?
                        .is_none()
                );
                let alice = driver.sign_in("alice").await?;
                assert_eq!(alice.account.to_string(), account);
                let profile = driver.profile(&alice.bearer).await?;
                let email = $hosted.then_some("alice@example.com");
                driver.assert_profile(&profile, "alice", email)?;
                let bob = driver.sign_in("bob").await?;
                assert_ne!(bob.account, alice.account);
                driver.assert_profile(
                    &driver.profile(&bob.bearer).await?,
                    "bob",
                    $hosted.then_some("bob@example.com"),
                )?;
                assert_eq!(
                    driver
                        .account_store()
                        .second_step(
                            None,
                            &account,
                            alice.summary["id"].as_str().context("session ID")?
                        )
                        .await?,
                    SecondStep::Off
                );
                assert_capabilities(driver, $modes, $features);
                Ok(())
            })
            .await
        }
        fn assert_capabilities(
            driver: &Scenario<'_>,
            modes: &[(AccountFlow, FlowMode)],
            expected_features: &[AccountFeature],
        ) {
            for flow in [
                AccountFlow::EmailChange,
                AccountFlow::Recovery,
                AccountFlow::SessionToken,
                AccountFlow::SignUp,
                AccountFlow::SocialSignIn,
            ] {
                assert_eq!(
                    driver.account_store().flow_mode(flow),
                    modes
                        .iter()
                        .find_map(|&(candidate, mode)| (flow == candidate).then_some(mode))
                );
            }
            let features = driver.account_store().capabilities().features;
            assert!(
                expected_features
                    .iter()
                    .all(|feature| features.contains(feature)),
                "{features:?}"
            );
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_read_only_scenario {
    ($make:ident, $driver:ident) => {
        #[::tokio::test]
        async fn account_store_refuses_unoffered_flows() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                let account = session.account.to_string();
                let before = driver.profile(&session.bearer).await?;
                let identity = OutsideIdentity::builder()
                    .issuer("test-users")
                    .subject("alice")
                    .build();
                let results = vec![
                    driver
                        .account_store()
                        .create(
                            None,
                            NewAccount::builder()
                                .username("new-person")
                                .email(None)
                                .password(None)
                                .build(),
                        )
                        .await
                        .map(|_| ()),
                    driver
                        .account_store()
                        .start_recovery(None, "alice@example.com")
                        .await,
                    driver.account_store().delete(None, &identity).await,
                ];
                for result in results {
                    assert!(
                        result
                            .expect_err("read-only store refuses mutation")
                            .is::<Unsupported>()
                    );
                }
                assert!(matches!(
                    driver
                        .account_store()
                        .change_email(
                            None,
                            &account,
                            "changed@example.com",
                            None,
                            IdempotencyKey::mint(DEFAULT_WRITE_REPLAY),
                            EmailChangeReason::Profile,
                        )
                        .await,
                    Err(AccountChangeError::Unsupported)
                ));
                assert!(matches!(
                    driver
                        .account_store()
                        .set_password(
                            None,
                            &account,
                            Secret::from("replacement-password".to_owned()),
                            None,
                            IdempotencyKey::mint(DEFAULT_WRITE_REPLAY),
                            PasswordChangeReason::Settings,
                        )
                        .await,
                    Err(AccountChangeError::Unsupported)
                ));
                let org =
                    Uuid::parse_str(driver.state().org_tenant.get().context("bootstrap org")?)?;
                let offered = create_setup_link(
                    driver.state(),
                    NewSetupLink::builder()
                        .tenant_id(org)
                        .role(OrgRole::Member)
                        .build(),
                )
                .await;
                assert!(
                    matches!(offered, Err(SetupLinkError::NotOffered { org }) if org == TEST_ORG)
                );
                let tx = driver.state().database.begin_write().await?;
                assert!(matches!(::lorebay_auth::read_setup_link_in(&tx, driver.state(), org, Uuid::now_v7(), Some(session.account)).await,
                    Err(SetupLinkError::NotOffered { org }) if org == TEST_ORG));
                tx.rollback().await?;
                let read = driver
                    .request(
                        Method::GET,
                        "/me/setup-links/by-code?code=unused",
                        Value::Null,
                        None,
                    )
                    .await?;
                driver.assert_not_offered(read).await?;
                let accept = driver
                    .accept_link(
                        &session,
                        TEST_ORG,
                        json!({"setup_link": Uuid::now_v7(), "revision": 1}),
                    )
                    .await?;
                driver.assert_not_offered(accept).await?;
                let again = driver.sign_in("alice").await?;
                assert_eq!(driver.profile(&again.bearer).await?, before);
                Ok(())
            })
            .await
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_database_scenarios {
    ($make:ident, $driver:ident) => {
        #[::tokio::test]
        async fn set_password_with_database_accounts_names_refusals() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let account = driver.sign_in("alice").await?.account.to_string();
                let store = driver.account_store();
                let set = |password: &str| {
                    store.set_password(
                        None,
                        &account,
                        Secret::from(password.to_owned()),
                        None,
                        IdempotencyKey::mint(DEFAULT_WRITE_REPLAY),
                        PasswordChangeReason::Settings,
                    )
                };
                assert!(matches!(
                    set("short").await,
                    Err(AccountChangeError::PasswordRule { sentence })
                        if sentence == "Use at least 12 characters."
                ));
                assert_eq!(set(TEST_PASSWORD).await, Err(AccountChangeError::PasswordUnchanged));
                assert_eq!(set("replacement-password").await, Ok(EndedCounts::default()));
                assert_eq!(
                    store
                        .check_password(None, "alice", &Secret::from("replacement-password".to_owned()))
                        .await?,
                    Some(account)
                );
                Ok(())
            })
            .await
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_hosted_scenarios {
    ($make:ident, $driver:ident) => {
        #[::tokio::test]
        async fn ensure_account_reuses_identity_and_personal_namespace() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let mut outside = driver
                    .provider_account("preferred-person", "email-local-part@example.com")
                    .await?;
                outside.name = Some("Different Name".to_owned());
                driver
                    .inbound()
                    .get_sign_up_policy(outside.email.as_deref().context("email")?, None)
                    .await?;
                let inbound = driver.inbound();
                let (first, repeat) = ::tokio::join!(
                    inbound.ensure_account(outside.clone()),
                    inbound.ensure_account(outside.clone())
                );
                let account = first?;
                assert_eq!(account, repeat?);
                let personal = driver
                    .assert_personal_account(account, "preferred-person")
                    .await?;
                let session = driver.outside_session(&outside).await?;
                let profile = driver
                    .profile_in(&session.bearer, Some("preferred-person"))
                    .await?;
                assert_eq!(profile, json!({"id": account, "username": "preferred-person", "name": "Different Name",
                    "email": "email-local-part@example.com", "username_confirmed": false, "email_change": null,
                    "time_zone": "UTC", "photo": null, "updated_at": driver.time_json(driver.now().timestamp())?}));
                assert_eq!(
                    driver.personal_tenant("preferred-person").await?.id,
                    personal.id
                );
                driver.take_records();
                let mut linked = outside.clone();
                linked.subject = "second-provider-identity".to_owned();
                assert_eq!(inbound.ensure_account(linked).await?, account);
                assert!(driver.take_records().is_empty());
                check_username_suggestions(driver).await?;
                check_sign_up_refusals(driver, &outside).await?;
                assert_eq!(
                    driver
                        .profile_in(&session.bearer, Some("preferred-person"))
                        .await?,
                    profile
                );
                Ok(())
            })
            .await
        }

        async fn check_username_suggestions(driver: &Scenario<'_>) -> Result<()> {
            for (provider_name, email, expected) in [
                ("Name Based", "unrelated@example.com", "name-based"),
                ("Name Based", "other@example.com", "name-based-2"),
            ] {
                let mut outside = driver.provider_account(provider_name, email).await?;
                outside.username = None;
                let account = driver.inbound().ensure_account(outside.clone()).await?;
                driver.assert_personal_account(account, expected).await?;
                let session = driver.outside_session(&outside).await?;
                assert_eq!(
                    driver.profile_in(&session.bearer, Some(expected)).await?["username"],
                    expected
                );
                driver.take_records();
            }
            Ok(())
        }

        async fn check_sign_up_refusals(
            driver: &Scenario<'_>,
            existing: &OutsideAccount,
        ) -> Result<()> {
            let mut outside = driver
                .provider_account("refused", "refused@example.com")
                .await?;
            driver.take_records();
            assert!(matches!(
                driver
                    .inbound_with_mode(SignUpMode::Closed)
                    .get_sign_up_policy("refused@example.com", None)
                    .await,
                Err(InboundError::SignUpNotAllowed)
            ));
            assert!(matches!(
                driver
                    .inbound_with_mode(SignUpMode::Closed)
                    .ensure_account(outside.clone())
                    .await,
                Err(InboundError::SignUpNotAllowed)
            ));
            outside.email_verified = false;
            assert!(matches!(
                driver.inbound().ensure_account(outside).await,
                Err(InboundError::ProviderEmailUnverified)
            ));
            let no_email = json!({"username": "no-email", "email": null, "password": TEST_PASSWORD});
            driver.provider_request("create", no_email).await?;
            let refused = driver
                .password_session_request("no-email", TEST_PASSWORD, driver.device(), None)
                .await?;
            let code = "sign_up.provider_email_unverified";
            driver.assert_problem(refused, StatusCode::FORBIDDEN, code).await?;
            assert!(driver.take_records().is_empty());
            driver.check_invite_only_policy().await?;
            assert_eq!(
                driver.inbound().ensure_account(existing.clone()).await?,
                driver.outside_session(existing).await?.account
            );
            Ok(())
        }

        #[::tokio::test]
        async fn change_account_email_updates_verified_profile() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                let other = driver.sign_in("bob").await?;
                let unchanged = driver.profile(&other.bearer).await?;
                let account = session.account.to_string();
                let session_id = session.summary["id"].as_str().context("session id")?;
                let first_key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
                driver.take_events();
                let store = driver.account_store();
                let changed = store
                    .change_email(
                        Some(&session.bearer),
                        &account,
                        "new@example.com",
                        Some(session_id),
                        first_key,
                        EmailChangeReason::Profile,
                    )
                    .await?;
                assert_eq!(changed.addresses.last().map(String::as_str), Some("new@example.com"));
                assert!(
                    changed.addresses.len() == 1
                        || changed.addresses == ["alice@example.com", "new@example.com"],
                    "{:?}",
                    changed.addresses
                );
                assert_eq!(
                    store
                        .change_email(
                            Some(&session.bearer),
                            &account,
                            "new@example.com",
                            Some(session_id),
                            first_key,
                            EmailChangeReason::Profile,
                        )
                        .await?,
                    changed
                );
                driver.assert_profile(
                    &driver.profile(&session.bearer).await?,
                    "alice",
                    Some("alice@example.com"),
                )?;
                assert!(driver.take_events().is_empty());
                driver
                    .inbound()
                    .change_account_email(session.account, "new@example.com", driver.now())
                    .await?;
                driver.assert_profile(
                    &driver.profile(&session.bearer).await?,
                    "alice",
                    Some("new@example.com"),
                )?;
                let first = driver.assert_account_event(
                    "account.email_changed",
                    "ChangeProfile",
                    session.account,
                    json!({"had_previous_address": true}),
                );
                driver
                    .inbound()
                    .change_account_email(session.account, "new@example.com", driver.now())
                    .await?;
                assert!(driver.take_events().is_empty());
                let previous = ::lorebay_auth::previous_account_addresses_in(
                    driver.state().database.connection(),
                    &[first, first],
                )
                .await?;
                assert_eq!(previous.len(), 1);
                assert_eq!(previous[&first].expose(), "alice@example.com");
                assert!(!format!("{previous:?}").contains("@example.com"));
                assert!(matches!(
                    driver
                        .inbound()
                        .change_account_email(session.account, "bob@example.com", driver.now())
                        .await,
                    Err(InboundError::EmailUnavailable)
                ));
                driver.assert_profile(
                    &driver.profile(&session.bearer).await?,
                    "alice",
                    Some("new@example.com"),
                )?;
                assert_eq!(driver.profile(&other.bearer).await?, unchanged);
                assert!(driver.take_events().is_empty());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn recover_account_replaces_credential_and_ends_sessions() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                driver.take_events();
                let ended = check_recovery_credentials(driver, sessions.browser.account).await?;
                let (kind, metadata, ends_cli) =
                    session_end_event(&SessionsEnd::PasswordRecovered).context("recovery event")?;
                assert_eq!(
                    ended,
                    EndedCounts::builder()
                        .browsers(1_u64)
                        .cli_sign_ins(u64::from(ends_cli))
                        .tokens(0_u64)
                        .build()
                );
                driver.assert_ended(&sessions.browser.bearer).await?;
                driver
                    .assert_cli_ended(&sessions.cli, CliSignInEndReason::Recovered)
                    .await?;
                assert!(driver.verify(&sessions.agent).await?.is_some());
                assert!(driver.verify(&sessions.other.bearer).await?.is_some());
                driver.assert_account_event(
                    kind,
                    "DeleteSession",
                    sessions.browser.account,
                    metadata,
                );
                Ok(())
            })
            .await
        }

        async fn check_recovery_credentials(
            driver: &Scenario<'_>,
            account: Uuid,
        ) -> Result<EndedCounts> {
            driver
                .account_store()
                .start_recovery(None, "alice@example.com")
                .await?;
            let ended = driver
                .account_store()
                .set_password(
                    None,
                    &account.to_string(),
                    Secret::from("recovered-password".to_owned()),
                    None,
                    IdempotencyKey::mint(DEFAULT_WRITE_REPLAY),
                    PasswordChangeReason::Recovery,
                )
                .await?;
            assert!(
                driver
                    .account_store()
                    .check_password(None, "alice", &Secret::from(TEST_PASSWORD.to_owned()))
                    .await?
                    .is_none()
            );
            assert_eq!(
                driver
                    .account_store()
                    .check_password(
                        None,
                        "alice",
                        &Secret::from("recovered-password".to_owned())
                    )
                    .await?,
                Some(account.to_string())
            );
            Ok(ended)
        }

        #[::tokio::test]
        async fn set_password_passes_session_key_and_reason_to_store() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                let current = driver.sign_in("alice").await?;
                let current_id = current.summary["id"].as_str().context("session id")?.to_owned();
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
                let account = current.account.to_string();
                let store = driver.account_store();
                let change = || {
                    store.set_password(
                        Some(&current.bearer),
                        &account,
                        Secret::from("new-password-123".to_owned()),
                        Some(&current_id),
                        key,
                        PasswordChangeReason::Settings,
                    )
                };
                driver.take_events();
                let first = change().await?;
                assert_eq!(first, EndedCounts::builder().browsers(1_u64).cli_sign_ins(0_u64).tokens(0_u64).build());
                driver.assert_ended(&sessions.browser.bearer).await?;
                assert!(driver.verify(&current.bearer).await?.is_some());
                assert!(driver.verify(&sessions.cli).await?.is_some());
                driver.assert_account_event(
                    "account.password_changed",
                    "DeleteSession",
                    current.account,
                    json!({"via": "settings", "ended": ["browsers"]}),
                );
                assert_eq!(change().await?, first);
                assert!(driver.take_events().is_empty());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn set_password_tells_permanent_refusal_from_unsettled_outcome() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                let subject = driver.outside_identity("alice").await?.subject;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let account = sessions.browser.account.to_string();
                let store = driver.account_store();
                let set = |password: &str, key| {
                    store.set_password(
                        None,
                        &account,
                        Secret::from(password.to_owned()),
                        None,
                        key,
                        PasswordChangeReason::Recovery,
                    )
                };
                assert!(matches!(
                    set("short", IdempotencyKey::mint(DEFAULT_WRITE_REPLAY)).await,
                    Err(AccountChangeError::PasswordRule { sentence })
                        if !sentence.english().is_empty()
                ));
                assert_eq!(
                    set(TEST_PASSWORD, IdempotencyKey::mint(DEFAULT_WRITE_REPLAY)).await,
                    Err(AccountChangeError::PasswordUnchanged)
                );
                driver
                    .provider_request("refuse_next", json!({"subject": subject, "refusal": "lost_answer"}))
                    .await?;
                let key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
                assert_eq!(set("recovered-password-123", key).await, Err(AccountChangeError::Unsettled));
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let later = driver
                    .password_session_request("alice", "recovered-password-123", driver.device(), None)
                    .await?;
                let later = identity_support::response_json(later, StatusCode::CREATED).await?;
                let later = Secret::from(later["access_token"].as_str().context("token")?.to_owned());
                assert_eq!(
                    set("recovered-password-123", key).await,
                    Ok(EndedCounts::builder().browsers(1_u64).cli_sign_ins(1_u64).tokens(0_u64).build())
                );
                driver.assert_ended(&sessions.browser.bearer).await?;
                driver.assert_cli_ended(&sessions.cli, CliSignInEndReason::Recovered).await?;
                assert!(driver.verify(&later).await?.is_some());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn list_identities_reads_and_refuses_changes() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                let checked = driver
                    .provider_request("check", json!({"username": "alice", "password": TEST_PASSWORD}))
                    .await?;
                let subject = checked["subject"].as_str().context("missing subject")?;
                let mut linked = vec![
                    driver
                        .provider_request(
                            "link_identity",
                            json!({"subject": subject, "provider": "google", "address": "alice@gmail.example"}),
                        )
                        .await?,
                    driver
                        .provider_request(
                            "link_identity",
                            json!({"subject": subject, "provider": "github", "address": "alice@github.example"}),
                        )
                        .await?,
                ];
                linked.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
                let listed = driver
                    .request(Method::GET, "/me/identities", ::serde_json::Value::Null, Some(&sessions.browser.bearer))
                    .await?;
                assert!(
                    listed.headers()["cache-control"]
                        .to_str()?
                        .contains("no-store")
                );
                let before = identity_support::response_json(listed, StatusCode::OK).await?;
                assert!(before["password"].is_object());
                let mut got = before["identities"].as_array().context("identities array")?.clone();
                got.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
                assert_eq!(got, linked);

                let denied = driver
                    .request(Method::GET, "/me/identities", ::serde_json::Value::Null, Some(&sessions.cli))
                    .await?;
                driver.assert_problem(denied, StatusCode::FORBIDDEN, "caller.browser_only").await?;

                driver.take_events();
                driver.take_records();
                let id = linked[0]["id"].as_str().context("identity id")?;
                for (method, path) in [
                    (Method::POST, "/me/identities".to_owned()),
                    (Method::DELETE, format!("/me/identities/{id}")),
                ] {
                    let response = driver
                        .request(method, &path, json!({}), Some(&sessions.browser.bearer))
                        .await?;
                    let body = identity_support::response_json(response, StatusCode::NOT_IMPLEMENTED).await?;
                    assert_eq!(body["code"], "server.feature_unsupported");
                }
                assert!(driver.take_events().is_empty());
                assert!(driver.take_records().iter().all(Vec::is_empty));
                let after = identity_support::response_json(
                    driver
                        .request(Method::GET, "/me/identities", ::serde_json::Value::Null, Some(&sessions.browser.bearer))
                        .await?,
                    StatusCode::OK,
                )
                .await?;
                assert_eq!(after, before);
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn store_refusal_changes_nothing_when_platform_fails() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                let before = driver.profile(&sessions.browser.bearer).await?;
                let subject = driver.outside_identity("alice").await?.subject;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                driver.take_events();
                let account = sessions.browser.account.to_string();
                let session_id = sessions.browser.summary["id"].as_str().context("session id")?;
                let store = driver.account_store();
                let refuse = |refusal: &str| {
                    driver.provider_request("refuse_next", json!({"subject": subject, "refusal": refusal}))
                };
                let failed_key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
                refuse("platform_failure").await?;
                assert_eq!(
                    store.set_password(Some(&sessions.browser.bearer), &account, Secret::from("new-password-123".to_owned()), Some(session_id), failed_key, PasswordChangeReason::Settings).await,
                    Err(AccountChangeError::PlatformFailure)
                );
                assert_eq!(
                    store.set_password(Some(&sessions.browser.bearer), &account, Secret::from("new-password-123".to_owned()), Some(session_id), failed_key, PasswordChangeReason::Settings).await,
                    Err(AccountChangeError::PlatformFailure)
                );
                for (refusal, credential, email, expected) in [
                    (true, Some(&sessions.browser.bearer), "new@example.com", AccountChangeError::PlatformFailure),
                    (false, None, "new@example.com", AccountChangeError::ProviderSignInRequired),
                    (false, Some(&sessions.browser.bearer), "bob@example.com", AccountChangeError::EmailUnavailable),
                ] {
                    if refusal { refuse("platform_failure").await?; }
                    assert_eq!(
                        store.change_email(credential, &account, email, Some(session_id), IdempotencyKey::mint(DEFAULT_WRITE_REPLAY), EmailChangeReason::Profile).await,
                        Err(expected)
                    );
                }
                assert_eq!(store.check_password(None, "alice", &Secret::from(TEST_PASSWORD.to_owned())).await?, Some(account));
                assert_eq!(driver.profile(&sessions.browser.bearer).await?, before);
                assert!(driver.verify(&sessions.browser.bearer).await?.is_some());
                assert!(driver.verify(&sessions.cli).await?.is_some());
                assert!(driver.take_events().is_empty());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn delete_account_sessions_obeys_reason_and_exception() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                for reason in [
                    SessionsEnd::IdentityUnlinked {
                        provider: "social".to_owned(),
                    },
                    SessionsEnd::PasskeyRemoved,
                    SessionsEnd::PasswordChanged,
                    SessionsEnd::PasswordRecovered,
                    SessionsEnd::SetupLinkReset,
                    SessionsEnd::SignedOutElsewhere,
                ] {
                    check_session_end(driver, reason).await?;
                }
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn delete_account_sessions_for_recovery_ends_credentials_before_event_start() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let before = driver.credential_sessions().await?;
                let account = before.browser.account;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let cutoff = driver.now() + TimeDelta::microseconds(1);
                let at = driver.sign_in("alice").await?;
                let (at_cli, _) = driver.credentials("alice").await?;
                driver.set_seconds(cutoff.timestamp() + 1)?;
                let after = driver.sign_in("alice").await?;
                let inbound = driver.inbound();
                let recover = |cutoff| {
                    inbound.delete_account_sessions(account, None, SessionsEnd::PasswordRecovered, cutoff)
                };
                let ended = recover(cutoff).await?;
                assert_eq!(json!(ended.sessions), json!([before.browser.summary["id"]]));
                assert_eq!((ended.browsers, ended.cli_sign_ins, ended.tokens), (1, 1, 0));
                driver.assert_ended(&before.browser.bearer).await?;
                driver.assert_cli_ended(&before.cli, CliSignInEndReason::Recovered).await?;
                for bearer in [&at.bearer, &at_cli, &after.bearer, &before.agent] {
                    assert!(driver.verify(bearer).await?.is_some());
                }

                let ended = recover(cutoff + TimeDelta::milliseconds(1)).await?;
                assert_eq!(json!(ended.sessions), json!([at.summary["id"]]));
                assert_eq!((ended.browsers, ended.cli_sign_ins, ended.tokens), (1, 1, 0));
                driver.assert_cli_ended(&at_cli, CliSignInEndReason::Recovered).await?;
                assert!(driver.verify(&after.bearer).await?.is_some());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn delete_account_sessions_repeat_returns_saved_counts() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let idle = driver.sign_in("alice").await?;
                let idle_after = TimeDelta::days(401);
                driver.set_seconds((driver.now() + idle_after).timestamp())?;
                let live = driver.sign_in("alice").await?;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let cutoff = driver.now();
                let inbound = driver.inbound();
                let end = || {
                    inbound.delete_account_sessions(live.account, None, SessionsEnd::PasswordChanged, cutoff)
                };
                driver.take_records();
                let first = end().await?;
                let mut ids = [idle.summary["id"].clone(), live.summary["id"].clone()];
                ids.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
                assert_eq!(json!(first.sessions), json!(ids));
                assert_eq!((first.browsers, first.cli_sign_ins, first.tokens), (1, 0, 0));
                let records = driver.take_records();
                assert_eq!(records.iter().map(Vec::len).sum::<usize>(), 1);
                assert_eq!(records[0][0].operation, WriteOperation::DeleteSession);

                let new = driver.sign_in("alice").await?;
                driver.take_events();
                driver.take_records();
                let repeat = end().await?;
                assert_eq!(repeat.sessions, first.sessions);
                assert_eq!((repeat.browsers, repeat.cli_sign_ins, repeat.tokens), (1, 0, 0));
                assert!(driver.take_events().is_empty());
                assert!(driver.take_records().iter().all(Vec::is_empty));
                assert!(driver.verify(&new.bearer).await?.is_some());
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn inbound_outcome_rolls_back_with_host_write() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                let profile = driver.profile(&session.bearer).await?;
                driver.set_seconds(driver.now().timestamp() + 1)?;
                let cutoff = driver.now();
                let state = driver.state();
                let inbound = driver.inbound();
                let account = session.account;
                let kinds = ["account.password_changed", "account.email_changed", "account.identity_linked"];
                let matches = |event: &Event| {
                    event.account_id == Some(account) && kinds.contains(&event.kind.as_str())
                };
                let linked_event = || {
                    SignInEvent::builder()
                        .event(LinkedEvent::IdentityLinked {
                            provider: "social".to_owned(),
                        })
                        .build()
                };
                let db = state.database.connection();
                let tx = state.database.begin_write().await?;
                inbound
                    .delete_account_sessions_in_write(&tx, account, None, SessionsEnd::PasswordChanged, cutoff)
                    .await?;
                inbound
                    .change_account_email_in_write(&tx, account, "new@example.com", cutoff)
                    .await?;
                inbound
                    .add_account_event_in_write(&tx, account, linked_event())
                    .await?;
                tx.rollback().await?;
                assert_eq!(driver.profile(&session.bearer).await?, profile);
                assert!(read_events(db, Position::START, 100).await?.iter().all(|event| !matches(event)));

                let tx = state.database.begin_write().await?;
                let ended = inbound
                    .delete_account_sessions_in_write(&tx, account, None, SessionsEnd::PasswordChanged, cutoff)
                    .await?;
                let email = inbound
                    .change_account_email_in_write(&tx, account, "new@example.com", cutoff)
                    .await?;
                let added = inbound
                    .add_account_event_in_write(&tx, account, linked_event())
                    .await?;
                assert_eq!(
                    (ended.value.browsers, ended.value.cli_sign_ins, ended.value.tokens), (1, 0, 0)
                );
                assert_eq!(ended.records[0].operation, WriteOperation::DeleteSession);
                assert_eq!(added.records.len(), 1);
                assert_eq!(added.records[0].operation, WriteOperation::AddAccountEvent);
                let records = [ended.records, email.records, added.records].concat();
                state.library.finish_write(tx, &records, ended.rate_limit_reservation).await?;
                let events = driver.wait_for_events(3, matches).await?;
                assert_eq!(events.iter().map(|event| event.kind.as_str()).collect::<Vec<_>>(), kinds);
                Ok(())
            })
            .await
        }

        async fn check_session_end(driver: &Scenario<'_>, reason: SessionsEnd) -> Result<()> {
            driver.set_seconds(driver.now().timestamp() + 1)?;
            let sessions = driver.credential_sessions().await?;
            let social = driver
                .hosted_sign_in("alice", "social", driver.device())
                .await?;
            let outside_passkey = driver
                .hosted_sign_in("alice", "passkey", driver.device())
                .await?;
            let passkey = driver.local_sign_in("alice").await?;
            let database = &driver.state().database;
            let write = database.begin_write().await?;
            let marked = Uuid::parse_str(passkey.summary["id"].as_str().context("session")?)?;
            $crate::mark_passkey_session(&write, marked).await?;
            database.commit_write(write).await?;
            let keep =
                Uuid::parse_str(sessions.browser.summary["id"].as_str().context("session")?)?;
            let except = matches!(reason, SessionsEnd::PasswordChanged).then_some(keep);
            let event = session_end_event(&reason);
            // A setup link's reset records no event of its own.
            let ends_cli = matches!(reason, SessionsEnd::SetupLinkReset)
                || event.as_ref().is_some_and(|(_, _, ends_cli)| *ends_cli);
            driver.take_events();
            driver.set_seconds(driver.now().timestamp() + 1)?;
            let ended = driver
                .inbound()
                .delete_account_sessions(sessions.browser.account, except, reason.clone(), driver.now())
                .await?;
            let mut expected = Vec::new();
            for session in [&sessions.browser, &social, &passkey, &outside_passkey] {
                let should_end = match &reason {
                    SessionsEnd::IdentityUnlinked { provider } => {
                        session.summary["method"] == *provider
                    }
                    SessionsEnd::PasskeyRemoved => session.summary["id"] == passkey.summary["id"],
                    SessionsEnd::PasswordChanged => session.summary["id"] != keep.to_string(),
                    SessionsEnd::PasswordRecovered
                    | SessionsEnd::SecondStepSetUp
                    | SessionsEnd::SetupLinkReset
                    | SessionsEnd::SignedOutElsewhere => true,
                };
                if should_end {
                    expected.push(Uuid::parse_str(
                        session.summary["id"].as_str().context("session")?,
                    )?);
                    driver.assert_ended(&session.bearer).await?;
                } else {
                    assert!(driver.verify(&session.bearer).await?.is_some());
                }
            }
            expected.sort();
            assert_eq!(ended.sessions, expected);
            assert_eq!(
                (ended.browsers, ended.cli_sign_ins, ended.tokens),
                (expected.len() as u64, u64::from(ends_cli), 0)
            );
            let cli_reason = match &reason {
                SessionsEnd::PasswordRecovered => {
                    Some(CliSignInEndReason::Recovered)
                }
                SessionsEnd::SignedOutElsewhere => {
                    Some(CliSignInEndReason::SignedOutElsewhere)
                }
                SessionsEnd::SetupLinkReset => Some(CliSignInEndReason::Reset),
                SessionsEnd::IdentityUnlinked { .. }
                | SessionsEnd::PasskeyRemoved
                | SessionsEnd::PasswordChanged
                | SessionsEnd::SecondStepSetUp => None,
            };
            if let Some(expected_reason) = cli_reason {
                driver
                    .assert_cli_ended(&sessions.cli, expected_reason)
                    .await?;
            } else {
                assert!(driver.verify(&sessions.cli).await?.is_some());
            }
            assert!(driver.verify(&sessions.agent).await?.is_some());
            assert!(driver.verify(&sessions.other.bearer).await?.is_some());
            if let Some((kind, metadata, _)) = event {
                driver.assert_account_event(kind, "DeleteSession", sessions.browser.account, metadata);
            }
            Ok(())
        }

        fn session_end_event(reason: &SessionsEnd) -> Option<(&'static str, ::serde_json::Value, bool)> {
            Some(match reason {
                SessionsEnd::IdentityUnlinked { .. } => (
                    "account.identity_unlinked",
                    json!({"provider": "social", "ended": ["browsers"]}),
                    false,
                ),
                SessionsEnd::PasskeyRemoved => ("account.passkey_removed", json!({"ended": ["browsers"]}), false),
                SessionsEnd::PasswordChanged => ("account.password_changed", json!({"via": "settings", "ended": ["browsers"]}), false),
                SessionsEnd::PasswordRecovered => {
                    ("account.password_changed", json!({"via": "recovery", "ended": ["browsers", "cli_sign_ins"]}), true)
                }
                SessionsEnd::SecondStepSetUp | SessionsEnd::SetupLinkReset => return None,
                SessionsEnd::SignedOutElsewhere => {
                    ("account.signed_out_elsewhere", json!({"ended": ["browsers", "cli_sign_ins"]}), true)
                }
            })
        }

        #[::tokio::test]
        async fn add_account_event_keeps_sessions_live() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let sessions = driver.credential_sessions().await?;
                for (event, kind, metadata) in [
                    (
                        LinkedEvent::IdentityLinked {
                            provider: "social".to_owned(),
                        },
                        "account.identity_linked",
                        json!({"provider": "social", "browser": "chrome", "system": "linux"}),
                    ),
                    (
                        LinkedEvent::PasskeyAdded,
                        "account.passkey_added",
                        json!({"browser": "chrome", "system": "linux"}),
                    ),
                ] {
                    driver.take_events();
                    driver
                        .inbound()
                        .add_account_event(
                            sessions.browser.account,
                            SignInEvent::builder()
                                .event(event)
                                .browser(Some("chrome".to_owned()))
                                .system(Some("linux".to_owned()))
                                .build(),
                        )
                        .await?;
                    driver.assert_account_event(
                        kind,
                        "AddAccountEvent",
                        sessions.browser.account,
                        metadata,
                    );
                    for token in [
                        &sessions.browser.bearer,
                        &sessions.cli,
                        &sessions.agent,
                        &sessions.other.bearer,
                    ] {
                        assert!(driver.verify(token).await?.is_some());
                    }
                }
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn setup_link_adds_person_and_refuses_ended_offer() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let session = driver.sign_in("alice").await?;
                let org = Uuid::now_v7();
                driver.create_org(org, OFFERED_ORG).await?;
                let link = driver.create_link(org, Some("alice@example.com")).await?;
                assert_eq!(link.revision, 1);
                assert_eq!(link.expires_at, driver.now() + Duration::from_secs(72 * 3600));
                let code = link.code.as_ref().context("new link has a code")?;
                let renewed = check_setup_renewal(driver, org, link.id).await?;
                assert_eq!(renewed.revision, 5);
                assert!(renewed.code.is_none());
                assert_eq!(renewed.expires_at, driver.now() + Duration::from_secs(3600));
                let view = driver.read_link(code).await?;
                assert_eq!(view, json!({"id": link.id, "revision": 5, "expires_at": driver.time_json(driver.now().timestamp() + 3600)?,
                    "names_address": true, "tenant": {"id": org, "name": OFFERED_ORG, "slug": OFFERED_ORG}, "role": "admin"}));
                for (revision, status, code) in [(1, StatusCode::CONFLICT, "person.setup_link_changed"), (6, StatusCode::NOT_FOUND, "not_found.generic")] {
                    let refused = driver.accept_link(&session, OFFERED_ORG, json!({"setup_link":link.id,"revision":revision})).await?;
                    driver.assert_problem(refused, status, code).await?;
                }
                assert!(driver.people_in(&org.to_string()).await?.is_empty());
                let accepted = driver.accept_link(
                    &session, OFFERED_ORG, json!({"setup_link": link.id, "revision": 5}),
                ).await?;
                driver.assert_join(accepted, &session, (org, "admin")).await?;
                let events: Vec<_> = driver.take_events().into_iter()
                    .filter(|event| event.kind == "person.added" && event.tenant_id == Some(org)).collect();
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].actor.as_ref().context("actor")?.channel, ::lorebay_core::ActorChannel::Web);
                driver.assert_link_ended(code).await?;
                check_code_join(driver, org).await?;
                check_setup_link_refusals(driver, &session, org).await
            }).await
        }

        async fn check_setup_renewal(driver: &Scenario<'_>, org: Uuid, id: Uuid) -> Result<::lorebay_auth::SetupLinkGiven> {
            let mut last = None;
            for (role, extra, revision, changed) in [
                (OrgRole::Member, false, 1, false), (OrgRole::Admin, false, 2, true),
                (OrgRole::Admin, true, 3, true), (OrgRole::Member, true, 4, true),
                (OrgRole::Admin, false, 5, true),
            ] {
                let tx = driver.state().database.begin_write().await?;
                let outcome = ::lorebay_auth::create_setup_link_in_transaction(driver.state(), &tx,
                    NewSetupLink::builder().tenant_id(org).role(role).email(Some(" Alice@EXAMPLE.com ".to_owned()))
                        .offer_changed(extra).lifetime(Duration::from_secs(3600)).build()).await?;
                assert_eq!(outcome.value.id, id);
                assert_eq!(outcome.value.revision, revision);
                assert_eq!(outcome.value.offer_changed, changed);
                let value = outcome.value;
                driver.state().library.finish_write(tx, &outcome.records, outcome.rate_limit_reservation).await?;
                last = Some(value);
            }
            last.context("renewed link")
        }

        async fn check_code_join(driver: &Scenario<'_>, org: Uuid) -> Result<()> {
            let bob = driver.sign_in("bob").await?;
            let link = driver.create_link(org, None).await?;
            let code = link.code.as_ref().context("addressless link code")?;
            let view = driver.read_link(code).await?;
            assert_eq!(
                view,
                json!({"id": link.id, "revision": 1,
                "expires_at": driver.time_json(driver.now().timestamp() + 72 * 3600)?,
                "names_address": false, "tenant": {"id": org, "name": OFFERED_ORG, "slug": OFFERED_ORG}, "role": "member"})
            );
            let accepted = driver
                .accept_link(
                    &bob,
                    OFFERED_ORG,
                    json!({"setup_link": link.id, "revision": 1, "code": code.expose()}),
                )
                .await?;
            driver.assert_join(accepted, &bob, (org, "member")).await?;
            assert_eq!(
                driver
                    .people_view(org)
                    .await?
                    .as_array()
                    .context("people")?
                    .len(),
                2
            );
            driver.assert_link_ended(code).await
        }

        async fn check_setup_link_refusals(
            driver: &Scenario<'_>,
            session: &SessionToken,
            org: Uuid,
        ) -> Result<()> {
            let roster = driver.people_view(org).await?;
            check_setup_link_scope(driver, session, org).await?;
            let link = create_setup_link(
                driver.state(),
                NewSetupLink::builder()
                    .tenant_id(org)
                    .role(OrgRole::Member)
                    .lifetime(Duration::from_secs(1))
                    .build(),
            )
            .await?;
            let code = link.code.as_ref().context("new link code")?;
            driver.set_seconds(driver.now().timestamp() + 2)?;
            driver.assert_link_ended(code).await?;
            let expired = driver
                .accept_link(
                    session,
                    OFFERED_ORG,
                    json!({"setup_link": link.id, "revision": 1, "code": code.expose()}),
                )
                .await?;
            driver
                .assert_problem(expired, StatusCode::CONFLICT, "setup_link.ended")
                .await?;
            let personal = driver.personal_tenant("alice").await?;
            let result = create_setup_link(
                driver.state(),
                NewSetupLink::builder()
                    .tenant_id(Uuid::parse_str(&personal.id)?)
                    .role(OrgRole::Member)
                    .build(),
            )
            .await
            .expect_err("personal namespace is not an org");
            assert_eq!(result.code(), "tenant.personal_namespace");
            let refused = driver
                .accept_link(
                    session,
                    "alice",
                    json!({"setup_link": link.id, "revision": 1, "code": code.expose()}),
                )
                .await?;
            driver
                .assert_problem(refused, StatusCode::CONFLICT, "tenant.personal_namespace")
                .await?;
            assert_eq!(driver.people_view(org).await?, roster);
            Ok(())
        }

        async fn check_setup_link_scope(driver: &Scenario<'_>, session: &SessionToken, org: Uuid) -> Result<()> {
            let other = Uuid::now_v7();
            driver.create_org(other, "other-sweep-org").await?;
            let link = driver.create_link(org, Some("alice@example.com")).await?;
            let code = link.code.as_ref().context("live link code")?;
            let bob = driver.sign_in("bob").await?;
            let wrong = driver.accept_link(&bob, OFFERED_ORG, json!({"setup_link":link.id,"revision":link.revision,"code":code.expose()})).await?;
            driver.assert_problem(wrong, StatusCode::NOT_FOUND, "not_found.generic").await?;
            let before = driver.read_link(code).await?;
            let refused = driver.accept_link(session, "other-sweep-org",
                json!({"setup_link":link.id, "revision":link.revision, "code":code.expose()})).await?;
            driver.assert_problem(refused, StatusCode::NOT_FOUND, "not_found.generic").await?;
            assert!(driver.people_in(&other.to_string()).await?.is_empty());
            assert_eq!(driver.read_link(code).await?, before);
            Ok(())
        }

        #[::tokio::test]
        async fn delete_refuses_future_sign_in_and_accepts_repeated_deletion() -> Result<()> {
            $make(async |port: &$driver| {
                let driver = &Scenario { port };
                let identity = driver.outside_identity("alice").await?;
                let claims = driver.claims("alice", "social").await?;
                for _ in 0..2 {
                    driver.account_store().delete(None, &identity).await?;
                }
                assert!(
                    driver
                        .account_store()
                        .check_password(None, "alice", &Secret::from(TEST_PASSWORD.to_owned()))
                        .await?
                        .is_none()
                );
                assert!(driver.issue(&claims).await.is_err());
                let bob = driver.sign_in("bob").await?;
                assert_eq!(driver.profile(&bob.bearer).await?["username"], "bob");
                Ok(())
            })
            .await
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_scenario_support {
    ($driver:ident, $hosted:literal, $extra:ident) => {
        mod identity_support {
            use ::anyhow::{Context as _, Result};
            use ::axum::body::{Body, to_bytes};
            use ::axum::http::Request;
            use ::axum::http::{Method, StatusCode};
            use ::axum::response::Response;
            use ::base64::Engine as _;
            use ::base64::engine::general_purpose::URL_SAFE_NO_PAD;
            use ::chrono::{DateTime, Utc};
            use ::lorebay_auth::{AccountInbound, OutsideIdentity, Verified};
            use ::lorebay_http::{ApiTime, ClientIp, ListenerKind, TargetNamespace};
            use ::lorebay_messages::{Locale, Value as MessageValue};
            use ::lorebay_types::Secret;
            use ::serde_json::{Value, json};
            use ::serde_json::{from_slice, to_value};
            use ::std::net::SocketAddr;
            use ::std::ops::Deref;
            use ::std::time::{Duration, UNIX_EPOCH};
            use ::typed_builder::TypedBuilder;
            use ::uuid::Uuid;
            $crate::$extra!(imports);
            use super::$driver;

            pub(super) const TEST_PASSWORD: &str = "test-password";
            pub(super) const TEST_ORG: &str = "test-org";
            pub(super) const OFFERED_ORG: &str = "offered-org";
            pub(super) const TOKEN_LIFETIME_SECONDS: i64 = 3600;

            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub struct SessionToken {
                pub bearer: Secret<String>,
                pub account: Uuid,
                pub summary: Value,
            }
            #[derive(Clone, Debug, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            pub(super) struct Scenario<'a> {
                pub port: &'a $driver,
            }
            $crate::$extra!(types);
            impl Deref for Scenario<'_> {
                type Target = $driver;
                fn deref(&self) -> &Self::Target {
                    self.port
                }
            }
            impl Scenario<'_> {
                pub fn inbound(&self) -> AccountInbound {
                    AccountInbound::new(self.state().clone())
                }

                pub fn now(&self) -> DateTime<Utc> {
                    self.state().clock.now().into()
                }

                pub async fn verify(&self, token: &Secret<String>) -> Result<Option<Verified>> {
                    self.state().token_verifier.verify(token).await
                }

                pub async fn request(
                    &self,
                    method: Method,
                    path: &str,
                    body: Value,
                    token: Option<&Secret<String>>,
                ) -> Result<Response> {
                    self.send(
                        method,
                        path,
                        body,
                        RequestHeaders {
                            token,
                            device: (path == "/me/sessions").then_some(DEVICE),
                            ..Default::default()
                        },
                    )
                    .await
                }
                async fn send(
                    &self,
                    method: Method,
                    path: &str,
                    body: Value,
                    headers: RequestHeaders<'_>,
                ) -> Result<Response> {
                    let mut request = Request::builder()
                        .method(method)
                        .uri(path)
                        .extension(ListenerKind::Internal)
                        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
                        .extension(ClientIp([127, 0, 0, 1].into()))
                        .header("content-type", "application/json");
                    if let Some(namespace) = headers.namespace {
                        request = request.extension(TargetNamespace(namespace.to_owned()));
                    }
                    if let Some(device) = headers.device {
                        request = request.header("lorebay-device", device);
                    }
                    if let Some(agent) = headers.agent {
                        request = request.header("lorebay-client-agent", agent);
                    }
                    if let Some(token) = headers.token {
                        request =
                            request.header("authorization", format!("Bearer {}", token.expose()));
                    }
                    self.dispatch(request.body(Body::from(body.to_string()))?)
                        .await
                }
                pub async fn session_request(
                    &self,
                    bearer: &Secret<String>,
                    device: &str,
                ) -> Result<Response> {
                    self.send(
                        Method::POST,
                        "/me/sessions",
                        json!({"method":"hosted"}),
                        RequestHeaders {
                            token: Some(bearer),
                            device: Some(device),
                            agent: Some(CLIENT_AGENT),
                            namespace: None,
                        },
                    )
                    .await
                }

                pub async fn password_session_request(
                    &self,
                    username: &str,
                    password: &str,
                    device: &str,
                    agent: Option<&str>,
                ) -> Result<Response> {
                    self.send(
                        Method::POST,
                        "/me/sessions",
                        json!({"method":"password", "login":username,"password":password}),
                        RequestHeaders { device: Some(device), agent, ..Default::default() },
                    )
                    .await
                }

                pub async fn claims(&self, username: &str, method: &str) -> Result<Value> {
                    let hosted = self.issuer()?;
                    let identity = self
                        .provider_request(
                            "check",
                            json!({"username": username, "password": TEST_PASSWORD}),
                        )
                        .await?;
                    assert!(!identity["subject"].is_null());
                    let mut claims = json!({"iss": hosted.url, "sub": identity["subject"], "aud": AUDIENCE,
            "exp": self.now().timestamp() + TOKEN_LIFETIME_SECONDS, "auth_time": self.now().timestamp(), "email": identity["email"],
            "email_verified": true, "preferred_username": username, "name": username});
                    claims[self.session_claim()] = json!(Uuid::now_v7());
                    claims[self.amr_claim()] = json!([method]);
                    Ok(claims)
                }

                pub async fn sign_in(&self, username: &str) -> Result<SessionToken> {
                    if HOSTED {
                        return self.hosted_sign_in(username, "password", DEVICE).await;
                    }
                    self.local_sign_in(username).await
                }

                pub async fn local_sign_in(&self, username: &str) -> Result<SessionToken> {
                    let response = response_json(
                        self.request(
                            Method::POST,
                            "/me/sessions",
                            json!({"method":"password", "login":username,"password":TEST_PASSWORD}),
                            None,
                        )
                        .await?,
                        StatusCode::CREATED,
                    )
                    .await?;
                    let bearer = Secret::from(
                        response["access_token"]
                            .as_str()
                            .context("missing token")?
                            .to_owned(),
                    );
                    let verified = self
                        .verify(&bearer)
                        .await?
                        .context("local session must verify")?;
                    Ok(SessionToken::builder()
                        .bearer(bearer)
                        .account(Uuid::parse_str(&verified.account)?)
                        .summary(response["session"].clone())
                        .build())
                }

                pub async fn hosted_sign_in(
                    &self,
                    username: &str,
                    method: &str,
                    device: &str,
                ) -> Result<SessionToken> {
                    let claims = self.claims(username, method).await?;
                    let bearer = self.sign_outside(&claims)?;
                    self.record(&bearer, device).await
                }

                pub async fn record(
                    &self,
                    bearer: &Secret<String>,
                    device: &str,
                ) -> Result<SessionToken> {
                    let response = response_json(
                        self.session_request(bearer, device).await?,
                        StatusCode::CREATED,
                    )
                    .await?;
                    let verified = self
                        .verify(bearer)
                        .await?
                        .context("recorded hosted session must verify")?;
                    Ok(SessionToken::builder()
                        .bearer(bearer.clone())
                        .account(Uuid::parse_str(&verified.account)?)
                        .summary(response["session"].clone())
                        .build())
                }

                pub async fn profile(&self, bearer: &Secret<String>) -> Result<Value> {
                    let claims = self.token_claims(bearer)?;
                    self.profile_in(bearer, claims["preferred_username"].as_str())
                        .await
                }

                pub async fn profile_in(
                    &self,
                    bearer: &Secret<String>,
                    namespace: Option<&str>,
                ) -> Result<Value> {
                    response_json(
                        self.send(
                            Method::GET,
                            "/me/profile",
                            Value::Null,
                            RequestHeaders {
                                token: Some(bearer),
                                namespace,
                                ..Default::default()
                            },
                        )
                        .await?,
                        StatusCode::OK,
                    )
                    .await
                }

                pub async fn outside_identity(&self, username: &str) -> Result<OutsideIdentity> {
                    let claims = self.claims(username, "password").await?;
                    Ok(OutsideIdentity::builder()
                        .issuer(self.issuer()?.url.clone())
                        .subject(claims["sub"].as_str().context("missing subject")?)
                        .build())
                }

                pub fn time_json(&self, seconds: i64) -> Result<Value> {
                    Ok(to_value(ApiTime(
                        DateTime::<Utc>::from_timestamp_secs(seconds)
                            .context("invalid fixture time")?,
                    ))?)
                }

                pub async fn assert_problem(
                    &self,
                    response: Response,
                    status: StatusCode,
                    code: &str,
                ) -> Result<Value> {
                    assert_eq!(
                        response.headers()["content-type"],
                        "application/problem+json"
                    );
                    let value = response_json(response, status).await?;
                    assert_eq!(value["code"], code);
                    assert_eq!(value["status"], status.as_u16());
                    assert_eq!(
                        value["exit_code"],
                        if status == StatusCode::UNAUTHORIZED {
                            EXIT_AUTHENTICATION
                        } else if status == StatusCode::NOT_FOUND {
                            EXIT_NOT_FOUND
                        } else {
                            EXIT_FAILURE
                        }
                    );
                    Ok(value)
                }

                pub fn device(&self) -> &'static str {
                    DEVICE
                }

                pub fn token_claims(&self, bearer: &Secret<String>) -> Result<Value> {
                    let payload = bearer
                        .expose()
                        .split('.')
                        .nth(1)
                        .context("missing JWT payload")?;
                    Ok(from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?)
                }

                pub fn sign_claims(
                    &self,
                    bearer: &Secret<String>,
                    claims: &Value,
                ) -> Result<Secret<String>> {
                    if HOSTED {
                        self.sign_outside(claims)
                    } else {
                        self.sign_local(bearer, claims)
                    }
                }

                pub fn set_seconds(&self, seconds: i64) -> Result<()> {
                    self.set_time(UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds)?));
                    Ok(())
                }

                pub fn session_claim(&self) -> &str {
                    &self.state().config.issuers[0].claims.session
                }

                pub fn amr_claim(&self) -> &str {
                    &self.state().config.issuers[0].claims.amr
                }
            }
            $crate::$extra!();

            const HOSTED: bool = $hosted;
            const DEVICE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
            pub(super) const CLIENT_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) Chrome/131.0";
            const AUDIENCE: &str = "identity-conformance";
            const MAX_RESPONSE_BODY_BYTES: usize = 65_536;
            const EXIT_AUTHENTICATION: u8 = 3;
            const EXIT_FAILURE: u8 = 1;
            const EXIT_NOT_FOUND: u8 = 4;

            #[derive(Clone, Debug, Default, TypedBuilder)]
            #[builder(field_defaults(setter(into)))]
            struct RequestHeaders<'a> {
                token: Option<&'a Secret<String>>,
                device: Option<&'a str>,
                agent: Option<&'a str>,
                namespace: Option<&'a str>,
            }

            pub(super) async fn response_json(response: Response, expected: StatusCode) -> Result<Value> {
                let status = response.status();
                let body: Value =
                    from_slice(&to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?)?;
                assert_eq!(status, expected, "{body}");
                Ok(body.get("data").cloned().unwrap_or(body))
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_account_common {
    () => {

        impl Scenario<'_> {
            pub fn assert_profile(
                &self,
                profile: &Value,
                username: &str,
                email: Option<&str>,
            ) -> Result<()> {
                let id = Uuid::parse_str(profile["id"].as_str().context("profile ID")?)?;
                assert_eq!(
                    *profile,
                    json!({"id": id, "name": username, "username": username,
            "username_confirmed": !HOSTED, "email": email, "email_change": null,
            "time_zone": "UTC", "photo": null, "updated_at": self.time_json(self.now().timestamp())?})
                );
                Ok(())
            }

            pub async fn accept_link(
                &self,
                session: &SessionToken,
                namespace: &str,
                input: Value,
            ) -> Result<Response> {
                self.request(
                    Method::POST,
                    &format!("/namespaces/{namespace}/people"),
                    input,
                    Some(&session.bearer),
                )
                .await
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_readonly_support {
    (imports) => {
        use ::lorebay_auth::{AccountStoreError, SETUP_LINK_NOT_OFFERED};
        use ::lorebay_problem::{ExitCodes, Problem};
    };
    (types) => {};
    () => {
        $crate::__identity_account_common!();
        impl Scenario<'_> {
            pub async fn assert_not_offered(&self, response: Response) -> Result<()> {
                let value = self
                    .assert_problem(response, StatusCode::CONFLICT, SETUP_LINK_NOT_OFFERED.code)
                    .await?;
                let problem = Problem::from(AccountStoreError::SetupLinksNotOffered {
                    org: TEST_ORG.to_owned(),
                });
                assert_eq!(value, to_value(problem.document(ExitCodes::Include))?);
                Ok(())
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_account_support {
    (imports) => {
        use ::lorebay_auth::{
            InboundError, NewSetupLink, OrgRole, OutsideAccount, SessionsEnd, SetupLinkGiven,
            SignUpMode, create_setup_link, default_sign_up_policy,
        };
        use ::lorebay_core::{
            CallerError, CliSignInEndReason, Event, Position, RecordRef, Refs, Tenant,
            WriteOperation, WriteScope, read_events,
        };
        use ::tokio::time::{interval, timeout};
    };
    (types) => {
        #[derive(Clone, Debug, TypedBuilder)]
        #[builder(field_defaults(setter(into)))]
        pub struct CredentialSessions {
            pub browser: SessionToken,
            pub cli: Secret<String>,
            pub agent: Secret<String>,
            pub other: SessionToken,
        }
    };
    () => {
        $crate::__identity_account_common!();
        impl Scenario<'_> {
            pub async fn wait_for_events(
                &self,
                minimum: usize,
                matches: impl Fn(&Event) -> bool,
            ) -> Result<Vec<Event>> {
                const WAIT_TIMEOUT: Duration = Duration::from_secs(10);
                const POLL_INTERVAL: Duration = Duration::from_millis(20);
                const READ_LIMIT: u64 = 1000;

                let db = self.state().database.connection();
                let mut poll = interval(POLL_INTERVAL);
                timeout(WAIT_TIMEOUT, async {
                    loop {
                        poll.tick().await;
                        let events = read_events(db, Position::START, READ_LIMIT)
                            .await?
                            .into_iter()
                            .filter(&matches)
                            .collect::<Vec<_>>();
                        if events.len() >= minimum {
                            return Ok(events);
                        }
                    }
                })
                .await
                .context("scenario timed out waiting for committed events")?
            }

            pub async fn people_view(&self, tenant: Uuid) -> Result<Value> {
                let people = self.people_in(&tenant.to_string()).await?;
                Ok(Value::Array(
            people
                .into_iter()
                .map(|person| {
                    json!({
                        "id": person.id, "tenant": person.tenant_id, "username": person.username,
                        "name": person.name, "created_at": person.created_at,
                        "removed_at": person.removed_at, "left": person.left,
                    })
                })
                .collect(),
        ))
            }

            pub fn inbound_with_mode(&self, mode: SignUpMode) -> AccountInbound {
                let mut state = self.state().clone();
                let mut config = state.config.clone();
                config.sign_up = mode;
                state.sign_up_policy = default_sign_up_policy(&config);
                AccountInbound::new(state)
            }

            pub async fn outside_session(&self, outside: &OutsideAccount) -> Result<SessionToken> {
                let mut claims = json!({"iss": outside.issuer, "sub": outside.subject,
            "aud": AUDIENCE, "exp": self.now().timestamp() + TOKEN_LIFETIME_SECONDS,
            "email": outside.email, "email_verified": outside.email_verified,
            "name": outside.name, "preferred_username": outside.username,
            "auth_time": self.now().timestamp()});
                claims[self.session_claim()] = json!(Uuid::now_v7());
                claims[self.amr_claim()] = json!(["password"]);
                let bearer = self.sign_outside(&claims)?;
                self.record(&bearer, DEVICE).await
            }

            pub async fn assert_personal_account(
                &self,
                account: Uuid,
                username: &str,
            ) -> Result<Tenant> {
                let personal = self.personal_tenant(username).await?;
                let people = self.people_in(&personal.id).await?;
                assert_eq!(people.len(), 1);
                assert_eq!(people[0].username, username);
                let tenant_id = Uuid::parse_str(&personal.id)?;
                let person_id = Uuid::parse_str(&people[0].id)?;
                let commits = self.take_records();
                assert_eq!(commits.len(), 1);
                assert_eq!(commits[0].len(), 3);
                for (record, (operation, scope, kind, id)) in commits[0].iter().zip([
                    (
                        WriteOperation::CreateAccount,
                        WriteScope::Account(account.to_string()),
                        "account",
                        account,
                    ),
                    (
                        WriteOperation::CreateTenant,
                        WriteScope::Tenant(personal.id.clone()),
                        "tenant",
                        tenant_id,
                    ),
                    (
                        WriteOperation::AddPerson,
                        WriteScope::Tenant(personal.id.clone()),
                        "person",
                        person_id,
                    ),
                ]) {
                    assert_eq!(record.operation, operation);
                    assert_eq!(record.scope, scope);
                    assert!(record.caller.is_none());
                    assert!(record.space_id.is_none());
                    assert_eq!(
                        record.refs,
                        vec![
                            Refs::builder()
                                .record(Some(RecordRef::builder().kind(kind).id(id).build()))
                                .build()
                        ]
                    );
                }
                Ok(personal)
            }

            pub async fn create_link(
                &self,
                tenant: Uuid,
                email: Option<&str>,
            ) -> Result<SetupLinkGiven> {
                Ok(create_setup_link(
                    self.state(),
                    NewSetupLink::builder()
                        .tenant_id(tenant)
                        .email(email.map(str::to_owned))
                        .role(OrgRole::Member)
                        .build(),
                )
                .await?)
            }

            pub async fn prepare_team(&self) -> Result<()> {
                if self.state().org_tenant.get().is_some() {
                    return Ok(());
                }
                let org = Uuid::now_v7();
                self.create_org(org, TEST_ORG).await?;
                self.state().org_tenant.set(org.to_string())?;
                for username in ["alice", "bob"] {
                    let session = self.sign_in(username).await?;
                    let link = self
                        .create_link(org, Some(&format!("{username}@example.com")))
                        .await?;
                    response_json(
                        self.accept_link(
                            &session,
                            TEST_ORG,
                            json!({"setup_link": link.id, "revision": link.revision}),
                        )
                        .await?,
                        StatusCode::CREATED,
                    )
                    .await?;
                }
                Ok(())
            }

            pub async fn credential_sessions(&self) -> Result<CredentialSessions> {
                self.prepare_team().await?;
                let account = self
                    .account_store()
                    .check_password(None, "alice", &Secret::from(TEST_PASSWORD.to_owned()))
                    .await?
                    .context("alice")?;
                self.set_seconds(self.now().timestamp() + 1)?;
                self.inbound()
                    .delete_account_sessions(
                        Uuid::parse_str(&account)?,
                        None,
                        SessionsEnd::SignedOutElsewhere,
                        self.now(),
                    )
                    .await?;
                let browser = self.sign_in("alice").await?;
                let (cli, agent) = self.credentials("alice").await?;
                let other = self.sign_in("bob").await?;
                Ok(CredentialSessions::builder()
                    .browser(browser)
                    .cli(cli)
                    .agent(agent)
                    .other(other)
                    .build())
            }

            pub async fn read_link(&self, code: &Secret<String>) -> Result<Value> {
                let response = self
                    .request(
                        Method::GET,
                        &format!("/me/setup-links/by-code?code={}", code.expose()),
                        Value::Null,
                        None,
                    )
                    .await?;
                assert_eq!(response.headers()["cache-control"], "no-store");
                response_json(response, StatusCode::OK).await
            }

            pub async fn assert_link_ended(&self, code: &Secret<String>) -> Result<()> {
                let response = self
                    .request(
                        Method::GET,
                        &format!("/me/setup-links/by-code?code={}", code.expose()),
                        Value::Null,
                        None,
                    )
                    .await?;
                self.assert_problem(response, StatusCode::CONFLICT, "setup_link.ended")
                    .await?;
                Ok(())
            }

            pub async fn assert_join(
                &self,
                response: Response,
                session: &SessionToken,
                target: (Uuid, &str),
            ) -> Result<()> {
                let (org, role) = target;
                assert_eq!(response.headers()["cache-control"], "no-store");
                let value = response_json(response, StatusCode::CREATED).await?;
                let profile = self.profile(&session.bearer).await?;
                let people = self.people_in(&org.to_string()).await?;
                let person = people
                    .iter()
                    .find(|person| profile["username"] == person.username)
                    .context("joined person")?;
                assert_eq!(
                    value,
                    json!({"outcome": "done", "person": {"id": person.id, "username": person.username,
            "name": person.name, "role": role, "removed_at": null, "left": null},
            "message": format!("{} is in {OFFERED_ORG}.", person.name),
            "message_code": "person.joined",
            "message_values": {"name": person.name, "org": OFFERED_ORG}})
                );
                assert_eq!(profile["id"], session.account.to_string());
                let roster = response_json(
                    self.request(
                        Method::GET,
                        &format!("/namespaces/{OFFERED_ORG}/people"),
                        Value::Null,
                        Some(&session.bearer),
                    )
                    .await?,
                    StatusCode::OK,
                )
                .await?;
                let mut ordered = people;
                ordered.sort_by(|left, right| {
                    left.name
                        .cmp(&right.name)
                        .then_with(|| left.id.cmp(&right.id))
                });
                let expected: Vec<_> = ordered
                    .iter()
                    .map(|person| {
                        let person_role = if profile["username"] == person.username {
                            role
                        } else {
                            "admin"
                        };
                        let added_at = to_value(ApiTime(
                            DateTime::<Utc>::from_timestamp_millis(person.created_at)
                                .context("invalid person created_at")?,
                        ))?;
                        let mut item = json!({
                            "id": person.id,
                            "username": person.username,
                            "name": person.name,
                            "role": person_role,
                            "added_at": added_at,
                            "removed_at": null,
                            "left": null,
                            "agents": 0,
                            "photo": null,
                        });
                        if role == "admin" {
                            item["space_role_cap"] = Value::Null;
                            item["reach"] = Value::Bool(false);
                            item["takes_ownerless"] = Value::Null;
                        }
                        Ok::<_, anyhow::Error>(item)
                    })
                    .collect::<Result<Vec<_>>>()?;
                assert_eq!(
                    roster,
                    json!({"items": expected, "total": expected.len(), "next_cursor": null})
                );
                let email = profile["email"].as_str().context("hosted profile email")?;
                let by_email = response_json(
                    self.request(
                        Method::GET,
                        &format!("/namespaces/{OFFERED_ORG}/people?find={email}"),
                        Value::Null,
                        Some(&session.bearer),
                    )
                    .await?,
                    StatusCode::OK,
                )
                .await?;
                assert_eq!(by_email, json!({"items": [], "total": 0, "next_cursor": null}));
                Ok(())
            }

            pub async fn check_invite_only_policy(&self) -> Result<()> {
                let org = Uuid::now_v7();
                self.create_org(org, "invite-org").await?;
                let link = self.create_link(org, Some("invited@example.com")).await?;
                let policy = self.inbound_with_mode(SignUpMode::InviteOnly);
                policy
                    .get_sign_up_policy("invited@example.com", None)
                    .await?;
                let outside = self
                    .provider_account("invited", "invited@example.com")
                    .await?;
                policy.ensure_account(outside).await?;
                let addressless = create_setup_link(
                    self.state(),
                    NewSetupLink::builder()
                        .tenant_id(org)
                        .role(OrgRole::Member)
                        .build(),
                )
                .await?;
                policy
                    .get_sign_up_policy("code-only@example.com", addressless.code.as_ref())
                    .await?;
                let outside = self
                    .provider_account("code-only", "code-only@example.com")
                    .await?;
                self.take_records();
                assert!(matches!(
                    policy.ensure_account(outside).await,
                    Err(InboundError::SignUpNotAllowed)
                ));
                assert!(self.take_records().is_empty());
                assert!(link.code.is_some());
                Ok(())
            }

            pub async fn assert_cli_ended(
                &self,
                bearer: &Secret<String>,
                expected_reason: CliSignInEndReason,
            ) -> Result<()> {
                let error = self
                    .verify(bearer)
                    .await
                    .err()
                    .context("ended CLI sign-in must be a typed refusal")?;
                let Some(CallerError::CliSignInEnded { reason, idle, .. }) =
                    error.downcast_ref::<CallerError>()
                else {
                    anyhow::bail!("expected an ended CLI sign-in, got {error}");
                };
                assert_eq!(*reason, expected_reason);
                let idle = MessageValue::Duration(*idle)
                    .render(&Locale::ENGLISH)
                    .context("CLI idle duration")?;
                let unused = format!("ended after {idle} unused");
                let response = self
                    .request(Method::GET, "/me/profile", Value::Null, Some(bearer))
                    .await?;
                let body = self
                    .assert_problem(response, StatusCode::UNAUTHORIZED, "cli_sign_in.ended")
                    .await?;
                assert!(
                    body["detail"]
                        .as_str()
                        .is_some_and(|detail| detail.contains(match expected_reason {
                            CliSignInEndReason::Expired => "ended because its refresh token expired",
                            CliSignInEndReason::Recovered => "ended because your password was reset from a recovery link",
                            CliSignInEndReason::RefreshReused => "ended because its refresh token was reused",
                            CliSignInEndReason::Removed => "ended because you were removed from this org",
                            CliSignInEndReason::Reset => "ended because your sign-in was reset",
                            CliSignInEndReason::Restored => "was put back to an earlier time",
                            CliSignInEndReason::SignedOut => "was signed out",
                            CliSignInEndReason::SignedOutElsewhere => "was signed out everywhere else",
                            CliSignInEndReason::Unused => &unused,
                        })),
                    "{body}"
                );
                Ok(())
            }

            $crate::__identity_lifecycle_support!();
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __identity_lifecycle_support {
    () => {

        pub async fn provider_account(
            &self,
            username: &str,
            email: &str,
        ) -> Result<OutsideAccount> {
            let value = self
                .provider_request(
                    "create",
                    json!({"username": username,
            "email": email, "password": TEST_PASSWORD}),
                )
                .await?;
            Ok(OutsideAccount::builder()
                .issuer(self.issuer()?.url.clone())
                .subject(value["subject"].as_str().context("missing subject")?)
                .email(Some(email.to_owned()))
                .email_verified(true)
                .username(Some(username.to_owned()))
                .name(Some(username.to_owned()))
                .build())
        }

        pub fn assert_account_event(
            &self,
            kind: &str,
            operation: &str,
            account: Uuid,
            metadata: Value,
        ) -> Uuid {
            let events: Vec<_> = self
                .take_events()
                .into_iter()
                .filter(|event| event.kind.starts_with("account."))
                .collect();
            assert_eq!(events.len(), 1, "one account event per successful hook");
            let event = &events[0];
            assert_eq!(event.kind, kind);
            assert_eq!(event.schema_version, 1);
            assert_eq!(event.operation, operation);
            assert_eq!(event.account_id, Some(account));
            assert!(event.tenant_id.is_none());
            assert_eq!(event.occurred_at, self.now());
            assert_eq!(json!(event.metadata), metadata);
            assert_eq!(event.id.get_version_num(), 7);
            assert!(event.actor.is_none());
            assert!(event.recipients.is_empty());
            assert!(event.states.is_none());
            assert_eq!(event.refs, Refs::default());
            assert_ne!(event.position, Position::START);
            event.id
        }

        pub async fn assert_ended(&self, bearer: &Secret<String>) -> Result<()> {
            let error = self
                .verify(bearer)
                .await
                .err()
                .context("ended browser session must be a typed refusal")?;
            assert!(
                matches!(
                    error.downcast_ref::<CallerError>(),
                    Some(CallerError::SessionEnded)
                ),
                "{error}"
            );
            Ok(())
        }
    };
}
