use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use uuid::Uuid;

pub(crate) fn decode_random_id(id: &str) -> Option<Uuid> {
    if id.len() != RANDOM_ID_CHARS {
        return None;
    }
    let bytes: [u8; RANDOM_ID_BYTES] = URL_SAFE_NO_PAD.decode(id).ok()?.try_into().ok()?;
    Some(Uuid::from_bytes(bytes))
}

pub(crate) fn encode_random_id(id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(id.as_bytes())
}

pub(crate) fn primary_key() -> Uuid {
    Uuid::now_v7()
}

pub(crate) fn random_id() -> Result<String, getrandom::Error> {
    random_uuid().map(encode_random_id)
}

pub(crate) fn random_uuid() -> Result<Uuid, getrandom::Error> {
    let mut bytes = [0; RANDOM_ID_BYTES];
    getrandom::fill(&mut bytes)?;
    Ok(Uuid::from_bytes(bytes))
}

const RANDOM_ID_BYTES: usize = 16;
const RANDOM_ID_CHARS: usize = 22;
