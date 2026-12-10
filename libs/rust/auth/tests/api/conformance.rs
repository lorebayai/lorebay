use anyhow::Result;
use lorebay_auth::ClaimsConfig;

use super::helpers::with_database;
use driver::IdentityDriver;

mod driver;
mod keys;

lorebay_testkit::identity_fixture!();

async fn make_users_file(scenario: impl AsyncFnOnce(&IdentityDriver) -> Result<()>) -> Result<()> {
    with_database(async |db| {
        let driver = IdentityDriver::users_file(db).await?;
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
                .build(),
        )
        .await?;
        let result = scenario(&driver).await;
        driver.finish().await?;
        result
    })
    .await
}

mod oidc_tokens {
    use super::identity_fixture::TestSigningKey;
    use super::{IdentityDriver, make_hosted};
    lorebay_testkit::conformance_token_verifier!(make_hosted, IdentityDriver, oidc);
}

mod users_file {
    use super::{IdentityDriver, make_users_file};
    lorebay_testkit::conformance_account_store!(make_users_file, IdentityDriver);
}

mod fake_hosted {
    use super::identity_fixture::SessionToken;
    use super::{IdentityDriver, make_hosted};
    lorebay_testkit::conformance_account_store!(make_hosted, IdentityDriver, hosted);
}

mod local_tokens {
    use super::{IdentityDriver, make_users_file};
    lorebay_testkit::conformance_token_verifier!(make_users_file, IdentityDriver);
}
