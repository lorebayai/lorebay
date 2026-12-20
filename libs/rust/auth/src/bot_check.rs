use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_config::FieldPresence;
use lorebay_types::Secret;
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::AuthState;
use crate::problem::{AuthProblem, bot_check_failed};

const BOT_CHECK_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_TOKEN_BYTES: usize = 4096;
const MAX_REPLY_BYTES: usize = 16 * 1024;

/// Proves a sign-up, a password sign-in or a recovery comes from a person.
pub trait BotCheck: Send + Sync {
    fn capabilities(&self) -> BotCheckCapabilities;

    /// The key the page's challenge widget uses, when the check has one.
    fn site_key(&self) -> Option<&str>;

    /// Checks the challenge's token, given the requester's address when known.
    fn verify<'a>(&'a self, token: &'a str, remote: Option<IpAddr>) -> BoxFuture<'a, Result<bool>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BotCheckCapabilities {
    pub provider: Option<String>,
    pub site_key: Option<String>,
}

/// Runs no check: every request passes.
pub struct NoBotCheck;

impl BotCheck for NoBotCheck {
    fn capabilities(&self) -> BotCheckCapabilities {
        BotCheckCapabilities {
            provider: None,
            site_key: None,
        }
    }

    fn site_key(&self) -> Option<&str> {
        None
    }

    fn verify<'a>(
        &'a self,
        _token: &'a str,
        _remote: Option<IpAddr>,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(true)).boxed()
    }
}

/// Configuration for the server's signed-out bot check.
#[derive(Clone, Default, Deserialize, TypedBuilder)]
#[serde(from = "RawBotCheckConfig")]
#[builder(field_defaults(setter(into)))]
pub struct BotCheckConfig {
    #[builder(default = BotCheckProvider::None)]
    pub provider: BotCheckProvider,
    #[builder(default = None)]
    pub site_key: Option<String>,
    #[builder(default = None)]
    pub secret_key: Option<Secret<String>>,
    #[builder(default = None)]
    pub verify_url: Option<String>,
    #[builder(default = Vec::new(), setter(skip))]
    invalid_keys: Vec<&'static str>,
}

impl fmt::Debug for BotCheckConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BotCheckConfig")
            .field("provider", &self.provider)
            .field("site_key", &self.site_key)
            .field("invalid_keys", &self.invalid_keys)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BotCheckProvider {
    Hcaptcha,
    #[default]
    None,
    Turnstile,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawBotCheckConfig {
    provider: FieldPresence,
    site_key: FieldPresence,
    secret_key: FieldPresence,
    verify_url: FieldPresence,
}

impl From<RawBotCheckConfig> for BotCheckConfig {
    fn from(raw: RawBotCheckConfig) -> Self {
        let mut invalid_keys = Vec::new();
        Self {
            provider: configured_value(raw.provider, "bot_check.provider", &mut invalid_keys)
                .unwrap_or_default(),
            site_key: configured_value(raw.site_key, "bot_check.site_key", &mut invalid_keys),
            secret_key: configured_value(raw.secret_key, "bot_check.secret_key", &mut invalid_keys),
            verify_url: configured_value(raw.verify_url, "bot_check.verify_url", &mut invalid_keys),
            invalid_keys,
        }
    }
}

fn configured_value<T: DeserializeOwned>(
    raw: FieldPresence,
    key: &'static str,
    invalid: &mut Vec<&'static str>,
) -> Option<T> {
    let FieldPresence::Present(value) = raw else {
        return None;
    };
    serde_json::from_value(value)
        .inspect_err(|_| invalid.push(key))
        .ok()
}

/// Selects the configured provider, or logs invalid settings and starts with checks off.
pub fn default_bot_check(config: &BotCheckConfig) -> Arc<dyn BotCheck> {
    if !config.invalid_keys.is_empty() {
        for key in &config.invalid_keys {
            tracing::error!(key = %key, "bot checks disabled by invalid configuration");
        }
    } else if config.provider != BotCheckProvider::None {
        match build_provider(config) {
            Ok(check) => return check,
            Err(error) => {
                tracing::error!(key = %error, "bot checks disabled by invalid configuration");
            }
        }
    }
    Arc::new(NoBotCheck)
}

fn build_provider(config: &BotCheckConfig) -> Result<Arc<dyn BotCheck>> {
    let site_key = config
        .site_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("bot_check.site_key"))?;
    let secret_key = config
        .secret_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("bot_check.secret_key"))?;
    let verify_url = config.verify_url.as_deref();
    match config.provider {
        BotCheckProvider::Hcaptcha => Ok(Arc::new(HcaptchaBotCheck::new(
            site_key, secret_key, verify_url,
        )?)),
        BotCheckProvider::Turnstile => Ok(Arc::new(TurnstileBotCheck::new(
            site_key, secret_key, verify_url,
        )?)),
        BotCheckProvider::None => Ok(Arc::new(NoBotCheck)),
    }
}

/// Verifies Turnstile challenge tokens.
#[derive(Debug)]
pub struct TurnstileBotCheck(SiteVerify);

impl TurnstileBotCheck {
    pub fn new(
        site_key: String,
        secret_key: Secret<String>,
        verify_url: Option<&str>,
    ) -> Result<Self> {
        let url = verify_url.unwrap_or("https://challenges.cloudflare.com/turnstile/v0/siteverify");
        SiteVerify::new(site_key, secret_key, url).map(Self)
    }
}

impl BotCheck for TurnstileBotCheck {
    fn capabilities(&self) -> BotCheckCapabilities {
        self.0.capabilities("turnstile")
    }

    fn site_key(&self) -> Option<&str> {
        Some(&self.0.site_key)
    }

    fn verify<'a>(&'a self, token: &'a str, remote: Option<IpAddr>) -> BoxFuture<'a, Result<bool>> {
        self.0.verify(token, remote, None).boxed()
    }
}

/// Verifies hCaptcha challenge tokens and binds them to the configured site key.
#[derive(Debug)]
pub struct HcaptchaBotCheck(SiteVerify);

impl HcaptchaBotCheck {
    pub fn new(
        site_key: String,
        secret_key: Secret<String>,
        verify_url: Option<&str>,
    ) -> Result<Self> {
        let url = verify_url.unwrap_or("https://api.hcaptcha.com/siteverify");
        SiteVerify::new(site_key, secret_key, url).map(Self)
    }
}

impl BotCheck for HcaptchaBotCheck {
    fn capabilities(&self) -> BotCheckCapabilities {
        self.0.capabilities("hcaptcha")
    }

    fn site_key(&self) -> Option<&str> {
        Some(&self.0.site_key)
    }

    fn verify<'a>(&'a self, token: &'a str, remote: Option<IpAddr>) -> BoxFuture<'a, Result<bool>> {
        self.0.verify(token, remote, self.site_key()).boxed()
    }
}

struct SiteVerify {
    site_key: String,
    secret_key: Secret<String>,
    url: Url,
    client: Client,
}

impl fmt::Debug for SiteVerify {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SiteVerify")
            .field("site_key", &self.site_key)
            .finish_non_exhaustive()
    }
}

impl SiteVerify {
    fn new(site_key: String, secret_key: Secret<String>, url: &str) -> Result<Self> {
        ensure!(valid_key(&site_key), "bot_check.site_key");
        ensure!(valid_key(secret_key.expose()), "bot_check.secret_key");
        let url = Url::parse(url).map_err(|_| anyhow::anyhow!("bot_check.verify_url"))?;
        ensure!(valid_verify_url(&url), "bot_check.verify_url");
        // Never forward the form to a redirect destination or send loopback HTTP through a proxy.
        let mut builder = Client::builder()
            .timeout(BOT_CHECK_TIMEOUT)
            .connect_timeout(Duration::from_secs(3))
            .redirect(Policy::none());
        if url.scheme() == "http" {
            builder = builder.no_proxy();
        }
        let client = builder
            .build()
            .map_err(|_| anyhow::anyhow!("bot_check.verify_url"))?;
        Ok(Self {
            site_key,
            secret_key,
            url,
            client,
        })
    }

    fn capabilities(&self, provider: &str) -> BotCheckCapabilities {
        BotCheckCapabilities {
            provider: Some(provider.to_owned()),
            site_key: Some(self.site_key.clone()),
        }
    }

    async fn verify(
        &self,
        token: &str,
        remote: Option<IpAddr>,
        site_key: Option<&str>,
    ) -> Result<bool> {
        let remote = remote.map(|address| address.to_string());
        let mut form = vec![
            ("secret", self.secret_key.expose().as_str()),
            ("response", token),
        ];
        form.extend(remote.as_deref().map(|value| ("remoteip", value)));
        form.extend(site_key.map(|value| ("sitekey", value)));
        self.siteverify(&form).await.map_err(|error| {
            let error = error.without_url();
            tracing::warn!(%error, "bot check request failed");
            error.into()
        })
    }

    async fn siteverify(&self, form: &[(&str, &str)]) -> reqwest::Result<bool> {
        let mut response = self.client.post(self.url.clone()).form(form).send().await?;
        if response.status() != StatusCode::OK
            || response
                .content_length()
                .is_some_and(|length| length > MAX_REPLY_BYTES as u64)
        {
            return Ok(false);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if chunk.len() > MAX_REPLY_BYTES - body.len() {
                return Ok(false);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice::<SiteVerifyReply>(&body).is_ok_and(|reply| reply.success))
    }
}

#[derive(Deserialize)]
struct SiteVerifyReply {
    success: bool,
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && !key
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

fn valid_verify_url(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    (url.scheme() == "https" || url.scheme() == "http" && loopback)
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

pub(crate) async fn verify_bot_check(
    state: &AuthState,
    token: Option<&Secret<String>>,
    address: Option<IpAddr>,
) -> Result<(), AuthProblem> {
    if state.bot_check.capabilities().provider.is_none() {
        return Ok(());
    }
    let token = token
        .map(Secret::expose)
        .filter(|token| {
            token.len() <= MAX_TOKEN_BYTES
                && !token.trim().is_empty()
                && !token.chars().any(char::is_control)
        })
        .ok_or_else(bot_check_failed)?;
    match timeout(BOT_CHECK_TIMEOUT, state.bot_check.verify(token, address)).await {
        Ok(Ok(true)) => Ok(()),
        Ok(Ok(false)) => Err(bot_check_failed()),
        _ => {
            tracing::warn!("bot check could not be completed");
            Err(bot_check_failed())
        }
    }
}
