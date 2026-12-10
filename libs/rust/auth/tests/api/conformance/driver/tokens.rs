use std::sync::PoisonError;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{EncodingKey, decode_header, encode};
use lorebay_auth::{SessionsEnd, Verified};
use lorebay_core::CallerError;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::identity_fixture::TestSigningKey;
use super::{DEVICE, IdentityDriver, SessionToken};

impl IdentityDriver {
    pub fn device(&self) -> &'static str {
        DEVICE
    }

    pub fn token_claims(&self, bearer: &Secret<String>) -> Result<Value> {
        let payload = bearer
            .expose()
            .split('.')
            .nth(1)
            .context("missing JWT payload")?;
        Ok(serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?)
    }

    pub fn sign_claims(&self, bearer: &Secret<String>, claims: &Value) -> Result<Secret<String>> {
        if let Some(hosted) = &self.hosted {
            return hosted.key.sign(claims);
        }
        let keys = self
            .captured_keys
            .material
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = keys.as_ref().context("missing captured signing key")?;
        Ok(Secret::from(encode(
            &decode_header(bearer.expose())?,
            claims,
            &EncodingKey::from_ec_der(key.expose()),
        )?))
    }

    pub fn invalid_tokens(&self, session: &SessionToken) -> Result<Vec<Secret<String>>> {
        let claims = self.token_claims(&session.bearer)?;
        let header = decode_header(session.bearer.expose())?;
        let bad_key = TestSigningKey::new(header.kid.as_deref().context("missing kid")?)?;
        let mut tokens = vec![bad_key.sign(&claims)?, Secret::from("malformed".to_owned())];
        for (claim, value) in [
            ("exp", json!(self.now().timestamp() - 61)),
            ("iss", json!("https://untrusted.example.com")),
            ("aud", json!(["untrusted-audience"])),
            ("sub", json!("not-an-account-uuid")),
            ("sid", json!("not-a-session-uuid")),
        ] {
            let mut changed = claims.clone();
            changed[claim] = value;
            if self.hosted.is_some() && claim == "sid" {
                let names = &self.harness.state.config.issuers[0].claims;
                changed[&names.session] = json!("unrecorded-provider-session");
            }
            tokens.push(self.sign_claims(&session.bearer, &changed)?);
        }
        Ok(tokens)
    }

    pub fn assert_verified(&self, verified: &Verified, session: &SessionToken) {
        assert_eq!(verified.account, session.account.to_string());
        assert_eq!(json!(verified.session), session.summary["id"]);
        assert_eq!(json!(verified.method), session.summary["method"]);
        assert_eq!(
            verified.audiences,
            vec![
                self.harness
                    .state
                    .bases
                    .api
                    .as_str()
                    .trim_end_matches('/')
                    .to_owned()
            ]
        );
        assert!(verified.tenant.is_none());
    }

    pub async fn assert_ended(&self, bearer: &Secret<String>) -> Result<()> {
        let error = self
            .verify(bearer)
            .await
            .err()
            .context("ended browser session must be a typed refusal")?;
        assert!(
            matches!(
                error.downcast_ref::<CallerError>(),
                Some(CallerError::SessionEnded)
            ),
            "{error}"
        );
        Ok(())
    }

    pub async fn end(&self, session: &SessionToken) -> Result<()> {
        self.inbound()
            .delete_account_sessions(session.account, None, SessionsEnd::SignedOutElsewhere)
            .await?;
        self.assert_ended(&session.bearer).await
    }

    pub fn set_seconds(&self, seconds: i64) -> Result<()> {
        self.harness
            .clock
            .set(UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds)?));
        Ok(())
    }

    pub fn session_claim(&self) -> &str {
        &self.harness.state.config.issuers[0].claims.session
    }

    pub fn amr_claim(&self) -> &str {
        &self.harness.state.config.issuers[0].claims.amr
    }

    pub fn unrecorded_claims(&self, session: &SessionToken) -> Result<Value> {
        let mut claims = self.token_claims(&session.bearer)?;
        let name = if self.hosted.is_some() {
            self.session_claim()
        } else {
            "sid"
        };
        claims[name] = json!(Uuid::now_v7());
        Ok(claims)
    }
}
