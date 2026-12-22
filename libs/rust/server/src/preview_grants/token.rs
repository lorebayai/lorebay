use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_renderer::Config;
use lorebay_types::{HashKey, HashKeyError};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub(crate) struct PreviewGrantKeys {
    current: HashKey,
    previous: Option<HashKey>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GrantFields<'a> {
    pub id: Uuid,
    pub person_id: Uuid,
    pub person_sign_in_id: Uuid,
    pub version_id: Uuid,
    pub purpose: &'a str,
}

impl PreviewGrantKeys {
    pub(crate) fn from_config(config: &Config) -> Result<Option<Self>, HashKeyError> {
        let previous = config
            .grant_key_previous
            .as_ref()
            .map(|key| HashKey::from_hex(key.expose()))
            .transpose()?;
        let Some(current) = &config.grant_key else {
            return Ok(None);
        };
        Ok(Some(Self {
            current: HashKey::from_hex(current.expose())?,
            previous,
        }))
    }

    pub(crate) fn sign(&self, fields: &GrantFields<'_>) -> String {
        let mac = self.current.keyed_digest(MAC_LABEL, &mac_input(fields));
        let mut raw = [0_u8; ID_LEN + MAC_LEN];
        raw[..ID_LEN].copy_from_slice(fields.id.as_bytes());
        raw[ID_LEN..].copy_from_slice(&mac);
        URL_SAFE_NO_PAD.encode(raw)
    }

    pub(crate) fn parse(token: &str) -> Option<(Uuid, [u8; MAC_LEN])> {
        if token.len() != TOKEN_LEN {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
        let (id, mac) = bytes.split_first_chunk::<ID_LEN>()?;
        let mac: [u8; MAC_LEN] = mac.try_into().ok()?;
        Some((Uuid::from_bytes(*id), mac))
    }

    pub(crate) fn verify(&self, fields: &GrantFields<'_>, mac: &[u8; MAC_LEN]) -> bool {
        let input = mac_input(fields);
        let matches = |key: &HashKey| {
            verify_slices_are_equal(&key.keyed_digest(MAC_LABEL, &input), mac).is_ok()
        };
        matches(&self.current) || self.previous.as_ref().is_some_and(matches)
    }
}

const ID_LEN: usize = 16;
const MAC_LABEL: &str = "preview_grant.v1";
const MAC_LEN: usize = 32;
const TOKEN_LEN: usize = 64;

fn mac_input(fields: &GrantFields<'_>) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        fields.id, fields.person_id, fields.person_sign_in_id, fields.version_id, fields.purpose
    )
}
