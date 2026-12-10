use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountInbound, NewSetupLink, OrgRole, OutsideAccount, SetupLinkGiven, SignUpMode,
    create_setup_link, default_sign_up_policy, delete_account,
};
use lorebay_core::{CallerError, Position, Refs, Tenant, WriteOperation, WriteScope};
use lorebay_http::ApiTime;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::super::helpers::{
    agent_sign_in, assert_commits, cli_sign_in, expected_record, response_json, token,
};
use super::{DEVICE, IdentityDriver, SessionToken};

#[derive(Clone, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CredentialSessions {
    pub browser: SessionToken,
    pub cli: Secret<String>,
    pub agent: Secret<String>,
    pub other: SessionToken,
}

impl IdentityDriver {
    pub async fn people_view(&self, tenant: Uuid) -> Result<Value> {
        let people = self.harness.people_in(&tenant.to_string()).await?;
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
        let mut state = self.harness.state.clone();
        let mut config = state.config.clone();
        config.sign_up = mode;
        state.sign_up_policy = default_sign_up_policy(&config);
        AccountInbound::new(state)
    }

    pub async fn provider_account(&self, username: &str, email: &str) -> Result<OutsideAccount> {
        let value = self
            .issuer()?
            .store
            .request(
                "create",
                json!({"username": username,
            "email": email, "password": "test-password"}),
            )
            .await?;
        Ok(OutsideAccount::builder()
            .issuer(self.issuer()?.issuer.url.clone())
            .subject(value["subject"].as_str().context("missing subject")?)
            .email(Some(email.to_owned()))
            .email_verified(true)
            .username(Some(username.to_owned()))
            .name(Some(username.to_owned()))
            .build())
    }

    pub async fn outside_session(&self, outside: &OutsideAccount) -> Result<SessionToken> {
        let mut claims = json!({"iss": outside.issuer, "sub": outside.subject,
            "aud": "identity-conformance", "exp": self.now().timestamp() + 3600,
            "email": outside.email, "email_verified": outside.email_verified,
            "name": outside.name, "preferred_username": outside.username,
            "auth_time": self.now().timestamp()});
        claims[self.session_claim()] = json!(Uuid::now_v7());
        claims[self.amr_claim()] = json!(["password"]);
        let bearer = self.issuer()?.key.sign(&claims)?;
        self.record(&bearer, DEVICE).await
    }

    pub async fn assert_personal_account(&self, account: Uuid, username: &str) -> Result<Tenant> {
        let personal = self.harness.personal_tenant(username).await?;
        let people = self.harness.people_in(&personal.id).await?;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].username, username);
        let tenant_id = Uuid::parse_str(&personal.id)?;
        let person_id = Uuid::parse_str(&people[0].id)?;
        assert_commits(
            &self.harness.take_records(),
            &[vec![
                expected_record(
                    WriteOperation::CreateAccount,
                    WriteScope::Account(account.to_string()),
                    "account",
                    account,
                ),
                expected_record(
                    WriteOperation::CreateTenant,
                    WriteScope::Tenant(personal.id.clone()),
                    "tenant",
                    tenant_id,
                ),
                expected_record(
                    WriteOperation::AddPerson,
                    WriteScope::Tenant(personal.id.clone()),
                    "person",
                    person_id,
                ),
            ]],
        );
        Ok(personal)
    }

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
            "username_confirmed": self.hosted.is_none(), "email": email, "email_change": null,
            "time_zone": "UTC", "photo": null, "updated_at": self.time_json(self.now().timestamp())?})
        );
        Ok(())
    }

    pub fn assert_account_event(
        &self,
        kind: &str,
        operation: &str,
        account: Uuid,
        metadata: Value,
    ) {
        let events: Vec<_> = self
            .events
            .take()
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
    }

    pub fn time_json(&self, seconds: i64) -> Result<Value> {
        Ok(serde_json::to_value(ApiTime(
            DateTime::<Utc>::from_timestamp_secs(seconds).context("invalid fixture time")?,
        ))?)
    }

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

    pub async fn assert_session_problem(&self, bearer: &Secret<String>, code: &str) -> Result<()> {
        let response = response_json(
            self.session_request(bearer, DEVICE).await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(response["code"], code);
        assert_eq!(response["exit_code"], 3);
        Ok(())
    }

    pub async fn delete_for_refusal(&self, account: Uuid, bearer: &Secret<String>) -> Result<()> {
        delete_account(&self.harness.state, account).await?;
        let error = self
            .verify(bearer)
            .await
            .err()
            .context("deleted account must be a typed refusal")?;
        assert!(matches!(
            error.downcast_ref::<CallerError>(),
            Some(CallerError::AccountDeleted)
        ));
        self.assert_session_problem(bearer, "caller.account_deleted")
            .await
    }

    pub async fn create_link(&self, tenant: Uuid, email: Option<&str>) -> Result<SetupLinkGiven> {
        Ok(create_setup_link(
            &self.harness.state,
            NewSetupLink::builder()
                .tenant_id(tenant)
                .email(email.map(str::to_owned))
                .role(OrgRole::Member)
                .build(),
        )
        .await?)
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

    pub async fn prepare_team(&self) -> Result<()> {
        if self.harness.state.org_tenant.get().is_some() {
            return Ok(());
        }
        let org = Uuid::now_v7();
        self.harness.create_org(org, "test-org").await?;
        self.harness.state.org_tenant.set(org.to_string())?;
        for username in ["alice", "bob"] {
            let session = self.sign_in(username).await?;
            let link = self
                .create_link(org, Some(&format!("{username}@example.com")))
                .await?;
            response_json(
                self.accept_link(
                    &session,
                    "test-org",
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
            .store
            .check_password(None, "alice", &Secret::from("test-password".to_owned()))
            .await?
            .context("alice")?;
        self.inbound()
            .delete_account_sessions(
                Uuid::parse_str(&account)?,
                None,
                lorebay_auth::SessionsEnd::SignedOutElsewhere,
            )
            .await?;
        self.set_seconds(self.now().timestamp() + 1)?;
        let browser = self.sign_in("alice").await?;
        let cli = cli_sign_in(&self.harness.state, "alice").await?;
        let (_, agent) = agent_sign_in(
            &self.harness.state,
            token(&cli)?,
            &format!("conformance-{}", Uuid::now_v7()),
        )
        .await?;
        let other = self.sign_in("bob").await?;
        Ok(CredentialSessions::builder()
            .browser(browser)
            .cli(Secret::from(token(&cli)?.to_owned()))
            .agent(Secret::from(token(&agent)?.to_owned()))
            .other(other)
            .build())
    }
}
