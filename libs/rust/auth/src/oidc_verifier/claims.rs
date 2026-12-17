use chrono::{DateTime, Utc};
use lorebay_types::sha256_hex;
use serde::Deserialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

use crate::IssuerConfig;
use crate::token_verifier::{AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD};

/// One `amr` entry: a string (RFC 8176), or an object with its method and time.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum AmrEntry {
    Method(String),
    Timed { method: String, timestamp: i64 },
}

/// What an outside token says once verified.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutsideToken {
    pub(crate) expires_at: DateTime<Utc>,
    pub(crate) issuer: String,
    pub(crate) subject: String,
    pub(crate) session_key: Option<String>,
    /// The primary sign-in: the earliest timed entry, else the first string.
    pub(crate) method: Option<String>,
    /// The primary entry's time, else `auth_time`.
    pub(crate) signed_in_at: Option<DateTime<Utc>>,
    pub(crate) email: Option<String>,
    pub(crate) email_verified: bool,
    pub(crate) name: Option<String>,
    pub(crate) preferred_username: Option<String>,
}

impl OutsideToken {
    pub(super) fn from_claims(config: &IssuerConfig, claims: &Map<String, Value>) -> Option<Self> {
        let issuer = config.issuer.as_str();
        let names = &config.claims;
        let string = |name| claims.get(name).and_then(Value::as_str);
        let identifier = |name| string(name).filter(|value| !value.is_empty());
        let timestamp = |name| claims.get(name).and_then(Value::as_i64);
        let subject = identifier("sub")?;
        let session_key = identifier(&names.session).map(|session| {
            let identity = Value::from([issuer, subject, session]);
            sha256_hex(&identity.to_string())
        });
        let (method, primary_time) = match claims.get(&names.amr).and_then(primary_amr) {
            Some(AmrEntry::Timed { method, timestamp }) => (Some(method), Some(timestamp)),
            Some(AmrEntry::Method(method)) => (Some(method), None),
            None => (None, None),
        };
        let method = method.filter(|method| {
            !method.is_empty()
                && method.len() <= MAX_METHOD_BYTES
                && !matches!(method.as_str(), AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD)
        });
        let signed_in_at = primary_time
            .or_else(|| timestamp("auth_time"))
            .and_then(DateTime::from_timestamp_secs);
        let email_verified = claims
            .get("email_verified")
            .map_or(config.emails_verified, |claim| claim == &Value::Bool(true));
        Some(
            Self::builder()
                .expires_at(timestamp("exp").and_then(DateTime::from_timestamp_secs)?)
                .issuer(issuer)
                .subject(subject)
                .session_key(session_key)
                .method(method)
                .signed_in_at(signed_in_at)
                .email(string("email").map(str::to_owned))
                .email_verified(email_verified)
                .name(string("name").map(str::to_owned))
                .preferred_username(string("preferred_username").map(str::to_owned))
                .build(),
        )
    }
}

const MAX_METHOD_BYTES: usize = 64;

fn primary_amr(claim: &Value) -> Option<AmrEntry> {
    if !claim
        .as_array()?
        .iter()
        .all(|entry| entry.is_string() || entry.is_object())
    {
        return None;
    }
    let entries = Vec::<AmrEntry>::deserialize(claim).ok()?;
    entries.into_iter().min_by_key(|entry| match entry {
        AmrEntry::Timed { timestamp, .. } => (false, *timestamp),
        AmrEntry::Method(_) => (true, 0),
    })
}
