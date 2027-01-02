use std::fmt;
use std::time::Duration;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::{FreshAsk, FreshNeed, grapheme_prefix};
use lorebay_http::RequestDigest;
use lorebay_messages::{Catalogs, Message, message_id};
use lorebay_types::{HashKey, Secret};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(crate) const MAX_CHALLENGE_BYTES: usize = 8_192;
const HASH_LABEL: &str = "fresh_challenge";
const VERSION: &str = "v1.";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StepMessages {
    pub question: Message,
    pub action: Message,
    pub confirmed: Message,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ChallengeVia {
    Browser,
    Cli,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct FreshChallenge {
    account: Uuid,
    sign_in: Uuid,
    via: ChallengeVia,
    operation: String,
    step: String,
    target: String,
    key: Option<Uuid>,
    digest: String,
    nonce: Uuid,
    refused_at: i64,
    until: i64,
}

impl fmt::Debug for FreshChallenge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FreshChallenge([redacted])")
    }
}

impl FreshChallenge {
    pub(super) fn issue(
        (catalogs, cut_label): (&Catalogs, usize),
        account: Uuid,
        (sign_in, via): (Uuid, ChallengeVia),
        ask: &FreshAsk<'_>,
        (refused_at, lifetime): (i64, Duration),
    ) -> anyhow::Result<Self> {
        let (key, digest) = request_binding(ask.need)?;
        let challenge = Self {
            account,
            sign_in,
            via,
            operation: ask.action.operation.to_owned(),
            step: ask.action.step.to_owned(),
            target: short_target(ask.action.target, cut_label),
            key,
            digest,
            // Refusals in the same second must still bind independently.
            nonce: Uuid::now_v7(),
            refused_at,
            until: refused_at.saturating_add_unsigned(lifetime.as_secs()),
        };
        // A person is never asked to confirm a step without all three messages.
        anyhow::ensure!(
            challenge.step_messages(catalogs, "").is_some(),
            "no registered catalog words the step {}",
            challenge.step
        );
        Ok(challenge)
    }

    pub(super) fn seal(&self, hash_key: &HashKey) -> anyhow::Result<Secret<String>> {
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(self)?);
        let signed = format!("{VERSION}{payload}");
        let mac = hash_key.keyed_hash(HASH_LABEL, &signed);
        let text = format!("{signed}.{mac}");
        anyhow::ensure!(
            text.len() <= MAX_CHALLENGE_BYTES,
            "fresh sign-in challenge is too long"
        );
        Ok(Secret::from(text))
    }

    pub(crate) fn open(text: &str, hash_key: &HashKey) -> Option<Self> {
        if text.len() > MAX_CHALLENGE_BYTES {
            return None;
        }
        let (signed, mac) = text.rsplit_once('.')?;
        let payload = signed.strip_prefix(VERSION)?;
        let expected = hash_key.keyed_hash(HASH_LABEL, signed);
        verify_slices_are_equal(mac.as_bytes(), expected.as_bytes()).ok()?;
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()
    }

    pub(super) fn names_account(&self, account: Uuid, now: i64) -> bool {
        self.account == account && now <= self.until
    }

    pub(crate) fn names_cli(&self, account: Uuid, sign_in: Uuid) -> bool {
        matches!(self.via, ChallengeVia::Cli) && self.sign_in == sign_in && self.account == account
    }

    pub(super) fn is_browser(&self) -> bool {
        matches!(self.via, ChallengeVia::Browser)
    }

    /// The step's whole question, action button label, and confirmed title, or `None` where no
    /// registered catalog words all three.
    pub(crate) fn step_messages(&self, catalogs: &Catalogs, device: &str) -> Option<StepMessages> {
        let values: Map<String, Value> = [("target", self.target.as_str()), ("device", device)]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), Value::from(value)))
            .collect();
        let lookup = |suffix: &str| {
            let code = format!("{}{suffix}", self.step);
            let message = catalogs.stored(&code, &values);
            (message.id() == Some(message_id(&code).as_str())).then_some(message)
        };
        Some(StepMessages {
            question: lookup("")?,
            action: lookup("_action")?,
            confirmed: lookup("_confirmed")?,
        })
    }

    pub fn target(&self) -> Option<&str> {
        (!self.target.is_empty()).then_some(self.target.as_str())
    }

    pub(crate) fn until(&self) -> i64 {
        self.until
    }

    pub(super) fn refused_at(&self) -> i64 {
        self.refused_at
    }

    pub(super) fn admits(
        &self,
        account: Uuid,
        ask: &FreshAsk<'_>,
        (now, cut_label): (i64, usize),
    ) -> Result<bool, serde_json::Error> {
        if !self.names_account(account, now)
            || self.operation != ask.action.operation
            || self.step != ask.action.step
            || self.target != short_target(ask.action.target, cut_label)
        {
            return Ok(false);
        }
        let (key, digest) = request_binding(ask.need)?;
        Ok(self.key == key && self.digest == digest)
    }

    pub(super) fn same_command(&self, other: &Self) -> bool {
        match (self.key, other.key) {
            (None, None) => self.operation == other.operation && self.digest == other.digest,
            (left, right) => left == right,
        }
    }
}

fn request_binding(need: FreshNeed<'_>) -> Result<(Option<Uuid>, String), serde_json::Error> {
    let (key, digest) = match need {
        FreshNeed::Read(call, query) => (None, RequestDigest::of(call, &query)?),
        FreshNeed::Write(write) => (Some(write.key.get()), write.digest),
    };
    let hex = digest
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((key, hex))
}

fn short_target(target: &str, limit: usize) -> String {
    if target.chars().count() <= limit {
        return target.to_owned();
    }
    format!("{}…", grapheme_prefix(target, limit.saturating_sub(1)))
}
