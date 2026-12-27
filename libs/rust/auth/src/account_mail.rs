use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_messages::AccountLanguage;
use lorebay_types::Secret;
use typed_builder::TypedBuilder;

/// Sends account links after their database write commits.
pub trait AccountMail: Send + Sync {
    fn send(&self, email: AccountEmail) -> BoxFuture<'_, ()>;
}

#[derive(Clone, Copy, Debug)]
pub enum AccountEmailKind {
    EmailChange,
    ExistingAccount,
    Recovery,
    SignUp,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountEmail {
    pub kind: AccountEmailKind,
    pub address: String,
    pub code: Secret<String>,
    pub expires_at: DateTime<Utc>,
    pub language: AccountLanguage,
    pub time_zone: String,
}
