use anyhow::Result;
use lorebay_auth::ClaimsConfig;

use super::helpers::with_database;
use driver::IdentityDriver;

mod driver;
pub(crate) mod keys;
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
    use super::{IdentityDriver, make_database};
    lorebay_testkit::conformance_account_store!(make_database, IdentityDriver, database);
}

mod fake_hosted {
    use super::{IdentityDriver, make_hosted};
    lorebay_testkit::conformance_account_store!(make_hosted, IdentityDriver, hosted);
}

mod local_tokens {
    use super::{IdentityDriver, make_users_file};
    lorebay_testkit::conformance_token_verifier!(make_users_file, IdentityDriver);
}
