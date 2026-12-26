use std::sync::Arc;

use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_auth::{AccountEmail, AccountMail};
use lorebay_messages::{Catalogs, TimeStyle, Value, message};
use lorebay_notifications::{
    Action, Delivery, EmailClass, HostFooter, HostMail, Link, Notifier, RenderedText,
    render_host_mail,
};
use url::Url;

use crate::messages;

const RECOVERY: &str = "recovery";

pub(crate) struct ServerAccountMail {
    pub notifier: Arc<dyn Notifier>,
    pub web_base: Url,
    pub catalogs: Arc<Catalogs>,
}

impl AccountMail for ServerAccountMail {
    fn send(&self, email: AccountEmail) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Some(rendered) = self.render(email) else {
                tracing::warn!(
                    purpose = RECOVERY,
                    reason = "render_failed",
                    "account email failed"
                );
                return;
            };
            match self.notifier.deliver(&rendered).await {
                Delivery::Sent { .. } => {}
                Delivery::Failed { reason, .. } => {
                    tracing::warn!(purpose = RECOVERY, %reason, "account email failed")
                }
                Delivery::Retry { .. } => tracing::warn!(
                    purpose = RECOVERY,
                    reason = "retry",
                    "account email failed"
                ),
            }
        })
    }
}

impl ServerAccountMail {
    fn render(&self, email: AccountEmail) -> Option<lorebay_notifications::RenderedEmail> {
        let mut url = self.web_base.clone();
        url.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(["auth", "confirm"]);
        url.query_pairs_mut()
            .append_pair("code", email.code.expose())
            .append_pair("kind", RECOVERY);
        let time = Value::Time {
            at: email.expires_at,
            zone: Some(TimeZone::get(&email.time_zone).ok()?),
            style: TimeStyle::LongDateClock,
        };
        let text = RenderedText::builder()
            .subject(message!(messages, "server-recovery-subject"))
            .lines(vec![message!(
                messages,
                "server-recovery-body",
                time = time
            )])
            .action(Some(
                Action::builder()
                    .link(Some(
                        Link::builder()
                            .label(message!(messages, "server-recovery-action"))
                            .url(url)
                            .build(),
                    ))
                    .build(),
            ))
            .build();
        let mail = HostMail::builder()
            .class(EmailClass::Security)
            .to(email.address)
            .text(text)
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
