use std::cmp::Ordering;
use std::str::from_utf8;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::rand::{self, SystemRandom};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use jsonwebtoken::jwk::{Jwk, JwkSet, PublicKeyUse};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header, encode,
};
use lorebay_database::{Database, WriteError};
use lorebay_storage::{KeyMaterial, KeyProvider, TOKEN_SIGNING_CONTEXT, WrappedKey, key_call};
use lorebay_types::{Clock, Secret, unix_millis};
use sea_orm::{DbErr, Set};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::time::sleep;
use typed_builder::TypedBuilder;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::stored::{stored_id, stored_time, wire_time};
use super::{primary_key, random_id};
use crate::Settings;
use crate::entity::token_signing_key::{ActiveModel, Model};
use crate::repository::token_signing_key::TokenSigningKeyRepository;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TokenKind {
    AgentSignIn,
    BrowserSession,
    PersonSignIn,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Claims {
    pub sub: String,
    pub sid: String,
    pub kind: TokenKind,
    pub exp: u64,
    pub iat: u64,
    pub jti: String,
    pub iss: String,
    pub aud: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
}

/// The claims of a token whose signature, issuer, audience and IDs hold.
#[derive(Debug)]
pub(crate) enum DecodedToken {
    Expired(Claims),
    Live(Claims),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenSubject {
    pub account: Uuid,
    pub sign_in: Uuid,
    pub kind: TokenKind,
    pub tenant: Option<Uuid>,
    pub audiences: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RefreshOwnerKind {
    AgentSignIn,
    PersonSignIn,
    Session,
}

impl RefreshOwnerKind {
    fn tag(self) -> &'static [u8] {
        match self {
            Self::AgentSignIn => b"agent_sign_in",
            Self::PersonSignIn => b"person_sign_in",
            Self::Session => b"session",
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SuccessorContext {
    pub owner_kind: RefreshOwnerKind,
    pub owner_id: Uuid,
    pub account_id: Uuid,
    pub tenant_id: Option<Uuid>,
    pub replaced_token_hash: String,
}

#[derive(Clone, Debug)]
struct SigningKey {
    id: Uuid,
    created_at: i64,
    expires_at: Option<i64>,
    signing: EncodingKey,
    verifying: DecodingKey,
    jwk: Jwk,
    refresh_successor: Arc<LessSafeKey>,
}

impl SigningKey {
    async fn open(keys: &dyn KeyProvider, row: Model, provider_timeout: Duration) -> Result<Self> {
        let wrapped = WrappedKey::builder()
            .master_key_id(row.master_key_id)
            .bytes(row.wrapped_key)
            .build();
        let unwrapped = key_call(provider_timeout, || {
            KeyProvider::unwrap(keys, TOKEN_SIGNING_CONTEXT, &wrapped)
        })
        .await
        .context("could not unwrap token-signing key")?;
        let kid = row.id.to_string();
        let signing = EncodingKey::from_ec_der(unwrapped.expose());
        let mut jwk = Jwk::from_encoding_key(&signing, Algorithm::ES256)
            .context("could not build token-signing key JWK")?;
        // `Jwk::from_encoding_key` leaves `kid` and `use` unset.
        jwk.common.key_id = Some(kid);
        jwk.common.public_key_use = Some(PublicKeyUse::Signature);
        let verifying =
            DecodingKey::from_jwk(&jwk).context("could not build token-signing verifying key")?;
        let refresh_successor = Arc::new(derive_refresh_successor_key(unwrapped.expose())?);
        Ok(Self {
            id: row.id,
            created_at: wire_time(row.created_at),
            expires_at: row.expires_at.map(wire_time),
            signing,
            verifying,
            jwk,
            refresh_successor,
        })
    }

    fn is_live(&self, now: i64) -> bool {
        self.expires_at.is_none_or(|expires_at| expires_at > now)
    }

    fn with_expires_at(&self, expires_at: Option<i64>) -> Self {
        Self {
            expires_at,
            ..self.clone()
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LocalTokens {
    keys: Arc<watch::Sender<Vec<SigningKey>>>,
    issuer: String,
    provider_timeout: Duration,
}

impl LocalTokens {
    pub(crate) async fn open(
        database: &Database,
        keys: &dyn KeyProvider,
        issuer: &str,
        clock: &dyn Clock,
        provider_timeout: Duration,
    ) -> Result<Self> {
        let loaded = load_keys(database, keys, clock, &[], provider_timeout).await?;
        Ok(Self {
            keys: Arc::new(watch::Sender::new(loaded)),
            issuer: issuer.trim_end_matches('/').to_owned(),
            provider_timeout,
        })
    }

    pub(crate) async fn reload(
        &self,
        database: &Database,
        keys: &dyn KeyProvider,
        clock: &dyn Clock,
    ) -> Result<()> {
        let known = self.keys.borrow().clone();
        let loaded = load_keys(database, keys, clock, &known, self.provider_timeout).await?;
        self.keys.send_replace(loaded);
        Ok(())
    }

    pub(crate) fn sign(
        &self,
        subject: TokenSubject,
        expiry: u64,
        now: i64,
    ) -> Result<Secret<String>> {
        let iat = u64::try_from((now / 1000).max(0))?;
        let claims = Claims::builder()
            .sub(subject.account.to_string())
            .sid(subject.sign_in.to_string())
            .kind(subject.kind)
            .exp(expiry)
            .iat(iat)
            .jti(random_id()?)
            .iss(self.issuer.clone())
            .aud(subject.audiences)
            .tenant_id(subject.tenant.map(|id| id.to_string()))
            .build();
        let keys = self.keys.borrow();
        let key = signer(&keys, now)?;
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(key.id.to_string());
        Ok(Secret::from(encode(&header, &claims, &key.signing)?))
    }

    pub(crate) fn decode(
        &self,
        bearer: &str,
        clock: &dyn Clock,
        skew: Duration,
    ) -> Result<DecodedToken> {
        let header = decode_header(bearer)?;
        let kid = header.kid.as_deref().context("missing token key id")?;
        let kid_id = stored_id(kid).context("unexpected token key id")?;
        let now = unix_millis(clock.now())?;
        let verifying = {
            let keys = self.keys.borrow();
            let key = keys
                .iter()
                .find(|key| key.id == kid_id && key.is_live(now))
                .context("unexpected token key id")?;
            key.verifying.clone()
        };
        let mut validation = Validation::new(Algorithm::ES256);
        validation.leeway = 0;
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.set_audience(&[&self.issuer]);
        validation.set_issuer(&[&self.issuer]);
        let data = decode::<Claims>(bearer, &verifying, &validation)?;
        ensure!(
            stored_id(&data.claims.sub).is_some()
                && stored_id(&data.claims.sid).is_some()
                && data
                    .claims
                    .tenant_id
                    .as_deref()
                    .is_none_or(|id| stored_id(id).is_some()),
            "invalid token subject, session, or tenant id"
        );
        let now_secs = u64::try_from((now / 1000).max(0))?;
        if data.claims.exp.saturating_add(skew.as_secs()) > now_secs {
            Ok(DecodedToken::Live(data.claims))
        } else {
            Ok(DecodedToken::Expired(data.claims))
        }
    }

    pub(crate) fn key_set(&self, now: i64) -> JwkSet {
        let keys = self
            .keys
            .borrow()
            .iter()
            .filter(|key| key.is_live(now))
            .map(|key| key.jwk.clone())
            .collect();
        JwkSet { keys }
    }

    pub(crate) fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(crate) fn seal_refresh_successor(
        &self,
        context: &SuccessorContext,
        successor: &Secret<String>,
        now: i64,
    ) -> Result<Vec<u8>> {
        let mut nonce = [0; SUCCESSOR_NONCE_LEN];
        rand::fill(&mut nonce)
            .map_err(|_| anyhow!("could not generate refresh successor nonce"))?;
        let aad = successor_aad(context)?;
        let mut buffer = Zeroizing::new(Vec::with_capacity(
            successor.expose().len() + SUCCESSOR_TAG_LEN,
        ));
        buffer.extend_from_slice(successor.expose().as_bytes());
        let keys = self.keys.borrow();
        let key = signer(&keys, now)?;
        key.refresh_successor
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_slice()),
                &mut *buffer,
            )
            .map_err(|_| anyhow!("could not encrypt refresh successor"))?;
        let mut sealed = Vec::with_capacity(SUCCESSOR_NONCE_LEN + buffer.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&buffer);
        Ok(sealed)
    }

    pub(crate) fn open_refresh_successor(
        &self,
        context: &SuccessorContext,
        sealed: &[u8],
    ) -> Result<Secret<String>> {
        ensure!(
            sealed.len() >= SUCCESSOR_NONCE_LEN + SUCCESSOR_TAG_LEN,
            "corrupt refresh successor"
        );
        let aad = successor_aad(context)?;
        let keys = self.keys.borrow();
        for key in keys.iter() {
            let nonce = Nonce::try_assume_unique_for_key(&sealed[..SUCCESSOR_NONCE_LEN])
                .map_err(|_| anyhow!("invalid refresh successor nonce"))?;
            let mut buffer = Zeroizing::new(sealed[SUCCESSOR_NONCE_LEN..].to_vec());
            if let Ok(plain) =
                key.refresh_successor
                    .open_in_place(nonce, Aad::from(aad.as_slice()), &mut buffer)
            {
                let plain_len = plain.len();
                let token = from_utf8(&buffer[..plain_len])
                    .context("refresh successor is not valid UTF-8")?
                    .to_owned();
                return Ok(Secret::from(token));
            }
        }
        Err(anyhow!("could not decrypt refresh successor"))
    }
}

/// Replaces the current token-signing key; running servers publish both and sign with the new key after a minute.
pub async fn rotate_signing_key(
    database: &Database,
    keys: &dyn KeyProvider,
    settings: &Settings,
    clock: &dyn Clock,
) -> Result<()> {
    let now = unix_millis(clock.now()).context("invalid clock time for token-signing key")?;
    let rows = read_live_key_rows(database, now).await?;
    let current = rows
        .into_iter()
        .find(|row| row.expires_at.is_none())
        .context(
            "There is no signing key to replace. Check `database_url`, or start the server once first.",
        )?;
    let current_id = current.id;
    let _ = SigningKey::open(keys, current, settings.provider_timeout)
        .await
        .context("could not open the current token-signing key with this key provider")?;
    let wrapped = generate_wrapped_key(keys, settings.provider_timeout).await?;
    let lifetime = PUBLISH_BEFORE_SIGNING + settings.access_token_lifetime + KEY_CACHE;
    let new_id = primary_key();
    let mut attempt = 1;
    // A running server can hold SQLite's write lock past the bound; a timed-out write never commits.
    loop {
        let now = unix_millis(clock.now()).context("invalid clock time for token-signing key")?;
        let expires_at = now
            .checked_add(i64::try_from(lifetime.as_millis())?)
            .context("signing key expiry overflow")?;
        let model = ActiveModel {
            id: Set(new_id),
            singleton: Set(true),
            master_key_id: Set(wrapped.master_key_id.clone()),
            wrapped_key: Set(wrapped.bytes.clone()),
            created_at: Set(stored_time(now)?),
            expires_at: Set(None),
        };
        match database
            .write(async |transaction| {
                let repo = TokenSigningKeyRepository::builder()
                    .connection(transaction)
                    .build();
                repo.replace(current_id, expires_at).await?;
                repo.insert(model.clone()).await
            })
            .await
        {
            Ok(()) => return Ok(()),
            Err(WriteError::Timeout(_)) if attempt < settings.key_rotation_tries => attempt += 1,
            Err(WriteError::Operation(DbErr::RecordNotUpdated)) => {
                return Err(anyhow!("Another rotation finished first. Nothing changed."));
            }
            Err(error) => return Err(error).context("could not rotate token-signing key"),
        }
        sleep(settings.key_rotation_retry).await;
    }
}

// Every server loads a key before any server signs with it.
const PUBLISH_BEFORE_SIGNING: Duration = Duration::from_secs(60);
const KEY_CACHE: Duration = Duration::from_secs(10 * 60);
const SUCCESSOR_KEY_LEN: usize = 32;
const SUCCESSOR_NONCE_LEN: usize = 12;
const SUCCESSOR_TAG_LEN: usize = 16;
const REFRESH_SUCCESSOR_PURPOSE: &[u8] = b"refresh_successor";

fn derive_refresh_successor_key(signing_key_der: &[u8]) -> Result<LessSafeKey> {
    let salt = Salt::new(HKDF_SHA256, &[]);
    let prk = salt.extract(signing_key_der);
    let mut key_bytes = Zeroizing::new([0_u8; SUCCESSOR_KEY_LEN]);
    prk.expand(&[REFRESH_SUCCESSOR_PURPOSE], &AES_256_GCM)
        .map_err(|_| anyhow!("could not expand refresh successor key"))?
        .fill(key_bytes.as_mut())
        .map_err(|_| anyhow!("could not fill refresh successor key"))?;
    UnboundKey::new(&AES_256_GCM, key_bytes.as_ref())
        .map(LessSafeKey::new)
        .map_err(|_| anyhow!("could not construct refresh successor cipher"))
}

fn successor_aad(context: &SuccessorContext) -> Result<Vec<u8>> {
    let hash_bytes = context.replaced_token_hash.as_bytes();
    let hash_len = u32::try_from(hash_bytes.len()).context("refresh token hash too long")?;
    let mut aad = Vec::with_capacity(64 + hash_bytes.len());
    aad.extend_from_slice(b"refresh_successor_v1");
    aad.extend_from_slice(context.owner_kind.tag());
    aad.extend_from_slice(context.owner_id.as_bytes());
    aad.extend_from_slice(context.account_id.as_bytes());
    match context.tenant_id {
        Some(tenant) => {
            aad.push(1);
            aad.extend_from_slice(tenant.as_bytes());
        }
        None => aad.push(0),
    }
    aad.extend_from_slice(&hash_len.to_be_bytes());
    aad.extend_from_slice(hash_bytes);
    Ok(aad)
}

fn signer(keys: &[SigningKey], now: i64) -> Result<&SigningKey> {
    let wait = i64::try_from(PUBLISH_BEFORE_SIGNING.as_millis())?;
    keys.iter()
        .find(|key| key.created_at.saturating_add(wait) <= now)
        .or_else(|| keys.last())
        .context("missing token-signing key")
}

fn sort_keys(keys: &mut [SigningKey]) {
    keys.sort_by(|left, right| match (left.expires_at, right.expires_at) {
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(left_exp), Some(right_exp)) => right_exp
            .cmp(&left_exp)
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| right.id.cmp(&left.id)),
        (None, None) => right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| right.id.cmp(&left.id)),
    });
}

async fn load_keys(
    database: &Database,
    keys: &dyn KeyProvider,
    clock: &dyn Clock,
    known: &[SigningKey],
    provider_timeout: Duration,
) -> Result<Vec<SigningKey>> {
    let now = unix_millis(clock.now()).context("invalid clock time for token-signing key")?;
    let mut rows = read_live_key_rows(database, now).await?;
    if !rows.iter().any(|row| row.expires_at.is_none()) {
        rows = bootstrap_key_row(database, keys, clock, provider_timeout).await?;
    }
    let mut loaded = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(existing) = known.iter().find(|key| key.id == row.id) {
            loaded.push(existing.with_expires_at(row.expires_at.map(wire_time)));
        } else {
            loaded.push(SigningKey::open(keys, row, provider_timeout).await?);
        }
    }
    sort_keys(&mut loaded);
    Ok(loaded)
}

async fn read_live_key_rows(database: &Database, now: i64) -> Result<Vec<Model>> {
    TokenSigningKeyRepository::builder()
        .connection(database.connection())
        .build()
        .live(now)
        .await
        .context("could not read token-signing keys")
}

async fn bootstrap_key_row(
    database: &Database,
    keys: &dyn KeyProvider,
    clock: &dyn Clock,
    provider_timeout: Duration,
) -> Result<Vec<Model>> {
    let wrapped = generate_wrapped_key(keys, provider_timeout).await?;
    let now = unix_millis(clock.now()).context("invalid clock time for token-signing key")?;
    let model = ActiveModel {
        id: Set(primary_key()),
        singleton: Set(true),
        master_key_id: Set(wrapped.master_key_id),
        wrapped_key: Set(wrapped.bytes),
        created_at: Set(stored_time(now)?),
        expires_at: Set(None),
    };
    database
        .write(async |transaction| {
            TokenSigningKeyRepository::builder()
                .connection(transaction)
                .build()
                .insert_if_absent(model)
                .await
        })
        .await
        .context("could not store token-signing key")?;
    let rows = read_live_key_rows(database, now).await?;
    ensure!(
        rows.iter().any(|row| row.expires_at.is_none()),
        "token-signing key missing after bootstrap"
    );
    Ok(rows)
}

async fn generate_wrapped_key(
    keys: &dyn KeyProvider,
    provider_timeout: Duration,
) -> Result<WrappedKey> {
    let material = {
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .map_err(|_| anyhow!("could not generate token-signing key"))?;
        KeyMaterial::new(pkcs8.as_ref().to_vec())
    };
    let wrapped = key_call(provider_timeout, || {
        keys.wrap(TOKEN_SIGNING_CONTEXT, &material)
    })
    .await
    .context("could not wrap token-signing key")?;
    let unwrapped = key_call(provider_timeout, || {
        KeyProvider::unwrap(keys, TOKEN_SIGNING_CONTEXT, &wrapped)
    })
    .await
    .context("could not unwrap newly wrapped token-signing key")?;
    ensure!(
        unwrapped.expose() == material.expose(),
        "unwrapped token-signing key does not match generated key"
    );
    Ok(wrapped)
}
