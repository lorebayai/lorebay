// TODO(#350): replace URL-based local file storage with the blob store.
use std::fs::{self, File, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::{Context, Result, bail};
use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::hmac;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use lorebay_types::Secret;
use tempfile::Builder;

use super::FileOperation;

/// Creates `file-url-signing.key` with owner-only permissions when missing, then validates and reads it.
pub fn load_key(directory: &Path) -> Result<Secret<Vec<u8>>> {
    let path = directory.join("file-url-signing.key");
    if !path.try_exists()? {
        let mut temporary = Builder::new()
            .prefix(".file-url-key-")
            .tempfile_in(directory)?;
        temporary
            .as_file()
            .set_permissions(Permissions::from_mode(KEY_MODE))?;
        let mut bytes = [0; KEY_BYTES];
        getrandom::fill(&mut bytes)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        match temporary.persist_noclobber(&path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.error.into()),
        }
        File::open(directory)?.sync_all()?;
    }
    if fs::metadata(&path)?.permissions().mode() & 0o077 != 0 {
        bail!("file-url-signing.key must be readable only by its owner (mode 0600)");
    }
    let key = fs::read(&path).context("could not read file-url-signing.key")?;
    if key.len() != KEY_BYTES {
        bail!("file-url-signing.key must contain 32 bytes");
    }
    Ok(Secret::from(key))
}

pub fn sign(
    key: &[u8],
    operation: FileOperation<'_>,
    location: &str,
    expiry: i64,
) -> Result<String> {
    Ok(BASE64_URL_SAFE_NO_PAD.encode(tag(key, operation, location, expiry).sign().as_ref()))
}

pub fn verify(
    key: &[u8],
    operation: FileOperation<'_>,
    location: &str,
    expiry: i64,
    signature: &str,
) -> bool {
    let Ok(signature) = BASE64_URL_SAFE_NO_PAD.decode(signature) else {
        return false;
    };
    verify_slices_are_equal(
        tag(key, operation, location, expiry).sign().as_ref(),
        &signature,
    )
    .is_ok()
}

const KEY_BYTES: usize = 32;
const KEY_MODE: u32 = 0o600;

fn tag(key: &[u8], operation: FileOperation<'_>, location: &str, expiry: i64) -> hmac::Context {
    let mut mac = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, key));
    let (method, constraint) = match operation {
        FileOperation::Download(file_name) => ("GET", file_name),
        FileOperation::Upload => ("PUT", "If-None-Match: *"),
    };
    for field in [method, location, &expiry.to_string(), constraint] {
        mac.update(&(field.len() as u64).to_be_bytes());
        mac.update(field.as_bytes());
    }
    mac
}
