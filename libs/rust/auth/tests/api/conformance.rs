use anyhow::Result;
use lorebay_auth::ClaimsConfig;

use super::helpers::with_database;
use driver::IdentityDriver;

mod account_link;
mod driver;
mod email_change;
pub(crate) mod keys;
mod password_change;
mod person_add;
mod person_add_approval;
mod setup_links;

lorebay_testkit::identity_fixture!();

async fn make_users_file(scenario: impl AsyncFnOnce(&IdentityDriver) -> Result<()>) -> Result<()> {
    with_database(async |db| {
        let driver = IdentityDriver::users_file(db).await?;
        scenario(&driver).await
    })
    .await
}

async fn make_database(scenario: impl AsyncFnOnce(&IdentityDriver) -> Result<()>) -> Result<()> {
    with_database(async |db| {
        let driver = IdentityDriver::database(db).await?;
        scenario(&driver).await
    })
    .await
}

async fn make_hosted(scenario: impl AsyncFnOnce(&IdentityDriver) -> Result<()>) -> Result<()> {
    with_database(async |db| {
        let driver = IdentityDriver::hosted(
            db,
            ClaimsConfig::builder()
                .session("platform_session")
                .amr("authentication")
                .fresh_methods(vec!["social".to_owned()])
                .fresh_auth_time(true)
                .build(),
            None,
        )
        .await?;
        let result = scenario(&driver).await;
        driver.finish().await?;
        result
    })
    .await
}

mod oidc_tokens {
    use super::{IdentityDriver, make_hosted};
    lorebay_testkit::conformance_token_verifier!(make_hosted, IdentityDriver, oidc);
}

mod users_file {
    use super::{IdentityDriver, make_users_file};
    lorebay_testkit::conformance_account_store!(make_users_file, IdentityDriver);
}

mod database {
    use anyhow::{Context as _, Result};
    use axum::http::{Method, StatusCode};
    use serde_json::Value;
    use uuid::Uuid;

    use super::super::helpers::{auth_request, create_browser_session, response_json, token};
    use super::{IdentityDriver, make_database};
    lorebay_testkit::conformance_account_store!(make_database, IdentityDriver, database);

    #[tokio::test]
    async fn ways_to_sign_in_lists_identities_that_name_a_provider() -> Result<()> {
        make_database(async |driver| {
            let session = create_browser_session(driver.state(), "alice").await?;
            let bearer = token(&session)?;
            let profile = response_json(
                auth_request(
                    driver.state(),
                    Method::GET,
                    "/me/profile",
                    Value::Null,
                    Some(bearer),
                )
                .await?,
                StatusCode::OK,
            )
            .await?;
            let account = Uuid::parse_str(profile["id"].as_str().context("missing account id")?)?;
            let listed_id = driver
                .seed_identity(
                    account,
                    "https://issuer.example",
                    "listed-subject",
                    Some(("google", "alice@example.com")),
                )
                .await?;
            driver
                .seed_identity(account, "https://issuer.example", "unlisted-subject", None)
                .await?;
            let response = auth_request(
                driver.state(),
                Method::GET,
                "/me/identities",
                Value::Null,
                Some(bearer),
            )
            .await?;
            assert!(
                response.headers()["cache-control"]
                    .to_str()?
                    .contains("no-store")
            );
            let body = response_json(response, StatusCode::OK).await?;
            assert!(body["password"]["set_at"].is_string());
            let identities = body["identities"].as_array().context("identities array")?;
            assert_eq!(identities.len(), 1);
            assert_eq!(identities[0]["id"], listed_id.to_string());
            assert_eq!(identities[0]["provider"], "google");
            assert_eq!(identities[0]["address"], "alice@example.com");
            assert!(identities[0]["linked_at"].is_string());
            Ok(())
        })
        .await
    }
}

mod fake_hosted {
    use super::{IdentityDriver, make_hosted};
    lorebay_testkit::conformance_account_store!(make_hosted, IdentityDriver, hosted);
}

mod local_tokens {
    use super::{IdentityDriver, make_users_file};
    lorebay_testkit::conformance_token_verifier!(make_users_file, IdentityDriver);
}
