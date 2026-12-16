use std::collections::HashSet;
use std::fs::{File, Permissions};
use std::io::{ErrorKind, Read};
use std::mem;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use rustix::fs::{FileType, Mode, OFlags, fstat, open};
use rustix::io::Errno;
use sea_orm::prelude::DateTimeUtc;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use tempfile::NamedTempFile;
use tokio::sync::OnceCell;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{KEY_LEN, framed, random_key, unwrap_bytes, wrap_bytes};
use crate::{
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError, KeyPurpose,
    WrappedKey,
};

/// Opens on first use; an unset path is refused instead of creating a file in the working directory.
#[derive(Clone, Debug)]
pub struct LocalKeyFile {
    path: Option<PathBuf>,
    masters: Arc<OnceCell<MasterFile>>,
}

impl LocalKeyFile {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            masters: Arc::new(OnceCell::new()),
        }
    }

    async fn masters(&self) -> Result<&MasterFile, KeyProviderError> {
        self.masters
            .get_or_try_init(|| async {
                let path = self.path.clone().ok_or_else(|| KeyProviderError::KeyFile {
                    path: PathBuf::new(),
                    reason: "storage.key_file is not configured".to_owned(),
                })?;
                spawn_blocking(move || load_or_create(&path))
                    .await
                    .map_err(|error| KeyProviderError::Other(Box::new(error)))?
            })
            .await
    }
}

impl KeyProvider for LocalKeyFile {
    fn capabilities(&self) -> KeyProviderCapabilities {
        KeyProviderCapabilities {
            hsm: false,
            purposes: vec![KeyPurpose::DataKeys, KeyPurpose::TokenSigning],
        }
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        async move {
            let key = random_key()?;
            let wrapped = self.wrap(context, &key).await?;
            Ok(GeneratedKey { key, wrapped })
        }
        .boxed()
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        async move {
            let masters = self.masters().await?;
            let master = masters
                .masters
                .iter()
                .find(|master| master.id == wrapped.master_key_id)
                .ok_or(KeyProviderError::UnknownMaster(wrapped.master_key_id))?;
            unwrap_bytes(
                &master.key,
                &wrapped.bytes,
                &context_aad(context, master.id)?,
            )
        }
        .boxed()
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        async move {
            let masters = self.masters().await?;
            let master = masters
                .masters
                .iter()
                .find(|master| master.id == masters.current)
                .ok_or(KeyProviderError::UnknownMaster(masters.current))?;
            Ok(WrappedKey {
                master_key_id: master.id,
                bytes: wrap_bytes(&master.key, key, &context_aad(context, master.id)?)?,
            })
        }
        .boxed()
    }
}

const FILE_MODE: u32 = 0o600;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct Master {
    id: Uuid,
    created_at: DateTimeUtc,
    #[serde(serialize_with = "serialize_key", deserialize_with = "deserialize_key")]
    key: KeyMaterial,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct MasterFile {
    version: u32,
    current: Uuid,
    masters: Vec<Master>,
}

fn context_aad(context: &str, id: Uuid) -> Result<Vec<u8>, KeyProviderError> {
    let mut aad = framed(context.as_bytes())?;
    aad.extend_from_slice(id.as_bytes());
    Ok(aad)
}

fn file_error(path: &Path, reason: impl ToString) -> KeyProviderError {
    KeyProviderError::KeyFile {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

fn load_or_create(path: &Path) -> Result<MasterFile, KeyProviderError> {
    let descriptor = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(descriptor) => descriptor,
        Err(error) if error == Errno::NOENT => {
            create(path)?;
            return load_or_create(path);
        }
        Err(error) => return Err(file_error(path, error)),
    };
    let stat = fstat(&descriptor).map_err(|error| file_error(path, error))?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || !Mode::from_raw_mode(stat.st_mode & 0o7777)
            .difference(Mode::RUSR | Mode::WUSR)
            .is_empty()
    {
        return Err(file_error(
            path,
            "expected a regular file with mode no wider than 0600",
        ));
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_FILE_BYTES as usize + 1));
    File::from(descriptor)
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| file_error(path, error))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(file_error(path, "key file exceeds 1 MiB"));
    }
    // Parser diagnostics may contain the secret token that failed to deserialize.
    let masters: MasterFile =
        serde_json::from_slice(&bytes).map_err(|_| file_error(path, "invalid key file JSON"))?;
    validate(path, &masters)?;
    Ok(masters)
}

fn validate(path: &Path, file: &MasterFile) -> Result<(), KeyProviderError> {
    let mut ids = HashSet::new();
    if file.version != 1 || !file.masters.iter().any(|master| master.id == file.current) {
        return Err(file_error(
            path,
            "version must be 1 and current must name a master",
        ));
    }
    for master in &file.masters {
        if master.id.get_version_num() != 7
            || !ids.insert(master.id)
            || master.key.expose().len() != KEY_LEN
        {
            return Err(file_error(
                path,
                "masters need unique UUIDv7 IDs and 32-byte keys",
            ));
        }
    }
    Ok(())
}

fn create(path: &Path) -> Result<(), KeyProviderError> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let master = Master {
        id: Uuid::now_v7(),
        created_at: SystemTime::now().into(),
        key: random_key()?,
    };
    let masters = MasterFile {
        version: 1,
        current: master.id,
        masters: vec![master],
    };
    let mut file = NamedTempFile::new_in(directory).map_err(|error| file_error(path, error))?;
    file.as_file()
        .set_permissions(Permissions::from_mode(FILE_MODE))
        .map_err(|error| file_error(path, error))?;
    serde_json::to_writer(&mut file, &masters)
        .map_err(|_| file_error(path, "could not write key file"))?;
    file.as_file()
        .sync_all()
        .map_err(|error| file_error(path, error))?;
    match file.persist_noclobber(path) {
        Ok(_) => File::open(directory)
            .and_then(|file| file.sync_all())
            .map_err(|error| file_error(path, error)),
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(file_error(path, error.error)),
    }
}

fn serialize_key<S: Serializer>(key: &KeyMaterial, serializer: S) -> Result<S::Ok, S::Error> {
    let encoded = Zeroizing::new(BASE64_STANDARD.encode(key.expose()));
    serializer.serialize_str(&encoded)
}

fn deserialize_key<'de, D: Deserializer<'de>>(deserializer: D) -> Result<KeyMaterial, D::Error> {
    let encoded = Zeroizing::<String>::deserialize(deserializer)?;
    let mut bytes = Zeroizing::new(vec![0; KEY_LEN]);
    let len = BASE64_STANDARD
        .decode_slice(encoded.as_bytes(), &mut bytes)
        .map_err(|_| D::Error::custom("invalid master key"))?;
    if len != KEY_LEN {
        return Err(D::Error::custom("invalid master key length"));
    }
    Ok(KeyMaterial::new(mem::take(&mut *bytes)))
}
