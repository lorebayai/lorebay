use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::Secret;
use reqwest::{Client, ClientBuilder, StatusCode, redirect::Policy};
use serde::de::{
    DeserializeOwned, Error as DeserializeError, MapAccess, SeqAccess, Visitor,
    value::MapAccessDeserializer,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::Url;

use crate::problem::{AuthProblem, bot_check_failed};
use crate::telemetry::{AuthFlow, AuthOutcome, record};
use crate::{AuthState, ProviderSettings};

const MAX_TOKEN_BYTES: usize = 4096;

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
#[derive(Clone, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BotCheckConfig {
    #[builder(default = BotCheckProvider::None)]
    pub provider: BotCheckProvider,
    #[builder(default = None)]
    pub site_key: Option<String>,
    #[builder(default = None)]
    pub secret_key: Option<Secret<String>>,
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

/// Distinguishes an omitted key from an explicit value, including JSON `null`.
#[derive(Default)]
enum FieldPresence {
    #[default]
    Absent,
    Present(Value),
}

impl<'de> Deserialize<'de> for FieldPresence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<Value>::deserialize(deserializer)
            .map(|value| Self::Present(value.unwrap_or(Value::Null)))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawBotCheckConfig {
    provider: FieldPresence,
    site_key: FieldPresence,
    secret_key: FieldPresence,
}

impl<'de> Deserialize<'de> for BotCheckConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BotCheckConfigVisitor)
    }
}

struct BotCheckConfigVisitor;

impl<'de> Visitor<'de> for BotCheckConfigVisitor {
    type Value = BotCheckConfig;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bot check configuration object")
    }

    fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
        // Keep the configuration loader's unknown-key checks on objects.
        RawBotCheckConfig::deserialize(MapAccessDeserializer::new(map)).map(Into::into)
    }

    fn visit_unit<E: DeserializeError>(self) -> Result<Self::Value, E> {
        Ok(BotCheckConfig {
            invalid_keys: vec!["bot_check"],
            ..BotCheckConfig::default()
        })
    }

    fn visit_bool<E: DeserializeError>(self, _: bool) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_i64<E: DeserializeError>(self, _: i64) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_i128<E: DeserializeError>(self, _: i128) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_u64<E: DeserializeError>(self, _: u64) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_u128<E: DeserializeError>(self, _: u128) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_f64<E: DeserializeError>(self, _: f64) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_str<E: DeserializeError>(self, _: &str) -> Result<Self::Value, E> {
        self.visit_unit()
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        while seq.next_element::<Value>()?.is_some() {}
        self.visit_unit()
    }
}

impl From<RawBotCheckConfig> for BotCheckConfig {
    fn from(raw: RawBotCheckConfig) -> Self {
        let mut invalid_keys = Vec::new();
        Self {
            provider: configured_value(raw.provider, "bot_check.provider", &mut invalid_keys)
                .unwrap_or_default(),
            site_key: configured_value(raw.site_key, "bot_check.site_key", &mut invalid_keys),
            secret_key: configured_value(raw.secret_key, "bot_check.secret_key", &mut invalid_keys),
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
pub fn default_bot_check(
    config: &BotCheckConfig,
    provider: &ProviderSettings,
) -> Arc<dyn BotCheck> {
    let invalid = invalid_settings(config);
    if !invalid.is_empty() {
        for key in invalid {
            tracing::error!(key = %key, "bot checks disabled by invalid configuration");
        }
    } else if config.provider != BotCheckProvider::None {
        match build_provider(config, provider) {
            Ok(check) => return check,
            Err(error) => {
                tracing::error!(key = %error, "bot checks disabled by invalid configuration");
            }
        }
    }
    Arc::new(NoBotCheck)
}

fn invalid_settings(config: &BotCheckConfig) -> Vec<&'static str> {
    let mut invalid = config.invalid_keys.clone();
    if config.provider != BotCheckProvider::None {
        let site_key = config.site_key.as_deref();
        let secret_key = config.secret_key.as_ref().map(Secret::expose);
        for (valid, key) in [
            (site_key.is_some_and(valid_key), "bot_check.site_key"),
            (
                secret_key.is_some_and(|key| valid_key(key)),
                "bot_check.secret_key",
            ),
        ] {
            if !valid && !invalid.contains(&key) {
                invalid.push(key);
            }
        }
    }
    invalid
}

fn build_provider(
    config: &BotCheckConfig,
    provider: &ProviderSettings,
) -> Result<Arc<dyn BotCheck>> {
    let site_key = config
        .site_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("bot_check.site_key"))?;
    let secret_key = config
        .secret_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("bot_check.secret_key"))?;
    match config.provider {
        BotCheckProvider::Hcaptcha => Ok(Arc::new(HcaptchaBotCheck::with_provider(
            site_key, secret_key, provider,
        )?)),
        BotCheckProvider::Turnstile => Ok(Arc::new(TurnstileBotCheck::with_provider(
            site_key, secret_key, provider,
        )?)),
        BotCheckProvider::None => Ok(Arc::new(NoBotCheck)),
    }
}

/// Verifies Turnstile challenge tokens.
#[derive(Debug)]
pub struct TurnstileBotCheck(SiteVerify);

impl TurnstileBotCheck {
    pub fn new(site_key: String, secret_key: Secret<String>) -> Result<Self> {
        Self::with_provider(site_key, secret_key, &ProviderSettings::default())
    }

    fn with_provider(
        site_key: String,
        secret_key: Secret<String>,
        provider: &ProviderSettings,
    ) -> Result<Self> {
        let url = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
        SiteVerify::new(site_key, secret_key, (url, provider)).map(Self)
    }

    #[cfg(test)]
    fn with_test_url(site_key: String, secret_key: Secret<String>, url: &str) -> Result<Self> {
        SiteVerify::new_no_proxy(site_key, secret_key, url).map(Self)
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
    pub fn new(site_key: String, secret_key: Secret<String>) -> Result<Self> {
        Self::with_provider(site_key, secret_key, &ProviderSettings::default())
    }

    fn with_provider(
        site_key: String,
        secret_key: Secret<String>,
        provider: &ProviderSettings,
    ) -> Result<Self> {
        let url = "https://api.hcaptcha.com/siteverify";
        SiteVerify::new(site_key, secret_key, (url, provider)).map(Self)
    }

    #[cfg(test)]
    fn with_test_url(site_key: String, secret_key: Secret<String>, url: &str) -> Result<Self> {
        SiteVerify::new_no_proxy(site_key, secret_key, url).map(Self)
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
    /// The largest reply in bytes.
    reply: usize,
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
    fn new(
        site_key: String,
        secret_key: Secret<String>,
        (url, provider): (&str, &ProviderSettings),
    ) -> Result<Self> {
        let client = Self::client_builder(provider.timeout).build()?;
        Self::with_client(site_key, secret_key, url, (client, provider.reply))
    }

    #[cfg(test)]
    fn new_no_proxy(site_key: String, secret_key: Secret<String>, url: &str) -> Result<Self> {
        let provider = ProviderSettings::default();
        Self::with_client(
            site_key,
            secret_key,
            url,
            (
                Self::client_builder(provider.timeout).no_proxy().build()?,
                provider.reply,
            ),
        )
    }

    fn client_builder(timeout: Duration) -> ClientBuilder {
        // Never forward the form to a redirect destination.
        Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(3))
            .redirect(Policy::none())
    }

    fn with_client(
        site_key: String,
        secret_key: Secret<String>,
        url: &str,
        (client, reply): (Client, usize),
    ) -> Result<Self> {
        ensure!(valid_key(&site_key), "bot_check.site_key");
        ensure!(valid_key(secret_key.expose()), "bot_check.secret_key");
        let url = Url::parse(url)?;
        Ok(Self {
            site_key,
            secret_key,
            url,
            client,
            reply,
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
                .is_some_and(|length| length > self.reply as u64)
        {
            return Ok(false);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if chunk.len() > self.reply - body.len() {
                return Ok(false);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body.trim_ascii_start().starts_with(b"{")
            && serde_json::from_slice::<SiteVerifyReply>(&body).is_ok_and(|reply| reply.success))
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

pub(crate) async fn verify_bot_check(
    state: &AuthState,
    token: Option<&Secret<String>>,
    address: Option<IpAddr>,
) -> Result<(), AuthProblem> {
    if state.bot_check.capabilities().provider.is_none() {
        return Ok(());
    }
    let result = verify_with_provider(state, token, address).await;
    let outcome = if result.is_ok() {
        AuthOutcome::Ok
    } else {
        AuthOutcome::Denied
    };
    record(AuthFlow::BotCheck, outcome, None);
    result
}

async fn verify_with_provider(
    state: &AuthState,
    token: Option<&Secret<String>>,
    address: Option<IpAddr>,
) -> Result<(), AuthProblem> {
    let token = token
        .map(Secret::expose)
        .filter(|token| {
            token.len() <= MAX_TOKEN_BYTES
                && !token.trim().is_empty()
                && !token.chars().any(char::is_control)
        })
        .ok_or_else(bot_check_failed)?;
    let wait = state.settings.provider.timeout;
    match timeout(wait, state.bot_check.verify(token, address)).await {
        Ok(Ok(true)) => Ok(()),
        Ok(Ok(false)) => Err(bot_check_failed()),
        _ => {
            tracing::warn!("bot check could not be completed");
            Err(bot_check_failed())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::IpAddr;
    use std::sync::Arc;

    use lorebay_types::Secret;
    use serde_json::json;
    use url::form_urlencoded;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::{BotCheck, HcaptchaBotCheck, RawBotCheckConfig, TurnstileBotCheck};

    #[test]
    fn raw_bot_check_config_fields_match_configuration_manual() {
        // Any new field needs its docs/reference/server-owners/configuration.md row and a matching entry in server config tests.
        let RawBotCheckConfig {
            provider: _,
            site_key: _,
            secret_key: _,
        } = RawBotCheckConfig::default();
    }

    #[tokio::test]
    async fn bot_providers_accept_only_successful_verification() {
        let remote: IpAddr = "192.0.2.31".parse().unwrap();
        let server = MockServer::start().await;
        let uri = format!("{}/siteverify", server.uri());
        let turnstile: Arc<dyn BotCheck> = Arc::new(
            TurnstileBotCheck::with_test_url(
                "widget-key".into(),
                Secret::from("verify-key".to_owned()),
                &uri,
            )
            .unwrap(),
        );
        let hcaptcha: Arc<dyn BotCheck> = Arc::new(
            HcaptchaBotCheck::with_test_url(
                "widget-key".into(),
                Secret::from("verify-key".to_owned()),
                &uri,
            )
            .unwrap(),
        );
        for (check, name, expect_sitekey) in [
            (turnstile, "turnstile", false),
            (hcaptcha, "hcaptcha", true),
        ] {
            assert_eq!(check.capabilities().provider.as_deref(), Some(name));
            assert_eq!(check.site_key(), Some("widget-key"));
            check_provider_replies(&server, check.as_ref(), remote, expect_sitekey).await;
        }
    }

    async fn check_provider_replies(
        server: &MockServer,
        check: &dyn BotCheck,
        remote: IpAddr,
        expect_sitekey: bool,
    ) {
        let redirect = format!("{}/verify-again", server.uri());
        for (status, body, accepted) in [
            (200, json!({"success":true}), true),
            (200, json!({"success":false}), false),
            (200, json!([true]), false),
            (503, json!({"success":true}), false),
            (302, json!({"success":true}), false),
        ] {
            let mut reply = ResponseTemplate::new(status).set_body_json(body);
            if status == 302 {
                reply = reply.insert_header("Location", redirect.as_str());
            }
            Mock::given(method("POST"))
                .and(path("/siteverify"))
                .respond_with(reply)
                .expect(1)
                .mount(server)
                .await;
            assert_eq!(
                check.verify("challenge+token", Some(remote)).await.unwrap(),
                accepted
            );
            let requests = server.received_requests().await.unwrap();
            assert_eq!(
                requests.len(),
                1,
                "verification keeps the form at the configured destination"
            );
            let form: BTreeMap<_, _> = form_urlencoded::parse(&requests[0].body).collect();
            for (field, value) in [
                ("secret", "verify-key"),
                ("response", "challenge+token"),
                ("remoteip", "192.0.2.31"),
            ] {
                assert_eq!(form.get(field).map(AsRef::as_ref), Some(value));
            }
            assert_eq!(
                form.get("sitekey").map(AsRef::as_ref),
                expect_sitekey.then_some("widget-key")
            );
            server.verify().await;
            server.reset().await;
        }
    }
}
