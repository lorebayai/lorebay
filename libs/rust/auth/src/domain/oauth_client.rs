use lorebay_core::{VendorMark, VendorStrength, derive_vendor_mark};
use lorebay_database::Database;
use lorebay_types::{Clock, UnixMillisError, unix_millis};
use sea_orm::{DbErr, Set};
use serde::Deserialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::domain::stored::stored_time;
use crate::domain::{encode_random_id, primary_key, random_uuid};
use crate::entity::oauth_client::ActiveModel;
use crate::repository::OAuthClientRepository;

#[derive(Debug, Error)]
pub(crate) enum OAuthClientError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Random(#[from] getrandom::Error),
    #[error(transparent)]
    Timestamp(#[from] UnixMillisError),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewOAuthClient {
    pub client_name: String,
    pub metadata: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RegisteredClientMetadata {
    pub redirect_uris: Vec<String>,
    #[serde(default)]
    pub software_id: Option<String>,
    #[serde(default)]
    pub software_version: Option<String>,
    #[serde(default)]
    pub posts: Option<bool>,
}

impl RegisteredClientMetadata {
    pub(crate) fn parse(metadata: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(metadata)
    }

    pub(crate) fn vendor_mark(&self, client_name: &str) -> VendorMark {
        derive_vendor_mark(
            client_name,
            self.software_id.as_deref(),
            &self.redirect_uris,
        )
    }

    /// The answer consent takes without asking; an unverified `posts: false` settles nothing.
    pub(crate) fn settled_posts(&self, strength: VendorStrength) -> Option<bool> {
        self.posts
            .filter(|posts| *posts || strength == VendorStrength::Verified)
    }
}

pub(crate) async fn register_client(
    database: &Database,
    input: NewOAuthClient,
    clock: &dyn Clock,
) -> Result<String, OAuthClientError> {
    let client_id = random_uuid()?;
    let model = ActiveModel {
        id: Set(primary_key()),
        client_id: Set(client_id),
        client_name: Set(input.client_name),
        metadata: Set(input.metadata),
        created_at: Set(stored_time(unix_millis(clock.now())?)?),
        first_authorized_at: Set(None),
    };
    let transaction = database.begin_write().await?;
    OAuthClientRepository::new(&transaction)
        .insert(model)
        .await?;
    database.commit_write(transaction).await?;
    Ok(encode_random_id(client_id))
}
