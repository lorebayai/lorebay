use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use lorebay_auth::{InboundError, NewSetupLink, OrgRole, SignUpMode, create_setup_link};
use lorebay_problem::{ExitCodes, Problem};
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::super::helpers::response_json;
use super::{IdentityDriver, SessionToken};

impl IdentityDriver {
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
                3
            } else {
                1
            }
        );
        Ok(value)
    }

    pub async fn assert_not_offered(&self, response: Response) -> Result<()> {
        let value = self
            .assert_problem(response, StatusCode::CONFLICT, "setup_link.not_offered")
            .await?;
        let problem = Problem::from(lorebay_auth::AccountStoreError::SetupLinksNotOffered {
            org: "test-org".to_owned(),
        });
        assert_eq!(
            value,
            serde_json::to_value(problem.document(ExitCodes::Include))?
        );
        Ok(())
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
        let people = self.harness.people_in(&org.to_string()).await?;
        let person = people
            .iter()
            .find(|person| profile["username"] == person.username)
            .context("joined person")?;
        assert_eq!(
            value,
            json!({"outcome": "done", "person": {"id": person.id, "username": person.username,
            "name": person.name, "role": role, "removed_at": null, "left": null},
            "message": format!("{} is in offered-org.", person.name)})
        );
        assert_eq!(profile["id"], session.account.to_string());
        let roster = response_json(
            self.request(
                Method::GET,
                "/namespaces/offered-org/people",
                Value::Null,
                Some(&session.bearer),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let expected: Vec<_> = people
            .iter()
            .map(|person| json!({"id": person.id, "username": person.username}))
            .collect();
        assert_eq!(roster, json!({"items": expected, "next_cursor": null}));
        Ok(())
    }

    pub async fn check_invite_only_policy(&self) -> Result<()> {
        let org = Uuid::now_v7();
        self.harness.create_org(org, "invite-org").await?;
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
            &self.harness.state,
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
        self.harness.take_records();
        assert!(matches!(
            policy.ensure_account(outside).await,
            Err(InboundError::SignUpNotAllowed)
        ));
        assert!(self.harness.take_records().is_empty());
        assert!(link.code.is_some());
        Ok(())
    }

    pub async fn assert_cli_unauthorized(&self, bearer: &Secret<String>) -> Result<()> {
        assert!(self.verify(bearer).await?.is_none());
        let response = self
            .request(Method::GET, "/me/profile", Value::Null, Some(bearer))
            .await?;
        self.assert_problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized")
            .await?;
        Ok(())
    }
}
