use lorebay_core::StorageOrigin;
use std::str::from_utf8;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::{
    AccountChangeError, AccountFeature, AccountFlow, AccountStore, AccountStoreCapabilities,
    ConfiguredSignUp, EmailChange, EmailChangeReason, EndedCounts, FlowMode, NewAccount,
    OutsideIdentity, PasswordChangeReason, SecondStep, SignUpMode, WaysToSignIn,
    default_sign_in_methods,
};
use lorebay_core::{
    AllowAll, Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject,
    Preview, Refusal, RefusalKind, SpaceVisibility, StoreAsk, WriteAsk, WriteOperation,
    WriteSubject, count_private_spaces,
};
use lorebay_http::IdempotencyKey;
use lorebay_mcp::McpTool;
use lorebay_server::{Capability, HostExtension, HostRoute, Listener, Server};
use lorebay_types::{Secret, Surface, Unsupported};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use crate::helpers::{Fixture, verbatim};

#[tokio::test]
async fn get_discovery_shows_effective_limits_in_canonical_units() {
    let fixture = Fixture::new().await;
    let texts = json!({"title":100,"note":21000,"knowledge_entry":51000,"rules":11000,
            "advanced":{"name":101,"about":121,"summary":501,"suggestion":1999,"reason":2001,
                "brief":4001,"comment":5001,"personal_context":2001,"knowledge_path":201,
                "link":{"address":"1024B","detail":"256B"},"passage":301,"unit":33,
                "search":201,"cut":{"label":61}}});
    let mut config: lorebay_server::ServerConfig = serde_json::from_value(json!({
        "sign_in":{"password_min_length":16,"advanced":{"password_max_length":160,"step":"1200s"}},
        "tasks":{"claim_lease":"180s","done_shown_for":"14d"},
        "requests":{"undo":"20s"}, "history":{"catch_up":"21d","advanced":{"write_replay":"60d"}},
        "agents":{"disconnect_unused_after":"60d","advanced":{"hook":{
            "reminder_every":"600s","pause_after_failure":"15s","refresh_every":"300s"
        }}},
        "spaces":{"advanced":{"home_widgets":25,"home_pins":50}},
        "files":{"largest_file":"1000000B","export_ready_for":"24h","advanced":{
            "part_size":"16MiB","scanned_text":"128000B"
        }},
        "live":{"advanced":{"viewer_shown_for":"45s","spaces_followed":50}},
        "capacity":{"request_timeout":"60000ms"},
        "texts":texts
    }))
    .unwrap();
    config.database_url.clone_from(&fixture.config.database_url);
    config
        .data_directory
        .clone_from(&fixture.config.data_directory);
    config.identity.clone_from(&fixture.config.identity);
    let router = Server::builder(config).build().await.unwrap();
    let answer = get_json(&router, "/api/v1/discovery").await;
    let texts = json!({"title":100,"note":21000,"knowledge_entry":51000,"rules":11000,
                "name":101,"about":121,"summary":501,"suggestion":1999,"reason":2001,
                "brief":4001,"comment":5001,"personal_context":2001,"knowledge_path":201,
                "link":{"address":"1KiB","detail":"256B"},"passage":301,"unit":33,
                "search":201,"cut":{"title":100,"label":61}});
    assert_eq!(
        answer["limits"],
        json!({
            "password_min_length":16,"password_max_length":160,"step":"20m",
            "claim_lease":"3m","undo":"20s","done_shown_for":"14d","catch_up":"21d",
            "disconnect_unused_after":"60d","home_widgets":25,"home_pins":50,
            "largest_file":"1MB","largest_preview":"1MB","inline_upload":"1MB",
            "part_size":"16MiB","scanned_text":"125KiB","export_ready_for":"24h","write_replay":"60d",
            "viewer_shown_for":"45s","spaces_followed":50,"request_timeout":"1m",
            "hook":{"reminder_every":"10m","pause_after_failure":"15s","refresh_every":"5m"},
            "texts":texts
        })
    );
    fixture.close().await;
}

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
            .account_store(Arc::new(Accounts(sign_up.map(|_| FlowMode::Run))))
            .sign_in_methods(default_sign_in_methods())
            .edition("example")
            .entitlements(Arc::new(ShownLimits::default()))
            .release(&[Surface("host_orgs")])
            .routes(vec![route]);
        if sign_up != Some("invite_only") {
            let policy = ConfiguredSignUp::builder().mode(SignUpMode::Allowlist);
            builder = builder.sign_up_policy(Arc::new(policy.build()));
        }
        let router = builder.build().await.unwrap();
        let request = Request::get("/api/v1/discovery").body(Body::empty());
        let response = router.oneshot(request.unwrap()).await.unwrap();
        assert_eq!(response.status(), 200);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let answer = serde_json::from_slice::<Value>(&body).unwrap();
        assert_eq!(
            json!([answer["edition"], answer["capabilities"]]),
            json!(["example", {
                "sign_up":sign_up, "account":["password","recovery","email_change","email_verified","second_step","username_change"],
                "flow_modes":{"sign_up":sign_up.map(|_| "run"),"recovery":"hosted","email_change":"run","social_sign_in":null,"session_token":"run"},
                "sign_in_methods":{"password":true,"oidc":[],"email_link":false,"device_code":true},
                "bot_check":null, "notifier_channels":[], "many_orgs":many_orgs,
                "create_org":create_org, "org_join_prompt":false, "limits_shown":true,
                "preview_kinds":[], "search_ranking":false
            }])
        );
        fixture.close().await;
    }
}

#[tokio::test]
async fn get_skill_lists_only_released_extensions_and_mcp_tools() {
    for mcp_on in [true, false] {
        let mut fixture = Fixture::new().await;
        fixture.config.release.insert("host_open".into(), true);
        fixture.config.release.insert("host_closed".into(), false);
        fixture.config.release.insert("mcp".into(), mcp_on);
        let router = Server::builder(fixture.config.clone())
            .release(&[Surface("host_open"), Surface("host_closed")])
            .extensions(skill_extensions())
            .mcp_tools(skill_tools())
            .build()
            .await
            .unwrap();
        let discovery = get_json(&router, "/api/v1/discovery").await;
        let expected_tools = if mcp_on {
            json!([{"name": "acme_list_reviews", "description": "List open release reviews."}])
        } else {
            json!([])
        };
        assert_eq!(
            discovery["extensions"],
            json!([{
                "name": "host_open",
                "description": "Manages release review sign-offs.",
                "surface": "host_open",
                "tools": expected_tools,
                "commands": [],
            }])
        );
        let response = router
            .oneshot(Request::get("/api/v1/skill").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()["content-type"],
            "text/markdown; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = from_utf8(&body).unwrap();
        assert!(text.contains("Manages release review sign-offs."));
        assert!(!text.contains("Hidden extension."));
        assert_eq!(
            text.contains("`acme_list_reviews`: List open release reviews."),
            mcp_on
        );
        assert!(!text.contains("acme_hidden_reviews"));
        fixture.close().await;
    }
}

async fn get_json(router: &Router, path: &str) -> Value {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn skill_extensions() -> Vec<HostExtension> {
    vec![
        HostExtension::builder()
            .name("host_open")
            .description("Manages release review sign-offs.")
            .surface(Some(Surface("host_open")))
            .build(),
        HostExtension::builder()
            .name("host_closed")
            .description("Hidden extension.")
            .surface(Some(Surface("host_closed")))
            .build(),
    ]
}

fn skill_tools() -> Vec<McpTool> {
    vec![
        McpTool::builder()
            .name("acme_list_reviews")
            .description("List open release reviews.")
            .input_schema(serde_json::Map::new())
            .surface(Some(Surface("host_open")))
            .handler(Arc::new(|_, _| Box::pin(ready(Ok(json!({}))))))
            .build(),
        McpTool::builder()
            .name("acme_hidden_reviews")
            .description("Should stay omitted.")
            .input_schema(serde_json::Map::new())
            .surface(Some(Surface("host_closed")))
            .handler(Arc::new(|_, _| Box::pin(ready(Ok(json!({}))))))
            .build(),
    ]
}

/// Holds the sign-up flow's mode, or none for a store that doesn't offer it.
pub(super) struct Accounts(pub Option<FlowMode>);

impl AccountStore for Accounts {
    fn capabilities(&self) -> AccountStoreCapabilities {
        AccountStoreCapabilities::builder()
            .features(vec![
                AccountFeature::SetupLinks,
                AccountFeature::UsernameChange,
                AccountFeature::Recovery,
                AccountFeature::EmailVerified,
                AccountFeature::Password,
                AccountFeature::SecondStep,
                AccountFeature::EmailChange,
                self.0
                    .map_or(AccountFeature::Recovery, |_| AccountFeature::SignUp),
            ])
            .build()
    }

    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode> {
        match flow {
            AccountFlow::Recovery => Some(FlowMode::Hosted),
            AccountFlow::SignUp => self.0,
            AccountFlow::SocialSignIn => None,
            _ => Some(FlowMode::Run),
        }
    }

    fn change_email<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account: &'a str,
        _email: &'a str,
        _session_id: Option<&'a str>,
        _key: IdempotencyKey,
        _reason: EmailChangeReason,
    ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }

    fn check_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _username: &'a str,
        _password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(ready(Ok(None)))
    }

    fn create<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        refuse()
    }

    fn delete<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn end_other_sessions<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _session_id: &'a str,
        _key: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>> {
        Box::pin(async { Ok(()) })
    }

    fn second_step<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account: &'a str,
        _session: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        Box::pin(ready(Ok(SecondStep::Off)))
    }

    fn set_password<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _account: &'a str,
        _password: Secret<String>,
        _session_id: Option<&'a str>,
        _key: IdempotencyKey,
        _reason: PasswordChangeReason,
    ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }

    fn start_recovery<'a>(
        &'a self,
        _credential: Option<&'a Secret<String>>,
        _email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn ways_to_sign_in<'a>(
        &'a self,
        _account_id: &'a str,
    ) -> BoxFuture<'a, Result<WaysToSignIn, AccountChangeError>> {
        Box::pin(ready(Ok(WaysToSignIn::default())))
    }
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    Box::pin(ready(Err(Unsupported("account store").into())))
}

#[derive(Default)]
pub(super) struct ShownLimits {
    pub(super) private_space_limit: Option<u64>,
    pub(super) member_calls: Option<Arc<MemberCalls>>,
}

#[derive(Default)]
pub(super) struct MemberCalls {
    calls: Mutex<Vec<(&'static str, String)>>,
    pub(super) deny: AtomicBool,
    pub(super) stale_attempts: AtomicUsize,
    pub(super) replacement: OnceLock<Uuid>,
}

impl MemberCalls {
    pub(super) fn record(&self, source: &'static str, space: &str) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((source, space.to_owned()));
    }

    pub(super) async fn move_team_slug(&self, tx: &DatabaseTransaction) -> Result<()> {
        if self
            .stale_attempts
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            let replacement = *self.replacement.get().context("replacement space")?;
            tx.execute(
                &Query::update()
                    .table(Alias::new("space_slug"))
                    .value(Alias::new("space_id"), replacement)
                    .and_where(Expr::col(Alias::new("slug")).eq("team"))
                    .to_owned(),
            )
            .await?;
        }
        Ok(())
    }

    async fn allow(&self, tx: &DatabaseTransaction, ask: &WriteAsk<'_>) -> Result<()> {
        self.record("allow", ask.space_id.context("AddMember names its space")?);
        self.move_team_slug(tx).await
    }
}

impl Entitlements for ShownLimits {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if ask.operation == WriteOperation::AddMember
                && let Some(calls) = &self.member_calls
            {
                calls.allow(transaction, ask).await?;
            }
            if let Some(limit) = self.private_space_limit
                && ask.subject == Some(WriteSubject::SpaceVisibility(SpaceVisibility::Private))
            {
                let caller = ask.caller.context("a space change requires a caller")?;
                let tenant = Uuid::parse_str(&caller.tenant_id)?;
                if count_private_spaces(transaction, tenant).await? >= limit {
                    return Ok(Allowance::Refused(Refusal {
                        kind: RefusalKind::Limit,
                        code: "space.capacity",
                        sentence: verbatim("There is no room for another Private space."),
                        members: Default::default(),
                    }));
                }
            }
            Ok(Allowance::Allowed)
        })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: true,
            operations: match (
                self.private_space_limit.is_some(),
                self.member_calls.is_some(),
            ) {
                (true, true) => &[WriteOperation::ChangeSpace, WriteOperation::AddMember],
                (true, false) => &[WriteOperation::ChangeSpace],
                (false, true) => &[WriteOperation::AddMember],
                (false, false) => &[],
            },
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
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(transaction, store_id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(transaction, freed, origin)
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
