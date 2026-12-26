use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, Validation, decode, decode_header};
use lorebay_types::{Clock, Secret, unix_millis};
use serde::Deserialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

use crate::{Config, IssuerConfig, Settings};

use keys::{KeysError, SigningKeys};

pub(crate) use claims::{OutsideToken, valid_method};

mod claims;
mod keys;

/// The configured outside issuers, each with its own key cache.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(
    builder_method(vis = "pub(self)"),
    builder_type(vis = "pub(self)"),
    field_defaults(setter(into))
)]
pub struct OutsideTokens {
    issuers: Vec<Issuer>,
    /// How far an issuer's clock may differ.
    skew: Duration,
}

impl OutsideTokens {
    pub(crate) fn new(config: &Config, settings: &Settings) -> Result<Self> {
        let issuers = config
            .issuers
            .iter()
            .map(|config| {
                let lifetime = settings.access_token_lifetime;
                let url = config.jwks_uri.clone();
                let keys =
                    SigningKeys::new(url, lifetime, &settings.provider).with_context(|| {
                        format!(
                            "could not initialize the signing key client for {}",
                            config.issuer
                        )
                    })?;
                Ok(Issuer::builder().config(config.clone()).keys(keys).build())
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::builder()
            .issuers(issuers)
            .skew(settings.clock.skew)
            .build())
    }

    pub(crate) fn issuers(&self) -> impl Iterator<Item = &str> {
        self.issuers
            .iter()
            .map(|issuer| issuer.config.issuer.as_str())
    }

    /// `Ok(None)` for a token no configured issuer signed.
    pub(crate) async fn verify(
        &self,
        bearer: &Secret<String>,
        clock: &dyn Clock,
    ) -> Result<Option<OutsideToken>> {
        let token = bearer.expose();
        let Ok(header) = decode_header(token) else {
            return Ok(None);
        };
        let (algorithm @ (Algorithm::ES256 | Algorithm::RS256), Some(kid)) =
            (header.alg, header.kid.as_deref())
        else {
            return Ok(None);
        };
        let Some(iss) = unverified_issuer(token) else {
            return Ok(None);
        };
        let Some(issuer) = self
            .issuers
            .iter()
            .find(|issuer| issuer.config.issuer == iss)
        else {
            return Ok(None);
        };
        let (key_algorithm, key) = match issuer.keys.key(kid).await {
            Ok(key) => key,
            Err(KeysError::Unknown) => return Ok(None),
            Err(KeysError::Unavailable) => {
                return Err(anyhow!("could not fetch the signing keys of {iss}"));
            }
        };
        if key_algorithm != algorithm {
            return Ok(None);
        }
        let mut validation = Validation::new(algorithm);
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.set_issuer(&[&iss]);
        validation.set_audience(&[&issuer.config.audience]);
        validation.set_required_spec_claims(&REQUIRED_CLAIMS);
        let Ok(verified) = decode::<Map<String, Value>>(token, &key, &validation) else {
            return Ok(None);
        };
        if !valid_time(&verified.claims, clock, self.skew)? {
            return Ok(None);
        }
        Ok(OutsideToken::from_claims(&issuer.config, &verified.claims))
    }
}

const REQUIRED_CLAIMS: [&str; 4] = ["iss", "sub", "aud", "exp"];

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Issuer {
    config: IssuerConfig,
    keys: SigningKeys,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TokenIssuer {
    iss: String,
}

fn unverified_issuer(token: &str) -> Option<String> {
    let payload = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
    if payload.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    let issuer: TokenIssuer = serde_json::from_slice(&payload).ok()?;
    Some(issuer.iss)
}

fn valid_time(claims: &Map<String, Value>, clock: &dyn Clock, skew: Duration) -> Result<bool> {
    let skew = skew.as_secs();
    let now = u64::try_from(unix_millis(clock.now())? / 1000)?;
    Ok(claims
        .get("exp")
        .and_then(Value::as_u64)
        .is_some_and(|exp| exp.saturating_add(skew) > now)
        && claims.get("nbf").is_none_or(|nbf| {
            nbf.as_u64()
                .is_some_and(|nbf| nbf.saturating_sub(skew) <= now)
        }))
}
