use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use httpdate::parse_http_date;
use lorebay_types::Secret;
use reqwest::header::RETRY_AFTER;
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use thiserror::Error;
use tracing::{error, warn};
use url::Url;

use crate::email::valid_email_url_base;
use crate::{
    Channel, Delivery, EmailClass, EmailSettings, Notifier, NotifierCapabilities, NotifierConfig,
    RenderedEmail,
};

pub const MAILGUN_API_URL: &str = "https://api.mailgun.net";
/// The provider answers 420 over its hourly sending limit.
const SENDING_LIMIT: u16 = 420;

#[derive(Debug, Error)]
pub enum NotifierError {
    #[error(transparent)]
    Client(#[from] reqwest::Error),
}

/// Sends through Mailgun's messages API over HTTPS, one sending identity per class.
pub struct MailgunNotifier {
    client: Client,
    api_url: Option<Url>,
    senders: BTreeMap<EmailClass, Sender>,
    max_reply_bytes: usize,
}

impl MailgunNotifier {
    /// Logs invalid config keys and omits the affected class from email delivery.
    pub fn new(config: &NotifierConfig, emails: &EmailSettings) -> Result<Self, NotifierError> {
        let mut senders: BTreeMap<_, _> = [
            (
                EmailClass::Activity,
                config.activity_from.as_deref(),
                config.activity_key.as_ref(),
                "notifier.activity_from",
                "notifier.activity_key",
            ),
            (
                EmailClass::Security,
                config.security_from.as_deref(),
                config.security_key.as_ref(),
                "notifier.security_from",
                "notifier.security_key",
            ),
            (
                EmailClass::Transactional,
                config.transactional_from.as_deref(),
                config.transactional_key.as_ref(),
                "notifier.transactional_from",
                "notifier.transactional_key",
            ),
        ]
        .into_iter()
        .filter_map(|(class, from, key, from_setting, key_setting)| {
            Some((
                class,
                Sender::configured(from, key, from_setting, key_setting)?,
            ))
        })
        .collect();
        let api_url = config.mailgun_api_url.clone().filter(|url| {
            if valid_email_url_base(url) {
                return true;
            }
            error!(
                key = "notifier.mailgun_api_url",
                "email delivery disabled by invalid configuration"
            );
            senders.clear();
            false
        });
        // A redirect could forward the rendered email to a different endpoint.
        let mut client = Client::builder()
            .timeout(emails.provider_timeout)
            .redirect(Policy::none());
        if api_url.as_ref().is_some_and(|url| url.scheme() == "http") {
            // An inherited proxy could carry plaintext mail and keys off loopback.
            client = client.no_proxy();
        }
        Ok(Self {
            client: client.build()?,
            api_url,
            senders,
            max_reply_bytes: emails.provider_reply,
        })
    }
}

impl Notifier for MailgunNotifier {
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
        self.senders.get(&class).map(|sender| sender.from.as_str())
    }

    /// Refuses envelopes without the class's configured From as `unrenderable`.
    fn deliver<'a>(&'a self, email: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        async move {
            let Some(sender) = self
                .senders
                .get(&email.class)
                .filter(|sender| sender.from == email.from)
            else {
                return Delivery::Failed {
                    reason: "unrenderable".into(),
                    status: None,
                };
            };
            let base = self.api_url.as_ref().map_or(MAILGUN_API_URL, Url::as_str);
            let url = format!(
                "{}/v3/{}/messages",
                base.trim_end_matches('/'),
                sender.domain
            );
            let Ok(form) = message_form(email) else {
                return Delivery::Failed {
                    reason: "unrenderable".into(),
                    status: None,
                };
            };
            match self
                .client
                .post(url)
                .basic_auth(API_USERNAME, Some(sender.key.expose()))
                .multipart(form)
                .send()
                .await
            {
                Ok(response) => response_outcome(response, email.class, self.max_reply_bytes).await,
                Err(_) => Delivery::Retry {
                    wait: None,
                    status: None,
                },
            }
        }
        .boxed()
    }
}

const API_USERNAME: &str = "api";
// The provider's string limit, and the most the stored column's CHECK holds.
const PROVIDER_MESSAGE_MAX_CHARS: usize = 256;
const TRACKING_DISABLED: &str = "no";

#[derive(Deserialize)]
struct Receipt {
    id: String,
}

struct Sender {
    from: String,
    domain: String,
    key: Secret<String>,
}

impl Sender {
    fn configured(
        address: Option<&str>,
        key: Option<&Secret<String>>,
        from_setting: &'static str,
        key_setting: &'static str,
    ) -> Option<Self> {
        let domain = address.and_then(sending_domain);
        let key = key.filter(|key| {
            !key.expose().is_empty() && !key.expose().chars().any(invalid_setting_char)
        });
        if domain.is_none() {
            error!(
                key = from_setting,
                "email class disabled by missing or invalid configuration"
            );
        }
        if key.is_none() {
            error!(
                key = key_setting,
                "email class disabled by missing or invalid configuration"
            );
        }
        Some(Self {
            from: format!("Lorebay <{}>", address?),
            domain: domain?.to_owned(),
            key: key?.clone(),
        })
    }
}

fn invalid_setting_char(character: char) -> bool {
    character.is_whitespace() || character.is_control()
}

fn message_form(email: &RenderedEmail) -> Result<Form, reqwest::Error> {
    let form = Form::new()
        .text("from", email.from.clone())
        .text("to", email.to.clone())
        .text("subject", email.subject.clone())
        .text("text", email.text.clone())
        .text("html", email.html.clone())
        .text("o:tracking", TRACKING_DISABLED)
        .text("o:tracking-clicks", TRACKING_DISABLED)
        .text("o:tracking-opens", TRACKING_DISABLED);
    let form = email.inline_images.iter().try_fold(form, |form, image| {
        let part = Part::bytes(image.png)
            .file_name(image.name)
            .mime_str("image/png")?;
        Ok::<_, reqwest::Error>(form.part("inline", part))
    })?;
    let form = match &email.unsubscribe {
        Some(url) => form
            .text("h:List-Unsubscribe", format!("<{url}>"))
            .text("h:List-Unsubscribe-Post", "List-Unsubscribe=One-Click"),
        None => form,
    };
    Ok(match &email.reply_to {
        Some(reply_to) => form.text("h:Reply-To", reply_to.clone()),
        None => form,
    })
}

async fn response_outcome(response: Response, class: EmailClass, max_bytes: usize) -> Delivery {
    let status = response.status();
    if status == StatusCode::OK {
        // An accepted send must settle even if its ID cannot be stored.
        let message = read_receipt(response, max_bytes)
            .await
            .map(|receipt| receipt.id)
            .filter(|id| {
                id.chars().take(PROVIDER_MESSAGE_MAX_CHARS + 1).count()
                    <= PROVIDER_MESSAGE_MAX_CHARS
                    && !id.contains('\0')
            });
        if message.is_none() {
            error!(%status, "mail provider accepted the email without a usable message ID");
        }
        return Delivery::Sent { message };
    }
    let limited = status == StatusCode::TOO_MANY_REQUESTS || status.as_u16() == SENDING_LIMIT;
    let wait = if limited {
        warn!(%status, ?class, "mail provider is limiting sends");
        response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(retry_after)
    } else if status == StatusCode::FORBIDDEN {
        error!(
            %status,
            ?class,
            "mail provider refused the send: check the credentials, \
             and whether the account is paused or limited"
        );
        None
    } else if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND) {
        error!(%status, ?class, "mail provider refused the credentials");
        None
    } else if status.is_client_error() {
        return Delivery::Failed {
            reason: "provider_rejected".into(),
            status: Some(status.as_u16()),
        };
    } else {
        None
    };
    Delivery::Retry {
        wait,
        status: Some(status.as_u16()),
    }
}

async fn read_receipt(mut response: Response, max_bytes: usize) -> Option<Receipt> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return None;
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > max_bytes - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).ok()
}

fn retry_after(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let deadline = parse_http_date(value).ok()?;
    Some(
        deadline
            .duration_since(SystemTime::now())
            .unwrap_or_default(),
    )
}

fn sending_domain(address: &str) -> Option<&str> {
    let (local, domain) = address.split_once('@')?;
    let valid_local = !local.is_empty()
        && !local
            .chars()
            .any(|character| invalid_setting_char(character) || matches!(character, '<' | '>'));
    let valid_domain = domain.split('.').all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    });
    (valid_local && valid_domain).then_some(domain)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::MAILGUN_API_URL;

    #[test]
    fn configuration_page_mailgun_api_url_matches_code_default() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/configuration.md");
        let text = fs::read_to_string(&page).expect("read docs/configuration.md");
        let default = table_default(&text, "notifier.mailgun_api_url");
        assert_eq!(default, MAILGUN_API_URL);
    }

    fn table_default(markdown: &str, key: &str) -> String {
        let row = markdown
            .lines()
            .find_map(|line| {
                let mut cells = line.trim().strip_prefix('|')?.split('|').map(str::trim);
                let first = cells.next()?;
                let second = cells.next()?;
                (first.strip_prefix('`')?.strip_suffix('`')? == key).then_some(second)
            })
            .unwrap_or_else(|| panic!("missing row for {key} in docs/configuration.md"));
        row.strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .filter(|s| !s.contains('`'))
            .unwrap_or_else(|| panic!("expected backticked default for {key}, found {row}"))
            .to_owned()
    }
}
