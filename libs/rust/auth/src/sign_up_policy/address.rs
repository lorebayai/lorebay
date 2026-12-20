use lorebay_types::HashKey;
use unicode_normalization::UnicodeNormalization;

use crate::AuthState;

/// Trims and lowercases an address, returns it in NFC and refuses invalid email form.
pub fn normalized_address(address: &str) -> Option<String> {
    let nfc: String = address.nfc().collect();
    let normalized: String = nfc.trim().to_lowercase().nfc().collect();
    if normalized.len() > ADDRESS_MAX_BYTES
        || normalized
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }

    let (local, domain) = normalized.split_once('@')?;
    let has_interior_dot =
        domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.');
    if local.is_empty() || domain.contains('@') || !has_interior_dot {
        return None;
    }

    Some(normalized)
}

/// Hashes a purpose-separated value with the server's configured identity key.
pub fn keyed_hash(state: &AuthState, label: &str, value: &str) -> String {
    state.identity.hash_key.keyed_hash(label, value)
}

pub(crate) fn address_key(hash_key: &HashKey, normalized: &str) -> String {
    hash_key.keyed_hash(ADDRESS_LABEL, normalized)
}

const ADDRESS_LABEL: &str = "address";
const ADDRESS_MAX_BYTES: usize = 254;
