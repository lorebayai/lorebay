use std::collections::BTreeMap;
use std::error::Error as _;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::Error;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use thiserror::Error as ThisError;
use tokio::time::timeout;
use tracing::{error, warn};
use url::{Host, Url};
use uuid::Uuid;

use crate::email::{invalid_setting_char, loopback_host, sending_domain};
use crate::{
    Channel, Delivery, EmailClass, EmailSettings, Notifier, NotifierCapabilities, NotifierConfig,
    RenderedEmail,
};

/// Sends each class from its configured identity through one SMTP account.
pub struct SmtpNotifier {
    transport: Option<AsyncSmtpTransport<Tokio1Executor>>,
    provider_timeout: Duration,
    senders: BTreeMap<EmailClass, String>,
    invalid_keys: Vec<&'static str>,
}

/// Contains only codes, never a provider's reply text or credentials.
#[derive(Clone, Debug, Eq, PartialEq, ThisError)]
pub enum SmtpRefusal {
    #[error("SMTP credentials refused ({code})")]
    Credentials { code: u16 },
    #[error("SMTP message rejected ({code})")]
    Rejected { code: u16 },
    #[error("SMTP sender refused ({code})")]
    Sender { code: u16 },
    #[error("SMTP temporarily refused ({code})")]
    Temporary { code: u16 },
    #[error("cannot reach the SMTP server")]
    Unreachable,
    #[error("cannot build the email")]
    Unrenderable,
}

impl SmtpNotifier {
    /// Logs invalid key names and disables the affected class or the whole email channel.
    pub fn new(config: &NotifierConfig, emails: &EmailSettings) -> Result<Self, Error> {
        let mut invalid_keys = Vec::new();
        let mut senders = BTreeMap::new();
        for (class, address, key) in [
            (
                EmailClass::Activity,
                config.activity_from.as_deref(),
                "notifier.activity_from",
            ),
            (
                EmailClass::Security,
                config.security_from.as_deref(),
                "notifier.security_from",
            ),
            (
                EmailClass::Transactional,
                config.transactional_from.as_deref(),
                "notifier.transactional_from",
            ),
        ] {
            match address.filter(|address| sending_domain(address).is_some()) {
                Some(address) => {
                    senders.insert(class, format!("Lorebay <{address}>"));
                }
                None => invalid_keys.push(key),
            }
        }
        let server = config.smtp_server.as_deref().and_then(smtp_server);
        if server.is_none() {
            invalid_keys.push("notifier.smtp_server");
        }
        check_credentials(config, &mut invalid_keys);
        let transport = match server.filter(|_| {
            !invalid_keys
                .iter()
                .any(|key| key.starts_with("notifier.smtp_"))
        }) {
            Some(server) => Some(transport(config, emails, &server)?),
            None => {
                senders.clear();
                None
            }
        };
        for key in &invalid_keys {
            error!(
                key,
                "email delivery disabled by missing or invalid configuration"
            );
        }
        Ok(Self {
            transport,
            provider_timeout: emails.provider_timeout,
            senders,
            invalid_keys,
        })
    }

    pub fn invalid_keys(&self) -> &[&'static str] {
        &self.invalid_keys
    }

    /// Sends without logging and returns the Message-ID when accepted.
    pub async fn send(&self, email: &RenderedEmail) -> Result<Option<String>, SmtpRefusal> {
        if self.from(email.class) != Some(email.from.as_str()) {
            return Err(SmtpRefusal::Unrenderable);
        }
        let transport = self.transport.as_ref().ok_or(SmtpRefusal::Unreachable)?;
        let (message, id) = message(email)?;
        timeout(self.provider_timeout, transport.send(message))
            .await
            .map_err(|_| SmtpRefusal::Unreachable)?
            .map_err(refusal)?;
        Ok(Some(id))
    }
}

impl Notifier for SmtpNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: self.channels(),
            classes: self.senders.keys().copied().collect(),
        }
    }

    fn channels(&self) -> Vec<Channel> {
        if self.senders.is_empty() {
            Vec::new()
        } else {
            vec![Channel::Email]
        }
    }

    fn from(&self, class: EmailClass) -> Option<&str> {
        self.senders.get(&class).map(String::as_str)
    }

    fn deliver<'a>(&'a self, email: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        async move {
            match self.send(email).await {
                Ok(message) => Delivery::Sent { message },
                Err(refusal) => refusal.delivery(email.class),
            }
        }
        .boxed()
    }
}

impl SmtpRefusal {
    fn delivery(self, class: EmailClass) -> Delivery {
        let status = match self {
            Self::Credentials { code } => {
                error!(status = code, ?class, "SMTP server refused the credentials");
                Some(code)
            }
            Self::Sender { code } => {
                error!(status = code, ?class, "SMTP server refused the sender");
                Some(code)
            }
            Self::Temporary { code } => Some(code),
            Self::Unreachable => {
                warn!(?class, "cannot reach the SMTP server");
                None
            }
            Self::Rejected { code } => {
                return Delivery::Failed {
                    reason: "provider_rejected".into(),
                    status: Some(code),
                };
            }
            Self::Unrenderable => {
                return Delivery::Failed {
                    reason: "unrenderable".into(),
                    status: None,
                };
            }
        };
        Delivery::Retry { wait: None, status }
    }
}

// RFC 6409 assigns port 587 to message submission.
const SUBMISSION_PORT: u16 = 587;
// Port 465 is the implicit TLS submission service (RFC 8314).
const IMPLICIT_TLS_PORT: u16 = 465;

fn check_credentials(config: &NotifierConfig, invalid: &mut Vec<&'static str>) {
    if config.smtp_username.is_none() && config.smtp_password.is_none() {
        return;
    }
    for (value, key) in [
        (config.smtp_username.as_ref(), "notifier.smtp_username"),
        (config.smtp_password.as_ref(), "notifier.smtp_password"),
    ] {
        if value.is_none_or(|value| {
            value.expose().is_empty() || value.expose().chars().any(char::is_control)
        }) {
            invalid.push(key);
        }
    }
}

fn smtp_server(value: &str) -> Option<(Host<String>, u16)> {
    if value.contains("://") || value.chars().any(invalid_setting_char) {
        return None;
    }
    let url = Url::parse(&format!("smtp://{value}")).ok()?;
    if value.contains('@')
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return None;
    }
    // Non-special URL schemes keep opaque hosts; parse again to recognize loopback IPv4.
    let host = Host::parse(url.host_str()?).ok()?;
    Some((host, url.port().unwrap_or(SUBMISSION_PORT)))
}

fn transport(
    config: &NotifierConfig,
    emails: &EmailSettings,
    server: &(Host<String>, u16),
) -> Result<AsyncSmtpTransport<Tokio1Executor>, Error> {
    let host = match &server.0 {
        Host::Domain(domain) => Host::Domain(domain.as_str()),
        Host::Ipv4(address) => Host::Ipv4(*address),
        Host::Ipv6(address) => Host::Ipv6(*address),
    };
    let name = match &host {
        Host::Domain(domain) => (*domain).to_owned(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => address.to_string(),
    };
    let port = server.1;
    let builder = if port == IMPLICIT_TLS_PORT {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&name)?
    } else if loopback_host(&host) {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&name)
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&name)?
    };
    let mut builder = builder.port(port).timeout(Some(emails.provider_timeout));
    if let (Some(username), Some(password)) = (&config.smtp_username, &config.smtp_password) {
        builder = builder.credentials(Credentials::new(
            username.expose().clone(),
            password.expose().clone(),
        ));
    }
    Ok(builder.build())
}

fn message(email: &RenderedEmail) -> Result<(Message, String), SmtpRefusal> {
    let from: Mailbox = email.from.parse().map_err(|_| SmtpRefusal::Unrenderable)?;
    let id = format!("<{}@{}>", Uuid::now_v7(), from.email.domain());
    let mut builder = Message::builder()
        .from(from)
        .to(email.to.parse().map_err(|_| SmtpRefusal::Unrenderable)?)
        .subject(&email.subject)
        .message_id(Some(id.clone()));
    if let Some(reply_to) = &email.reply_to {
        builder = builder.reply_to(reply_to.parse().map_err(|_| SmtpRefusal::Unrenderable)?);
    }
    if let Some(unsubscribe) = &email.unsubscribe {
        builder = builder
            .raw_header(HeaderValue::new(
                HeaderName::new_from_ascii_str("List-Unsubscribe"),
                format!("<{unsubscribe}>"),
            ))
            .raw_header(HeaderValue::new(
                HeaderName::new_from_ascii_str("List-Unsubscribe-Post"),
                "List-Unsubscribe=One-Click".into(),
            ));
    }
    let alternative = MultiPart::alternative()
        .singlepart(SinglePart::plain(email.text.clone()))
        .singlepart(SinglePart::html(email.html.clone()));
    let mut related = MultiPart::related().multipart(alternative);
    for image in &email.inline_images {
        let part = Attachment::new_inline(image.name.into()).body(
            image.png.to_vec(),
            ContentType::parse("image/png").map_err(|_| SmtpRefusal::Unrenderable)?,
        );
        related = related.singlepart(part);
    }
    let message = builder
        .multipart(related)
        .map_err(|_| SmtpRefusal::Unrenderable)?;
    Ok((message, id))
}

fn refusal(error: Error) -> SmtpRefusal {
    let Some(code) = error.status().map(u16::from) else {
        return SmtpRefusal::Unreachable;
    };
    let text = error.source().map(|source| source.to_string());
    classify(code, text.as_deref().unwrap_or_default())
}

fn classify(code: u16, reply: &str) -> SmtpRefusal {
    let enhanced = enhanced_status(reply);
    if matches!(code, 530 | 534 | 535) || matches!(enhanced, Some((5, 7, 8 | 9))) {
        SmtpRefusal::Credentials { code }
    } else if matches!(code, 550 | 551 | 553) && matches!(enhanced, Some((5, 1, 7 | 8) | (5, 7, _)))
    {
        SmtpRefusal::Sender { code }
    } else if (400..500).contains(&code) {
        SmtpRefusal::Temporary { code }
    } else {
        SmtpRefusal::Rejected { code }
    }
}

fn enhanced_status(reply: &str) -> Option<(u16, u16, u16)> {
    let mut fields = reply.split_whitespace().next()?.split('.');
    let mut number = || {
        let value = fields.next()?;
        (!value.is_empty() && value.len() <= 3 && value.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| value.parse().ok())
            .flatten()
    };
    let status = (number()?, number()?, number()?);
    fields.next().is_none().then_some(status)
}

#[cfg(test)]
mod tests {
    use super::{SmtpRefusal, classify};
    use crate::{Delivery, EmailClass};

    #[test]
    fn smtp_reply_codes_classify_refusals_and_delivery() {
        use SmtpRefusal::{Credentials, Rejected, Sender, Temporary};
        let failed = |code| Delivery::Failed {
            reason: "provider_rejected".into(),
            status: Some(code),
        };
        for (code, reply, refusal, delivery) in [
            (530, "", Credentials { code: 530 }, retry(530)),
            (534, "", Credentials { code: 534 }, retry(534)),
            (535, "", Credentials { code: 535 }, retry(535)),
            (
                550,
                "5.7.8 bad password",
                Credentials { code: 550 },
                retry(550),
            ),
            (
                550,
                "5.7.9 app password required",
                Credentials { code: 550 },
                retry(550),
            ),
            (553, "", Rejected { code: 553 }, failed(553)),
            (
                553,
                "5.1.3 bad recipient",
                Rejected { code: 553 },
                failed(553),
            ),
            (553, "5.1.7 bad sender", Sender { code: 553 }, retry(553)),
            (550, "5.1.7 bad sender", Sender { code: 550 }, retry(550)),
            (551, "5.1.8 bad domain", Sender { code: 551 }, retry(551)),
            (550, "5.7.1 policy", Sender { code: 550 }, retry(550)),
            (421, "4.3.0 later", Temporary { code: 421 }, retry(421)),
            (
                550,
                "5.1.1 no recipient",
                Rejected { code: 550 },
                failed(550),
            ),
        ] {
            let classified = classify(code, reply);
            assert_eq!(classified, refusal);
            assert_eq!(classified.delivery(EmailClass::Security), delivery);
        }
        assert_eq!(
            SmtpRefusal::Unreachable.delivery(EmailClass::Security),
            Delivery::Retry {
                wait: None,
                status: None
            }
        );
        assert_eq!(
            SmtpRefusal::Unrenderable.delivery(EmailClass::Security),
            Delivery::Failed {
                reason: "unrenderable".into(),
                status: None
            }
        );
    }

    fn retry(code: u16) -> Delivery {
        Delivery::Retry {
            wait: None,
            status: Some(code),
        }
    }
}
