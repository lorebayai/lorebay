pub(crate) mod access;
pub(crate) mod account;
pub(crate) mod agents;
pub(crate) mod authorization;
pub(crate) mod caller;
pub(crate) mod device_sign_in;
pub(crate) mod oauth_token;
pub(crate) mod pagination;
pub(crate) mod password;
pub(crate) mod person_sign_in;
pub(crate) mod token;
pub(crate) mod user_store;
pub(crate) mod users;

pub(crate) use credential_cleanup::*;
pub(crate) use id::*;
pub(crate) use metadata::*;
pub(crate) use oauth_client::*;
pub(crate) use people::People;
pub(crate) use space_members::*;
pub(crate) use spaces::*;
pub(crate) use user_directory::*;

pub(crate) const TENANT_ID: &str = "lorebay";

mod credential_cleanup;
mod id;
mod metadata;
mod oauth_client;
mod people;
mod space_members;
mod spaces;
mod user_directory;
