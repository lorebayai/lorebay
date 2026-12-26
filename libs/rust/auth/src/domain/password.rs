use anyhow::{Result, anyhow};
use argon2::password_hash::{
    Error as PasswordError, PasswordHasher, PasswordVerifier, phc::PasswordHash,
};
use argon2::{Algorithm, Argon2, Params, Version};
use lorebay_types::Secret;

use crate::PasswordHashSettings;

/// Produces an Argon2id PHC string with a fresh random salt, at the default cost.
pub fn hash_password(password: &str) -> Result<Secret<String>> {
    hash_password_with(password, Params::default())
}

pub(crate) fn hash_password_with(password: &str, cost: Params) -> Result<Secret<String>> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, cost)
        .hash_password(password.as_bytes())
        .map(|hash| Secret::from(hash.to_string()))
        .map_err(|_| anyhow!("could not hash password"))
}

/// The cost `sign_in.advanced.password_hash` sets.
pub(crate) fn password_cost(settings: &PasswordHashSettings) -> Result<Params> {
    let kib = u32::try_from(settings.memory / 1024)?;
    Params::new(kib, settings.rounds, Params::DEFAULT_P_COST, None)
        .map_err(|_| anyhow!("invalid password hash cost"))
}

pub(crate) fn verify_password(password: &str, hash: &str) -> Result<bool> {
    match Argon2::default().verify_password(password.as_bytes(), hash) {
        Ok(()) => Ok(true),
        Err(PasswordError::PasswordInvalid) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn validate_hash(hash: &str) -> Result<Params> {
    let parsed = PasswordHash::new(hash)
        .map_err(|_| anyhow!("password_hash must be an Argon2id PHC hash"))?;
    if parsed.algorithm.as_str() != "argon2id" || parsed.version != Some(19) {
        return Err(anyhow!("password_hash must use Argon2id version 19"));
    }
    if parsed.salt.is_none() || parsed.hash.is_none() {
        return Err(anyhow!("password_hash must contain a salt and digest"));
    }
    let parameters = Params::try_from(&parsed)
        .map_err(|_| anyhow!("password_hash has invalid Argon2 parameters"))?;
    match Argon2::default().verify_password(b"validate users file hash", &parsed) {
        Ok(()) | Err(PasswordError::PasswordInvalid) => Ok(parameters),
        Err(_) => Err(anyhow!(
            "password_hash is not a verifiable Argon2id PHC hash"
        )),
    }
}
