use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountFeature, AccountFlow, AccountStore, AccountStoreCapabilities, FlowMode, NewAccount,
    RefusingAccounts,
};
use lorebay_core::{
    AllowAll, Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, StoreAsk, WriteAsk,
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
    for (on, surface, provides, many_orgs, create_org) in [
        (
            false,
            Some(Surface("host_orgs")),
            vec![Capability::ManyOrgs, Capability::CreateOrg],
            true,
            false,
        ),
        (
            true,
            Some(Surface("host_orgs")),
            vec![Capability::ManyOrgs, Capability::CreateOrg],
            true,
            true,
        ),
        (false, None, vec![Capability::CreateOrg], false, true),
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
        let router = Server::builder(fixture.config.clone())
            .account_store(Arc::new(Accounts))
            .entitlements(Arc::new(ShownLimits))
            .release(&[Surface("host_orgs")])
            .routes(vec![route])
            .build()
            .await
            .unwrap();
        let response = router
            .oneshot(
                Request::get("/api/v1/discovery")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["capabilities"],
            json!({
                "sign_up":"closed", "account":["password","recovery","email_change","email_verified","second_step","username_change"],
                "flow_modes":{"sign_up":"run","recovery":"hosted","email_change":"run","social_sign_in":"run","session_token":"run"},
                "sign_in_methods":{"password":false,"oidc":[],"email_link":false,"device_code":false},
                "bot_check":null, "notifier_channels":[], "many_orgs":many_orgs,
                "create_org":create_org, "org_join_prompt":false, "limits_shown":true,
                "preview_kinds":[], "search_ranking":false
            })
        );
        fixture.close().await;
    }
}

struct Accounts;

impl AccountStore for Accounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        AccountStoreCapabilities {
            features: vec![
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

    fn flow_mode(&self, flow: AccountFlow) -> FlowMode {
        if flow == AccountFlow::Recovery {
            FlowMode::Hosted
        } else {
            FlowMode::Run
        }
    }

    fn change_email<'a>(&'a self, account: &'a str, email: &'a str) -> BoxFuture<'a, Result<()>> {
        RefusingAccounts.change_email(account, email)
    }

    fn check_password<'a>(
        &'a self,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        RefusingAccounts.check_password(username, password)
    }

    fn create(&self, account: NewAccount) -> BoxFuture<'_, Result<String>> {
        RefusingAccounts.create(account)
    }

    fn delete<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Result<()>> {
        RefusingAccounts.delete(account)
    }

    fn set_password<'a>(
        &'a self,
        account: &'a str,
        password: Secret<String>,
    ) -> BoxFuture<'a, Result<()>> {
        RefusingAccounts.set_password(account, password)
    }

    fn start_recovery<'a>(&'a self, email: &'a str) -> BoxFuture<'a, Result<()>> {
        RefusingAccounts.start_recovery(email)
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
