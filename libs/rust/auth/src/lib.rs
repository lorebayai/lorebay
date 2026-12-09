//! Accounts, sign-in, sessions, tokens and the OAuth server.

pub use account_store::*;
pub use bot_check::*;
pub use caller_resolver::*;
pub use config::*;
pub use consent_pages::*;

// TODO(#348): replace these sign-in contracts with the identity ports.
pub use domain::{
    access::{AgentCaller, PersonCaller, PersonSignIn},
    account_deletion::{AccountDeletionError, delete_account},
    caller::{PersonCallerError, VerifiedCaller},
    credential_cleanup::{CredentialCleanupError, RemovedCredentials, remove_expired_credentials},
    password::hash_password,
    person_sign_in::Identity,
    profile::{ProfileChange, ProfileError, change_profile},
    tenant_deletion::{TenantDeletionError, delete_org_tenant},
    users::{UsersFileAccountMap, UsersFileAccounts},
};

pub use error::*;
pub use inbound::*;
pub use jobs::*;
pub use migration::*;
pub use oauth::{no_store_headers, oauth_routes};
pub use org_write::*;
pub use pagination::list_options;
pub use retention::*;
pub use routes::*;
pub use sign_in::*;
pub use sign_up_policy::*;
pub use state::*;
pub use token_verifier::*;

mod account_store;
mod bot_check;
mod caller;
mod caller_resolver;
mod config;
mod consent_pages;
mod domain;
#[expect(
    dead_code,
    reason = "sea-orm-cli emits relations before all consumers exist"
)]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits column enums in database column order"
)]
mod entity;
mod error;
mod inbound;
mod jobs;
mod migration;
mod oauth;
mod org_write;
mod pagination;
mod rate_limit;
mod repository;
mod retention;
mod routes;
mod sign_in;
mod sign_up_policy;
mod state;
mod token_verifier;
