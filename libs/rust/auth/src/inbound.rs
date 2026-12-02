use anyhow::Result;
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

/// The account operations an adapter for an outside identity platform calls.
// TODO(#354): run each operation on the account tables.
#[derive(Clone, Debug, Default)]
pub struct AccountInbound {}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OutsideProfile {
    pub email: Option<String>,
    pub name: Option<String>,
}

impl AccountInbound {
    pub async fn end_sessions(&self, _account_id: &str) -> Result<()> {
        Err(refused())
    }

    /// Returns the ID of the account the outside identity maps to, creating it when none does.
    pub async fn ensure_account(
        &self,
        _issuer: &str,
        _subject: &str,
        _profile: OutsideProfile,
    ) -> Result<String> {
        Err(refused())
    }

    pub async fn set_email(&self, _account_id: &str, _email: &str) -> Result<()> {
        Err(refused())
    }

    /// Returns the ID of a session started from the platform's own session.
    pub async fn start_session_from(&self, _outside_session: &str) -> Result<String> {
        Err(refused())
    }

    pub async fn verify_email(&self, _account_id: &str) -> Result<()> {
        Err(refused())
    }
}

fn refused() -> anyhow::Error {
    Unsupported("account store").into()
}
