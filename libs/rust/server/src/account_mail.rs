use std::sync::Arc;

use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_auth::{AccountEmail, AccountEmailKind, AccountMail};
use lorebay_messages::{Catalogs, Message, TimeStyle, Value, message};
use lorebay_notifications::{
    Action, Delivery, EmailClass, HostFooter, HostMail, Link, Notifier, RenderedText,
    render_host_mail,
};
use url::Url;

use crate::messages;

fn purpose(kind: AccountEmailKind) -> &'static str {
    match kind {
        AccountEmailKind::EmailChange => "email_change",
        AccountEmailKind::Recovery => "recovery",
        AccountEmailKind::SignUp => "sign_up",
        AccountEmailKind::ExistingAccount => "existing_account",
    }
}

pub(crate) struct ServerAccountMail {
    pub notifier: Arc<dyn Notifier>,
    pub web_base: Url,
    pub catalogs: Arc<Catalogs>,
}

impl AccountMail for ServerAccountMail {
    fn send(&self, email: AccountEmail) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let purpose = purpose(email.kind);
            let Some(rendered) = self.render(email) else {
                tracing::warn!(purpose, reason = "render_failed", "account email failed");
                return;
            };
            match self.notifier.deliver(&rendered).await {
                Delivery::Sent { .. } => {}
                Delivery::Failed { reason, .. } => {
                    tracing::warn!(purpose, %reason, "account email failed")
                }
                Delivery::Retry { .. } => {
                    tracing::warn!(purpose, reason = "retry", "account email failed")
                }
            }
        })
    }
}

impl ServerAccountMail {
    fn render(&self, email: AccountEmail) -> Option<lorebay_notifications::RenderedEmail> {
        let mut url = self.web_base.clone();
        let existing = matches!(email.kind, AccountEmailKind::ExistingAccount);
        url.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(if existing {
                vec!["sign-in"]
            } else {
                vec!["auth", "confirm"]
            });
        if !existing {
            url.query_pairs_mut()
                .append_pair("code", email.code.expose())
                .append_pair("kind", purpose(email.kind));
        }
        let time = Value::Time {
            at: email.expires_at,
            zone: Some(TimeZone::get(&email.time_zone).ok()?),
            style: TimeStyle::LongDateClock,
        };
        let (text, title) = mail_text(email.kind, time, url);
        let mail = HostMail::builder()
            .class(EmailClass::Security)
            .to(email.address)
            .text(text)
            .title(title)
            .footer(HostFooter::Security)
            .build();
        render_host_mail(
            &mail,
            self.notifier.as_ref(),
            &self.web_base,
            &self.catalogs.pick(&email.language),
        )
        .ok()
    }
}

fn mail_text(kind: AccountEmailKind, time: Value, url: Url) -> (RenderedText, Option<Message>) {
    let (subject, body, action, title) = match kind {
        AccountEmailKind::EmailChange => (
            message!(messages, "server-email-change-subject"),
            message!(messages, "server-email-change-body", time = time),
            message!(messages, "server-confirmation-action"),
            None,
        ),
        AccountEmailKind::Recovery => (
            message!(messages, "server-recovery-subject"),
            message!(messages, "server-recovery-body", time = time),
            message!(messages, "server-recovery-action"),
            None,
        ),
        AccountEmailKind::SignUp => (
            message!(messages, "server-confirmation-subject"),
            message!(messages, "server-confirmation-body", time = time),
            message!(messages, "server-confirmation-action"),
            None,
        ),
        AccountEmailKind::ExistingAccount => (
            message!(messages, "server-existing-account-subject"),
            message!(messages, "server-existing-account-body"),
            message!(messages, "server-existing-account-action"),
            Some(message!(messages, "server-existing-account-title")),
        ),
    };
    let text = RenderedText::builder()
        .subject(subject)
        .lines(vec![body])
        .action(Some(
            Action::builder()
                .link(Some(Link::builder().label(action).url(url).build()))
                .build(),
        ))
        .build();
    (text, title)
}
