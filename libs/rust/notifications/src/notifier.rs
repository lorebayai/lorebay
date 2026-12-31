use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::{DeriveActiveEnum, EnumIter};
use tracing::error;
use typed_builder::TypedBuilder;
use url::Url;

use crate::{EmailSettings, MailgunNotifier, NotifierAdapter, NotifierConfig, SmtpNotifier};

/// Sends rendered email through the server's one configured notifier.
pub trait Notifier: Send + Sync {
    fn capabilities(&self) -> NotifierCapabilities;

    fn channels(&self) -> Vec<Channel>;

    /// The full From value for an offered class, in the form `Lorebay <address>`.
    fn from(&self, class: EmailClass) -> Option<&str>;

    /// Sends one email, outside any transaction, using its class's sending identity.
    fn deliver<'a>(&'a self, email: &'a RenderedEmail) -> BoxFuture<'a, Delivery>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Email,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotifierCapabilities {
    pub channels: Vec<Channel>,
    /// Classes with a sending identity. Other classes go to the Inbox only.
    pub classes: Vec<EmailClass>,
}

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub enum EmailClass {
    #[sea_orm(string_value = "activity")]
    Activity,
    #[sea_orm(string_value = "security")]
    Security,
    #[sea_orm(string_value = "transactional")]
    Transactional,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Delivery {
    /// A permanent failure, with a reason code safe to store and log.
    Failed { reason: String, status: Option<u16> },
    Retry {
        wait: Option<Duration>,
        status: Option<u16>,
    },
    /// The send was accepted, optionally with its provider message ID.
    Sent { message: Option<String> },
}

/// One email ready to send from its configured class identity.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RenderedEmail {
    pub class: EmailClass,
    /// The exact From value returned by the notifier for this class.
    pub from: String,
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    /// The one-click address for `List-Unsubscribe` on email of a category.
    #[builder(default = None)]
    pub unsubscribe: Option<Url>,
    /// Optional `Reply-To` header value.
    #[builder(default = None)]
    pub reply_to: Option<String>,
    /// Images the HTML part shows by `cid:`. A notifier sends each inline with the message.
    #[builder(default = Vec::new())]
    pub inline_images: Vec<InlineImage>,
}

/// A PNG that travels inside the message, so it loads without reaching any server.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InlineImage {
    /// The file name, which the HTML part addresses as `cid:<name>`.
    pub name: &'static str,
    pub png: &'static [u8],
}

/// Offers no channel. People read every notification in the Inbox.
pub struct NoNotifier;

impl NotifierCapabilities {
    /// Whether this server can send an email of the given class.
    pub fn offers_email(&self, class: EmailClass) -> bool {
        self.channels.contains(&Channel::Email) && self.classes.contains(&class)
    }
}

impl Debug for RenderedEmail {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderedEmail")
            .field("class", &self.class)
            .finish_non_exhaustive()
    }
}

impl Notifier for NoNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: self.channels(),
            classes: Vec::new(),
        }
    }

    fn channels(&self) -> Vec<Channel> {
        Vec::new()
    }

    fn from(&self, _class: EmailClass) -> Option<&str> {
        None
    }

    fn deliver<'a>(&'a self, _email: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        ready(Delivery::Failed {
            reason: "no_notifier".into(),
            status: None,
        })
        .boxed()
    }
}

/// Builds the configured email notifier, falling back to `NoNotifier` on client build errors.
pub fn default_notifier(config: &NotifierConfig, emails: &EmailSettings) -> Arc<dyn Notifier> {
    match config.adapter {
        NotifierAdapter::Smtp => match SmtpNotifier::new(config, emails) {
            Ok(notifier) => Arc::new(notifier),
            Err(_) => {
                error!("could not build SMTP notifier; email delivery is disabled");
                Arc::new(NoNotifier)
            }
        },
        NotifierAdapter::None => Arc::new(NoNotifier),
        NotifierAdapter::Mailgun => match MailgunNotifier::new(config, emails) {
            Ok(notifier) => Arc::new(notifier),
            Err(error) => {
                error!(%error, "could not build Mailgun notifier; email delivery is disabled");
                Arc::new(NoNotifier)
            }
        },
    }
}
