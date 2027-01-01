use std::fmt::{self, Debug, Formatter};

use lorebay_messages::{Locale, Message, message};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::Url;

use crate::email::{
    EmailContext, Envelope, is_local_target, render_email, retain_local_action, sender,
    valid_email_url_base,
};
use crate::{EmailClass, Link, Notifier, RenderedEmail, RenderedText, messages};

/// A Host's own email, such as one of its sign-in mails, in the layout of every notification email.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostMail {
    /// Picks the sending identity.
    pub class: EmailClass,
    pub to: String,
    /// A link off the web base is dropped.
    pub text: RenderedText,
    pub footer: HostFooter,
    /// Overrides the body heading; otherwise it uses the subject.
    #[builder(default = None)]
    pub title: Option<Message>,
    /// Optional `Reply-To` address; rejects blank values, CR, LF and NUL as `Unrenderable`.
    #[builder(default = None)]
    pub reply_to: Option<String>,
    /// A quiet text link under the action, never a button; dropped when off the web base.
    #[builder(default = None)]
    pub second_link: Option<Link>,
}

/// What a Host's email says under its body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostFooter {
    /// The two lines explaining the operator erasure notice.
    OperatorErasure,
    /// The two lines explaining the operator's always-sent message to every account.
    OperatorMessage,
    /// One whole line saying why the reader gets the email.
    Reason(Message),
    /// The two lines every security notice ends with.
    Security,
}

/// Why a Host's email has no rendered form.
#[derive(Debug, Error)]
pub enum HostMailError {
    #[error("the notifier offers no {0:?} email")]
    NotOffered(EmailClass),
    #[error("the email's words or web base can't be rendered")]
    Unrenderable,
}

impl Debug for HostMail {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HostMail")
            .field("class", &self.class)
            .finish_non_exhaustive()
    }
}

/// Renders a Host's email in `locale`, to pass to `Notifier::deliver` at once. It has no
/// unsubscribe link. `web_base` is as [`RenderContext::web_base`](crate::RenderContext) requires;
/// any other is `Unrenderable`.
pub fn render_host_mail(
    mail: &HostMail,
    notifier: &dyn Notifier,
    web_base: &Url,
    locale: &Locale,
) -> Result<RenderedEmail, HostMailError> {
    let from = sender(notifier, mail.class).ok_or(HostMailError::NotOffered(mail.class))?;
    if !valid_email_url_base(web_base) {
        return Err(HostMailError::Unrenderable);
    }
    let reply_to = match mail.reply_to.as_deref() {
        None => None,
        Some(value) if value.contains(['\r', '\n', '\0']) => {
            return Err(HostMailError::Unrenderable);
        }
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err(HostMailError::Unrenderable);
            }
            Some(trimmed.to_owned())
        }
    };
    let mut text = mail.text.clone();
    retain_local_action(&mut text, web_base);
    let second_link = mail
        .second_link
        .as_ref()
        .filter(|link| is_local_target(&link.url, web_base));
    let footer = match &mail.footer {
        HostFooter::OperatorErasure => vec![
            message!(messages, "notifications-always-operator-erasure"),
            message!(messages, "notifications-why-operator-erasure"),
        ],
        HostFooter::OperatorMessage => vec![
            message!(messages, "notifications-always-operator-message"),
            message!(messages, "notifications-why-operator-message"),
        ],
        HostFooter::Reason(reason) => vec![reason.clone()],
        HostFooter::Security => vec![
            message!(messages, "notifications-always-security"),
            message!(messages, "notifications-why-account"),
        ],
    };
    let envelope = Envelope {
        class: mail.class,
        from,
        to: mail.to.clone(),
        subject: &text.subject,
        unsubscribe: None,
        reply_to,
    };
    let context = EmailContext {
        home: Some(web_base.clone()),
        title: mail.title.as_ref(),
        body_paragraphs: matches!(mail.footer, HostFooter::OperatorMessage),
        second_link,
        ..EmailContext::default()
    };
    render_email(envelope, &text, &footer, &context, locale)
        .map_err(|_| HostMailError::Unrenderable)
}
