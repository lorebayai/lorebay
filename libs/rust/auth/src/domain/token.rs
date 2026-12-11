use std::mem::take;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, ensure};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::rand::{self, SystemRandom};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use jsonwebtoken::jwk::{Jwk, JwkSet, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use lorebay_database::Database;
use lorebay_storage::{KeyMaterial, KeyProvider, TOKEN_SIGNING_CONTEXT, WrappedKey};
use lorebay_types::{Clock, Secret, unix_millis};
use sea_orm::Set;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::stored::{stored_id, stored_time};
use super::{primary_key, random_id};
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
    pub old_token_hash: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LocalTokens {
    signing_key: EncodingKey,
    verifying_key: DecodingKey,
    kid: String,
    key_set: JwkSet,
    issuer: String,
    refresh_successor_key: Arc<LessSafeKey>,
}

impl LocalTokens {
    pub(crate) async fn open(
        database: &Database,
        keys: &dyn KeyProvider,
        issuer: &str,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let row = match read_key_row(database).await? {
            Some(row) => row,
            None => bootstrap_key_row(database, keys, clock).await?,
        };
        let wrapped = WrappedKey::builder()
            .master_key_id(row.master_key_id)
            .bytes(row.wrapped_key)
            .build();
        let unwrapped = KeyProvider::unwrap(keys, TOKEN_SIGNING_CONTEXT, &wrapped)
            .await
            .context("could not unwrap token-signing key")?;
        let kid = row.id.to_string();
        let signing_key = EncodingKey::from_ec_der(unwrapped.expose());
        let mut jwk = Jwk::from_encoding_key(&signing_key, Algorithm::ES256)
            .context("could not build token-signing key JWK")?;
        // `Jwk::from_encoding_key` leaves `kid` and `use` unset.
        jwk.common.key_id = Some(kid.clone());
        jwk.common.public_key_use = Some(PublicKeyUse::Signature);
        let verifying_key =
            DecodingKey::from_jwk(&jwk).context("could not build token-signing verifying key")?;
        let refresh_successor_key = Arc::new(derive_refresh_successor_key(unwrapped.expose())?);
        Ok(Self {
            signing_key,
            verifying_key,
            kid,
            key_set: JwkSet { keys: vec![jwk] },
            issuer: issuer.trim_end_matches('/').to_owned(),
            refresh_successor_key,
        })
    }

    pub(crate) fn sign(
        &self,
        subject: TokenSubject,
        expiry: u64,
        now: u64,
    ) -> Result<Secret<String>> {
        let claims = Claims::builder()
            .sub(subject.account.to_string())
            .sid(subject.sign_in.to_string())
            .kind(subject.kind)
            .exp(expiry)
            .iat(now)
            .jti(random_id()?)
            .iss(self.issuer.clone())
            .aud(subject.audiences)
            .tenant_id(subject.tenant.map(|id| id.to_string()))
            .build();
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.kid.clone());
        Ok(Secret::from(encode(&header, &claims, &self.signing_key)?))
    }

    pub(crate) fn decode(&self, bearer: &str, clock: &dyn Clock) -> Result<Claims> {
        let mut validation = Validation::new(Algorithm::ES256);
        validation.leeway = 0;
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.set_audience(&[&self.issuer]);
        validation.set_issuer(&[&self.issuer]);
        let data = decode::<Claims>(bearer, &self.verifying_key, &validation)?;
        ensure!(
            data.header.kid.as_deref() == Some(self.kid.as_str()),
            "unexpected token key id"
        );
        let now_secs = u64::try_from((unix_millis(clock.now())? / 1000).max(0))?;
        ensure!(
            data.claims.exp.saturating_add(TOKEN_EXPIRY_LEEWAY_SECONDS) > now_secs,
            "token expired"
        );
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
        Ok(data.claims)
    }

    pub(crate) fn key_set(&self) -> &JwkSet {
        &self.key_set
    }

    pub(crate) fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(crate) fn seal_refresh_successor(
        &self,
        context: &SuccessorContext,
        successor: &Secret<String>,
    ) -> Result<Vec<u8>> {
        let mut nonce = [0; SUCCESSOR_NONCE_LEN];
        rand::fill(&mut nonce).map_err(|_| anyhow!("could not generate refresh successor nonce"))?;
        let aad = successor_aad(context)?;
        let mut buffer = Zeroizing::new(Vec::with_capacity(
            successor.expose().len() + SUCCESSOR_TAG_LEN,
        ));
        buffer.extend_from_slice(successor.expose().as_bytes());
        self.refresh_successor_key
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
        let nonce = Nonce::try_assume_unique_for_key(&sealed[..SUCCESSOR_NONCE_LEN])
            .map_err(|_| anyhow!("invalid refresh successor nonce"))?;
        let aad = successor_aad(context)?;
        let mut buffer = Zeroizing::new(sealed[SUCCESSOR_NONCE_LEN..].to_vec());
        let plain_len = self
            .refresh_successor_key
            .open_in_place(nonce, Aad::from(aad.as_slice()), &mut buffer)
            .map_err(|_| anyhow!("could not decrypt refresh successor"))?
            .len();
        let mut plain = Zeroizing::new(Vec::with_capacity(plain_len));
        plain.extend_from_slice(&buffer[..plain_len]);
        let token = String::from_utf8(take(&mut *plain))
            .context("refresh successor is not valid UTF-8")?;
        Ok(Secret::from(token))
    }
}

const TOKEN_EXPIRY_LEEWAY_SECONDS: u64 = 60;
pub(crate) const REFRESH_REUSE_WINDOW_MILLIS: i64 = 10_000;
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
    let hash_bytes = context.old_token_hash.as_bytes();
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

async fn read_key_row(database: &Database) -> Result<Option<Model>> {
    TokenSigningKeyRepository::builder()
        .connection(database.connection())
        .build()
        .get()
        .await
        .context("could not read token-signing key")
}

async fn bootstrap_key_row(
    database: &Database,
    keys: &dyn KeyProvider,
    clock: &dyn Clock,
) -> Result<Model> {
    let wrapped = generate_wrapped_key(keys).await?;
    let now = unix_millis(clock.now()).context("invalid clock time for token-signing key")?;
    let model = ActiveModel {
        id: Set(primary_key()),
        singleton: Set(true),
        master_key_id: Set(wrapped.master_key_id),
        wrapped_key: Set(wrapped.bytes),
        created_at: Set(stored_time(now)?),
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
    read_key_row(database)
        .await?
        .context("token-signing key missing after bootstrap")
}

async fn generate_wrapped_key(keys: &dyn KeyProvider) -> Result<WrappedKey> {
    let material = {
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .map_err(|_| anyhow!("could not generate token-signing key"))?;
        KeyMaterial::new(pkcs8.as_ref().to_vec())
    };
    keys.wrap(TOKEN_SIGNING_CONTEXT, &material)
        .await
        .context("could not wrap token-signing key")
}
