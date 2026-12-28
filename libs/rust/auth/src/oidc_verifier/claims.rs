use chrono::{DateTime, Utc};
use lorebay_types::sha256_hex;
use serde::Deserialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

use crate::fresh_sign_in::AuthTimeProof;
use crate::token_verifier::{AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD};
use crate::{ClaimsConfig, IssuerConfig};

/// One `amr` entry: a string (RFC 8176), or an object with its method and time.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum AmrEntry {
    Method(String),
    Timed { method: String, timestamp: i64 },
}

impl AmrEntry {
    fn method(&self) -> &str {
        match self {
            Self::Method(method) | Self::Timed { method, .. } => method,
        }
    }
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
    pub(crate) auth_time: AuthTimeProof,
    pub(crate) qualifying: Option<(String, DateTime<Utc>)>,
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
        let entries = claims
            .get(&names.amr)
            .and_then(amr_entries)
            .unwrap_or_default();
        let primary = primary_amr(&entries);
        let method = primary
            .map(AmrEntry::method)
            .filter(|method| valid_method(method))
            .map(str::to_owned);
        let primary_time = match primary {
            Some(AmrEntry::Timed { timestamp, .. }) => Some(*timestamp),
            _ => None,
        };
        let auth_time = timestamp("auth_time");
        let signed_in_at = primary_time
            .or(auth_time)
            .and_then(DateTime::from_timestamp_secs);
        let qualifying = qualifying_amr(&entries, names, auth_time);
        let auth_time_proof = if names.fresh_without_auth_time {
            AuthTimeProof::Waived
        } else {
            AuthTimeProof::Claim(auth_time)
        };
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
                .auth_time(auth_time_proof)
                .qualifying(qualifying)
                .email(string("email").map(str::to_owned))
                .email_verified(email_verified)
                .name(text_at(claims, &names.name))
                .preferred_username(text_at(claims, &names.username))
                .build(),
        )
    }
}

/// The string at a path: a claim, then members of object claims.
fn text_at(claims: &Map<String, Value>, path: &[String]) -> Option<String> {
    let (claim, members) = path.split_first()?;
    members
        .iter()
        .try_fold(claims.get(claim)?, |value, member| value.get(member))?
        .as_str()
        .map(str::to_owned)
}

const MAX_METHOD_BYTES: usize = 64;

pub(crate) fn valid_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= MAX_METHOD_BYTES
        && !matches!(method, AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD)
}

fn amr_entries(claim: &Value) -> Option<Vec<AmrEntry>> {
    if !claim
        .as_array()?
        .iter()
        .all(|entry| entry.is_string() || entry.is_object())
    {
        return None;
    }
    Vec::<AmrEntry>::deserialize(claim).ok()
}

fn primary_amr(entries: &[AmrEntry]) -> Option<&AmrEntry> {
    entries.iter().min_by_key(|entry| match entry {
        AmrEntry::Timed { timestamp, .. } => (false, *timestamp),
        AmrEntry::Method(_) => (true, 0),
    })
}

fn qualifying_amr(
    entries: &[AmrEntry],
    names: &ClaimsConfig,
    auth_time: Option<i64>,
) -> Option<(String, DateTime<Utc>)> {
    let first = entries.first()?;
    if entries.iter().any(|entry| !valid_method(entry.method())) {
        return None;
    }
    let listed = |method: &str| names.fresh_methods.iter().any(|name| name == method);
    let (method, timestamp) = if entries
        .iter()
        .any(|entry| matches!(entry, AmrEntry::Timed { .. }))
    {
        entries
            .iter()
            .filter_map(|entry| match entry {
                AmrEntry::Timed { method, timestamp } if listed(method) => {
                    Some((method.as_str(), *timestamp))
                }
                _ => None,
            })
            .max_by_key(|(_, timestamp)| *timestamp)?
    } else if names.fresh_auth_time && entries.iter().all(|entry| listed(entry.method())) {
        (first.method(), auth_time?)
    } else {
        return None;
    };
    Some((method.to_owned(), DateTime::from_timestamp_secs(timestamp)?))
}
