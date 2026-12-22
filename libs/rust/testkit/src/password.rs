use anyhow::{Result, anyhow};
use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};

/// Hashes a disposable fixture password for the real users-file verification path.
pub fn fixture_password_hash(password: &str) -> Result<String> {
    let parameters = Params::new(
        Params::MIN_M_COST,
        Params::MIN_T_COST,
        Params::MIN_P_COST,
        Some(Params::DEFAULT_OUTPUT_LEN),
    )
    .map_err(|error| anyhow!("invalid fixture hash parameters: {error}"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|error| anyhow!("could not hash fixture password: {error}"))
}
