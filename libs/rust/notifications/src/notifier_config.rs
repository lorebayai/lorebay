use std::fmt::{self, Debug, Formatter};

use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Url;

/// The server config's `notifier` section.
#[derive(Clone, Default, Deserialize, Serialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct NotifierConfig {
    #[builder(default = NotifierAdapter::default())]
    pub adapter: NotifierAdapter,
    #[builder(default = None)]
    pub security_from: Option<String>,
    #[builder(default = None)]
    pub transactional_from: Option<String>,
    #[builder(default = None)]
    pub activity_from: Option<String>,
    #[builder(default = None)]
    pub security_key: Option<Secret<String>>,
    #[builder(default = None)]
    pub transactional_key: Option<Secret<String>>,
    #[builder(default = None)]
    pub activity_key: Option<Secret<String>>,
    /// Defaults to `https://api.mailgun.net`.
    #[builder(default = None)]
    pub mailgun_api_url: Option<Url>,
    #[builder(default = None)]
    pub smtp_server: Option<String>,
    #[builder(default = None)]
    pub smtp_username: Option<Secret<String>>,
    #[builder(default = None)]
    pub smtp_password: Option<Secret<String>>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifierAdapter {
    Mailgun,
    #[default]
    None,
    Smtp,
}

impl Debug for NotifierConfig {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotifierConfig")
            .field("adapter", &self.adapter)
            .finish_non_exhaustive()
    }
}
