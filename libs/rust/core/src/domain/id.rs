use lorebay_types::Secret;
use uuid::Uuid;

pub(crate) const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
pub(crate) const LINK_TOKEN_LENGTH: usize = 8;

/// The UUID in a task ID; `None` when the ID is malformed.
pub fn decode_task_id(id: &str) -> Option<Uuid> {
    if id.len() != TASK_ID_CHARS || id.as_bytes()[0] >= b'8' {
        return None;
    }
    let mut value = 0_u128;
    for digit in id.bytes() {
        let digit = CROCKFORD_ALPHABET
            .iter()
            .position(|&candidate| candidate == digit)?;
        value = (value << 5) | digit as u128;
    }
    Some(Uuid::from_u128(value))
}

/// The task ID for the UUID `decode_task_id` read from it.
pub fn encode_task_id(id: Uuid) -> String {
    let mut value = id.as_u128();
    let mut encoded = [b'0'; TASK_ID_CHARS];
    for digit in encoded.iter_mut().rev() {
        *digit = CROCKFORD_ALPHABET[(value & 31) as usize];
        value >>= 5;
    }
    encoded.into_iter().map(char::from).collect()
}

pub(crate) fn primary_key() -> Uuid {
    Uuid::now_v7()
}

pub(crate) fn random_task_id() -> Result<Uuid, getrandom::Error> {
    let mut bytes = [0; RANDOM_ID_BYTES];
    getrandom::fill(&mut bytes)?;
    Ok(Uuid::from_bytes(bytes))
}

/// A render attempt's grant: 256 random bits as 64 hex digits, so it fits a bearer header.
pub(crate) fn random_render_grant() -> Result<Secret<String>, getrandom::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(Secret::from(hex))
}

pub(crate) fn random_link_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes[3..])?;
    let value = u64::from_be_bytes(bytes);
    Ok((0..LINK_TOKEN_LENGTH)
        .rev()
        .map(|digit| char::from(CROCKFORD_ALPHABET[((value >> (digit * 5)) & 31) as usize]))
        .collect())
}

const RANDOM_ID_BYTES: usize = 16;
const TASK_ID_CHARS: usize = 26;
