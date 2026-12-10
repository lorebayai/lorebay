/// Expands AccountStore scenarios using the read-only or hosted profile and an async driver factory.
#[macro_export]
macro_rules! conformance_account_store {
    ($make:ident, $driver:ident) => {
        mod account_store_conformance {
            use super::{$driver, $make};
            $crate::__account_shared_scenarios!($make, $driver, false);
            $crate::__account_read_only_scenario!($make, $driver);
        }
    };
    ($make:ident, $driver:ident, hosted) => {
        mod account_store_conformance {
            use super::{$driver, $make};
            $crate::__account_shared_scenarios!($make, $driver, true);
            $crate::__account_hosted_scenarios!($make, $driver);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_shared_scenarios {
    ($make:ident, $driver:ident, $hosted:literal) => {
        use ::anyhow::{Context as _, Result};
        use ::lorebay_auth::{AccountFeature, AccountFlow, FlowMode, SecondStep};
        use ::lorebay_types::Secret;
        use ::serde_json::json;
        use ::uuid::Uuid;

        #[::tokio::test]
        async fn check_password_names_matching_account() -> Result<()> {
            $make(async |driver: &$driver| {
                let password = Secret::from("test-password".to_owned());
                let account = driver
                    .store
                    .check_password(None, "alice", &password)
                    .await?
                    .context("known account")?;
                assert_eq!(
                    driver
                        .store
                        .check_password(None, "alice", &password)
                        .await?,
                    Some(account.clone())
                );
                assert!(
                    driver
                        .store
                        .check_password(None, "alice", &Secret::from("wrong-password".to_owned()))
                        .await?
                        .is_none()
                );
                assert!(
                    driver
                        .store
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
                        .store
                        .second_step(
                            None,
                            &account,
                            alice.summary["id"].as_str().context("session ID")?
                        )
                        .await?,
                    SecondStep::Off
                );
                assert_capabilities(driver);
                Ok(())
            })
            .await
        }
        fn assert_capabilities(driver: &$driver) {
            for flow in [
                AccountFlow::EmailChange,
                AccountFlow::Recovery,
                AccountFlow::SessionToken,
                AccountFlow::SignUp,
                AccountFlow::SocialSignIn,
            ] {
                assert_eq!(
                    driver.store.flow_mode(flow),
                    $hosted.then_some(FlowMode::Hosted)
                );
            }
            let expected = if $hosted {
                vec![
                    AccountFeature::SignUp,
                    AccountFeature::Password,
                    AccountFeature::Recovery,
                    AccountFeature::EmailChange,
                    AccountFeature::EmailVerified,
                    AccountFeature::UsernameChange,
                    AccountFeature::SetupLinks,
                ]
            } else {
                vec![AccountFeature::Password]
            };
            assert_eq!(driver.store.capabilities().features, expected);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_read_only_scenario {
    ($make:ident, $driver:ident) => {
        use ::axum::http::Method;
        use ::lorebay_auth::NewAccount;
        use ::lorebay_auth::{NewSetupLink, OrgRole, SetupLinkError, create_setup_link};
        use ::lorebay_types::Unsupported;
        use ::serde_json::Value;

        #[::tokio::test]
        async fn account_store_refuses_unoffered_flows() -> Result<()> {
            $make(async |driver: &$driver| {
                let session = driver.sign_in("alice").await?;
                let account = session.account.to_string();
                let before = driver.profile(&session.bearer).await?;
                let identity = ::lorebay_auth::OutsideIdentity::builder().issuer("test-users").subject("alice").build();
                let results = vec![
                    driver.store.create(None, NewAccount::builder().username("new-person").email(None).password(None).build()).await.map(|_| ()),
                    driver.store.change_email(None, &account, "changed@example.com").await,
                    driver.store.set_password(None, &account, Secret::from("replacement".to_owned())).await,
                    driver.store.start_recovery(None, "alice@example.com").await,
                    driver.store.delete(None, &identity).await,
                ];
                for result in results { assert!(result.expect_err("read-only store refuses mutation").is::<Unsupported>()); }
                let org = Uuid::parse_str(driver.harness.state.org_tenant.get().context("bootstrap org")?)?;
                assert!(matches!(create_setup_link(&driver.harness.state, NewSetupLink::builder().tenant_id(org).role(OrgRole::Member).build()).await,
                    Err(SetupLinkError::NotOffered { org }) if org == "test-org"));
                let read = driver.request(Method::GET, "/me/setup-links/by-code?code=unused", Value::Null, None).await?;
                driver.assert_not_offered(read).await?;
                let accept = driver.accept_link(&session, "test-org", json!({"setup_link": Uuid::now_v7(), "revision": 1})).await?;
                driver.assert_not_offered(accept).await?;
                let again = driver.sign_in("alice").await?;
                assert_eq!(driver.profile(&again.bearer).await?, before);
                Ok(())
            }).await
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __account_hosted_scenarios {
    ($make:ident, $driver:ident) => {
        use super::SessionToken;
        use ::axum::http::StatusCode;
        use ::lorebay_auth::{
            InboundError, LinkedEvent, NewSetupLink, OrgRole, SessionsEnd, SignInEvent, SignUpMode,
            create_setup_link,
        };
        use ::std::time::Duration;

        #[::tokio::test]
        async fn ensure_account_reuses_identity_and_personal_namespace() -> Result<()> {
            $make(async |driver: &$driver| {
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
                    driver.harness.personal_tenant("preferred-person").await?.id,
                    personal.id
                );
                driver.harness.take_records();
                let mut linked = outside.clone();
                linked.subject = "second-provider-identity".to_owned();
                assert_eq!(inbound.ensure_account(linked).await?, account);
                assert!(driver.harness.take_records().is_empty());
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

        async fn check_username_suggestions(driver: &$driver) -> Result<()> {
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
                driver.harness.take_records();
            }
            Ok(())
        }

        async fn check_sign_up_refusals(
            driver: &$driver,
            existing: &::lorebay_auth::OutsideAccount,
        ) -> Result<()> {
            let mut outside = driver
                .provider_account("refused", "refused@example.com")
                .await?;
            driver.harness.take_records();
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
            assert!(driver.harness.take_records().is_empty());
            driver.check_invite_only_policy().await?;
            assert_eq!(
                driver.inbound().ensure_account(existing.clone()).await?,
                driver.outside_session(existing).await?.account
            );
            Ok(())
        }

        #[::tokio::test]
        async fn change_account_email_updates_verified_profile() -> Result<()> {
            $make(async |driver: &$driver| {
                let session = driver.sign_in("alice").await?;
                let other = driver.sign_in("bob").await?;
                let unchanged = driver.profile(&other.bearer).await?;
                driver.events.take();
                driver
                    .store
                    .change_email(None, &session.account.to_string(), "new@example.com")
                    .await?;
                driver.assert_profile(
                    &driver.profile(&session.bearer).await?,
                    "alice",
                    Some("new@example.com"),
                )?;
                driver.assert_account_event(
                    "account.email_changed",
                    "ChangeProfile",
                    session.account,
                    json!({}),
                );
                driver
                    .inbound()
                    .change_account_email(session.account, "new@example.com", driver.now())
                    .await?;
                assert!(driver.events.take().is_empty());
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
                assert!(driver.events.take().is_empty());
                assert!(
                    driver
                        .issuer()?
                        .issuer
                        .credentials
                        .requests()
                        .iter()
                        .any(|request| request == "change_email")
                );
                Ok(())
            })
            .await
        }

        #[::tokio::test]
        async fn recover_account_replaces_credential_and_ends_sessions() -> Result<()> {
            $make(async |driver: &$driver| {
                let sessions = driver.credential_sessions().await?;
                check_recovery_credentials(driver, sessions.browser.account).await?;
                driver.events.take();
                let ended = driver
                    .inbound()
                    .delete_account_sessions(
                        sessions.browser.account,
                        None,
                        SessionsEnd::PasswordRecovered,
                    )
                    .await?;
                assert_eq!(
                    ended.sessions,
                    vec![Uuid::parse_str(
                        sessions.browser.summary["id"].as_str().context("session")?
                    )?]
                );
                let (kind, metadata, ends_cli) = session_end_event(&SessionsEnd::PasswordRecovered);
                assert_eq!(ended.cli_sign_ins, u64::from(ends_cli));
                driver.assert_ended(&sessions.browser.bearer).await?;
                driver.assert_cli_unauthorized(&sessions.cli).await?;
                assert!(driver.verify(&sessions.agent).await?.is_some());
                assert!(driver.verify(&sessions.other.bearer).await?.is_some());
                driver.assert_account_event(
                    kind,
                    "DeleteSession",
                    sessions.browser.account,
                    metadata,
                );
                assert_provider_requests(
                    driver,
                    &["create", "check", "set_password", "start_recovery"],
                )?;
                Ok(())
            })
            .await
        }

        async fn check_recovery_credentials(
            driver: &$driver,
            account: Uuid,
        ) -> Result<()> {
            driver
                .store
                .start_recovery(None, "alice@example.com")
                .await?;
            driver
                .store
                .set_password(
                    None,
                    &account.to_string(),
                    Secret::from("recovered-password".to_owned()),
                )
                .await?;
            assert!(
                driver
                    .store
                    .check_password(None, "alice", &Secret::from("test-password".to_owned()))
                    .await?
                    .is_none()
            );
            assert_eq!(
                driver
                    .store
                    .check_password(
                        None,
                        "alice",
                        &Secret::from("recovered-password".to_owned())
                    )
                    .await?,
                Some(account.to_string())
            );
            Ok(())
        }

        #[::tokio::test]
        async fn delete_account_sessions_obeys_reason_and_exception() -> Result<()> {
            $make(async |driver: &$driver| {
                for reason in [
                    SessionsEnd::IdentityUnlinked {
                        provider: "social".to_owned(),
                    },
                    SessionsEnd::PasskeyRemoved,
                    SessionsEnd::PasswordChanged,
                    SessionsEnd::PasswordRecovered,
                    SessionsEnd::SignedOutElsewhere,
                ] {
                    check_session_end(driver, reason).await?;
                }
                Ok(())
            })
            .await
        }

        async fn check_session_end(driver: &$driver, reason: SessionsEnd) -> Result<()> {
            driver.set_seconds(driver.now().timestamp() + 1)?;
            let sessions = driver.credential_sessions().await?;
            let social = driver
                .hosted_sign_in("alice", "social", driver.device())
                .await?;
            let passkey = driver
                .hosted_sign_in("alice", "passkey", driver.device())
                .await?;
            let keep =
                Uuid::parse_str(sessions.browser.summary["id"].as_str().context("session")?)?;
            let except = matches!(reason, SessionsEnd::PasswordChanged).then_some(keep);
            let (kind, metadata, ends_cli) = session_end_event(&reason);
            driver.events.take();
            let ended = driver
                .inbound()
                .delete_account_sessions(sessions.browser.account, except, reason.clone())
                .await?;
            let mut expected = Vec::new();
            for session in [&sessions.browser, &social, &passkey] {
                let should_end = match &reason {
                    SessionsEnd::IdentityUnlinked { provider } => {
                        session.summary["method"] == *provider
                    }
                    SessionsEnd::PasskeyRemoved => session.summary["method"] == "passkey",
                    SessionsEnd::PasswordChanged => session.summary["id"] != keep.to_string(),
                    SessionsEnd::PasswordRecovered | SessionsEnd::SignedOutElsewhere => true,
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
            let mut actual = ended.sessions;
            actual.sort();
            assert_eq!(actual, expected);
            assert_eq!(ended.cli_sign_ins, u64::from(ends_cli));
            if ends_cli {
                driver.assert_cli_unauthorized(&sessions.cli).await?;
            } else {
                assert!(driver.verify(&sessions.cli).await?.is_some());
            }
            assert!(driver.verify(&sessions.agent).await?.is_some());
            assert!(driver.verify(&sessions.other.bearer).await?.is_some());
            driver.assert_account_event(kind, "DeleteSession", sessions.browser.account, metadata);
            Ok(())
        }

        fn session_end_event(reason: &SessionsEnd) -> (&'static str, ::serde_json::Value, bool) {
            match reason {
                SessionsEnd::IdentityUnlinked { .. } => (
                    "account.identity_unlinked",
                    json!({"provider": "social"}),
                    false,
                ),
                SessionsEnd::PasskeyRemoved => ("account.passkey_removed", json!({}), false),
                SessionsEnd::PasswordChanged => ("account.password_changed", json!({}), false),
                SessionsEnd::PasswordRecovered => {
                    ("account.password_changed", json!({"via": "recovery"}), true)
                }
                SessionsEnd::SignedOutElsewhere => {
                    ("account.signed_out_elsewhere", json!({}), true)
                }
            }
        }

        fn assert_provider_requests(driver: &$driver, expected: &[&str]) -> Result<()> {
            let requests = driver.issuer()?.issuer.credentials.requests();
            for action in expected {
                assert!(requests.iter().any(|request| request == action));
            }
            Ok(())
        }

        #[::tokio::test]
        async fn add_account_event_keeps_sessions_live() -> Result<()> {
            $make(async |driver: &$driver| {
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
                    driver.events.take();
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
            $make(async |driver: &$driver| {
                let session = driver.sign_in("alice").await?;
                let org = Uuid::now_v7();
                driver.harness.create_org(org, "offered-org").await?;
                let link = driver.create_link(org, Some("alice@example.com")).await?;
                assert_eq!(link.revision, 1);
                assert_eq!(link.expires_at, driver.now() + Duration::from_secs(72 * 3600));
                let code = link.code.as_ref().context("new link has a code")?;
                let renewed = create_setup_link(&driver.harness.state, NewSetupLink::builder().tenant_id(org)
                    .email(Some("alice@example.com".to_owned())).role(OrgRole::Admin).offer_changed(true)
                    .lifetime(Duration::from_secs(3600)).build()).await?;
                assert_eq!(renewed.id, link.id);
                assert_eq!(renewed.revision, 2);
                assert!(renewed.code.is_none());
                assert_eq!(renewed.expires_at, driver.now() + Duration::from_secs(3600));
                let view = driver.read_link(code).await?;
                assert_eq!(view, json!({"id": link.id, "revision": 2, "expires_at": driver.time_json(driver.now().timestamp() + 3600)?,
                    "names_address": true, "tenant": {"id": org, "name": "offered-org", "slug": "offered-org"}, "role": "admin"}));
                let old = driver.accept_link(&session, "offered-org", json!({"setup_link": link.id, "revision": 1})).await?;
                driver.assert_problem(old, StatusCode::CONFLICT, "person.setup_link_changed").await?;
                assert!(driver.harness.people_in(&org.to_string()).await?.is_empty());
                let accepted = driver.accept_link(&session, "offered-org", json!({"setup_link": link.id, "revision": 2})).await?;
                driver.assert_join(accepted, &session, (org, "admin")).await?;
                driver.assert_link_ended(code).await?;
                check_code_join(driver, org).await?;
                check_setup_link_refusals(driver, &session, org).await
            }).await
        }

        async fn check_code_join(driver: &$driver, org: Uuid) -> Result<()> {
            let bob = driver.sign_in("bob").await?;
            let link = driver.create_link(org, None).await?;
            let code = link.code.as_ref().context("addressless link code")?;
            let view = driver.read_link(code).await?;
            assert_eq!(
                view,
                json!({"id": link.id, "revision": 1,
                "expires_at": driver.time_json(driver.now().timestamp() + 72 * 3600)?,
                "names_address": false, "tenant": {"id": org, "name": "offered-org", "slug": "offered-org"}, "role": "member"})
            );
            let accepted = driver
                .accept_link(
                    &bob,
                    "offered-org",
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
            driver: &$driver,
            session: &SessionToken,
            org: Uuid,
        ) -> Result<()> {
            let roster = driver.people_view(org).await?;
            let link = create_setup_link(
                &driver.harness.state,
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
                    "offered-org",
                    json!({"setup_link": link.id, "revision": 1, "code": code.expose()}),
                )
                .await?;
            driver
                .assert_problem(expired, StatusCode::CONFLICT, "setup_link.ended")
                .await?;
            let personal = driver.harness.personal_tenant("alice").await?;
            let result = create_setup_link(
                &driver.harness.state,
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

        #[::tokio::test]
        async fn delete_refuses_future_sign_in_and_accepts_repeated_deletion() -> Result<()> {
            $make(async |driver: &$driver| {
                let identity = driver.outside_identity("alice").await?;
                let hosted = driver.issuer()?;
                let claims = driver.claims("alice", "social").await?;
                let before = hosted
                    .issuer
                    .credentials
                    .requests()
                    .iter()
                    .filter(|request| request.as_str() == "delete")
                    .count();
                for _ in 0..2 {
                    driver.store.delete(None, &identity).await?;
                }
                let after = hosted
                    .issuer
                    .credentials
                    .requests()
                    .iter()
                    .filter(|request| request.as_str() == "delete")
                    .count();
                assert_eq!(after - before, 2);
                assert!(
                    driver
                        .store
                        .check_password(None, "alice", &Secret::from("test-password".to_owned()))
                        .await?
                        .is_none()
                );
                assert!(hosted.issuer.issue(&hosted.key, &claims).await.is_err());
                let bob = driver.sign_in("bob").await?;
                assert_eq!(driver.profile(&bob.bearer).await?["username"], "bob");
                Ok(())
            })
            .await
        }
    };
}
