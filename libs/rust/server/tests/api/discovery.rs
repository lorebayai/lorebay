use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountFeature, AccountFlow, AccountStore, AccountStoreCapabilities, ConfiguredSignUp,
    FlowMode, NewAccount, NoAccounts, OutsideIdentity, SecondStep, SignUpMode,
    default_sign_in_methods,
};
use lorebay_core::{
    AllowAll, Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject,
    Preview, StoreAsk, WriteAsk,
};
use lorebay_server::{Capability, HostRoute, Listener, Server};
use lorebay_types::{Secret, Surface};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use crate::helpers::Fixture;

#[tokio::test]
async fn get_discovery_publishes_the_wired_adapters_capabilities() {
    for (on, surface, provides, many_orgs, create_org, sign_up) in [
        (
            false,
            Some(Surface("host_orgs")),
            vec![Capability::ManyOrgs, Capability::CreateOrg],
            true,
            false,
            Some("invite_only"),
        ),
        (
            true,
            Some(Surface("host_orgs")),
            vec![Capability::ManyOrgs, Capability::CreateOrg],
            true,
            true,
            Some("allowlist"),
        ),
        (false, None, vec![Capability::CreateOrg], false, true, None),
    ] {
        let mut fixture = Fixture::new().await;
        fixture.config.release.insert("host_orgs".into(), on);
        let route = HostRoute::builder()
            .listener(Listener::Public)
            .path("/v1/orgs")
            .surface(surface)
            .provides(provides)
            .router(Router::new())
            .build();
        let mut builder = Server::builder(fixture.config.clone())
            .sign_in_methods(default_sign_in_methods(&fixture.config.identity))
            .edition("example")
            .entitlements(Arc::new(ShownLimits))
            .release(&[Surface("host_orgs")])
            .routes(vec![route]);
        if sign_up != Some("invite_only") {
            let allowlist = ConfiguredSignUp::builder().mode(SignUpMode::Allowlist);
            builder = builder.sign_up_policy(Arc::new(allowlist.build()));
        }
        if sign_up.is_some() {
            builder = builder.account_store(Arc::new(Accounts));
        }
        let (account, flow_modes) = account_capabilities(sign_up.is_some());
        let answer = read_discovery(builder.build().await.unwrap()).await;
        assert_eq!(
            json!([answer["edition"], answer["capabilities"]]),
            json!(["example", {
                "sign_up":sign_up, "account":account, "flow_modes":flow_modes,
                "sign_in_methods":{"password":true,"oidc":[],"email_link":false,"device_code":true},
                "bot_check":null, "notifier_channels":[], "many_orgs":many_orgs,
                "create_org":create_org, "org_join_prompt":false, "limits_shown":true,
                "preview_kinds":[], "search_ranking":false
            }])
        );
        fixture.close().await;
    }
}

fn account_capabilities(has_store: bool) -> (Value, Value) {
    if !has_store {
        return (
            json!([]),
            json!({"sign_up":null,"recovery":null,"email_change":null,"social_sign_in":null,"session_token":null}),
        );
    }
    (
        json!([
            "password",
            "recovery",
            "email_change",
            "email_verified",
            "second_step",
            "username_change"
        ]),
        json!({"sign_up":"run","recovery":"hosted","email_change":"run","social_sign_in":null,"session_token":"run"}),
    )
}

async fn read_discovery(router: Router) -> Value {
    let request = Request::get("/api/v1/discovery").body(Body::empty());
    let response = router.oneshot(request.unwrap()).await.unwrap();
    assert_eq!(response.status(), 200);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

struct Accounts;

impl AccountStore for Accounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        AccountStoreCapabilities {
            features: vec![
                AccountFeature::SetupLinks,
                AccountFeature::UsernameChange,
                AccountFeature::Recovery,
                AccountFeature::EmailVerified,
                AccountFeature::SignUp,
                AccountFeature::Password,
                AccountFeature::SecondStep,
                AccountFeature::EmailChange,
                AccountFeature::Recovery,
            ],
        }
    }

    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode> {
        match flow {
            AccountFlow::Recovery => Some(FlowMode::Hosted),
            AccountFlow::SocialSignIn => None,
            _ => Some(FlowMode::Run),
        }
    }

    fn change_email<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: &'a str,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        NoAccounts.change_email(credential, account, email)
    }

    fn check_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        NoAccounts.check_password(credential, username, password)
    }

    fn create<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        NoAccounts.create(credential, account)
    }

    fn delete<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        NoAccounts.delete(credential, identity)
    }

    fn second_step<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: &'a str,
        session: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        NoAccounts.second_step(credential, account, session)
    }

    fn set_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: &'a str,
        password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>> {
        NoAccounts.set_password(credential, account, password)
    }

    fn start_recovery<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        NoAccounts.start_recovery(credential, email)
    }
}

struct ShownLimits;

impl Entitlements for ShownLimits {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Entitlements::allow(&AllowAll, transaction, ask)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: true,
            operations: &[],
        }
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        AllowAll.preview(connection, ask)
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(transaction, store_id, size)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(transaction, freed)
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTimeUtc,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(connection, tenant_id, at)
    }
}
