use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::Context;
use aws_lc_rs::digest::{SHA256, digest};
use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::task::spawn_blocking;

use crate::scope::valid_path;
use crate::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, JournalPage, Part, Root, StorageError,
    Upload,
};

mod path;
mod read;
mod write;

const DIR_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

#[derive(Clone, Debug)]
pub(crate) struct LocalBlobStore {
    base: PathBuf,
    root: Root,
    writes: PathBuf,
}

impl LocalBlobStore {
    pub(crate) async fn open(base: PathBuf, root: Root) -> Result<Self, StorageError> {
        spawn_blocking(move || {
            let context = format!("could not open storage.path {}", base.display());
            let mut created = Vec::new();
            let result = (|| {
                let writes = base.join(format!("{}.writes", root.prefix()));
                let boundary = base
                    .ancestors()
                    .find(|path| path.is_dir())
                    .unwrap_or(Path::new("."));
                if boundary == base {
                    match File::open(parent_dir(&base)) {
                        Ok(parent) => parent.sync_all()?,
                        Err(error) if error.kind() == ErrorKind::PermissionDenied => (),
                        Err(error) => return Err(error),
                    }
                }
                for path in [&base, &base.join(root.prefix()), &writes] {
                    create_dir_synced(path, boundary, &mut created)?;
                }
                Ok(Self { base, root, writes })
            })();
            if result.is_err() {
                for path in created.into_iter().rev() {
                    let _ = fs::remove_dir(path);
                }
            }
            result.with_context(|| context).map_err(StorageError::from)
        })
        .await
        .map_err(anyhow::Error::from)?
    }

    fn blocking<T: Send + 'static>(
        &self,
        action: impl FnOnce(Self) -> Result<T, StorageError> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, StorageError>> {
        let store = self.clone();
        async move {
            spawn_blocking(move || action(store))
                .await
                .map_err(anyhow::Error::from)?
        }
        .boxed()
    }

    fn path_of(&self, location: &str) -> Result<PathBuf, StorageError> {
        if !valid_path(location) {
            return Err(StorageError::InvalidLocation(location.to_owned()));
        }
        Ok(self.base.join(location))
    }

    fn refuse_staging(&self, location: &str) -> Result<(), StorageError> {
        let staging = format!("{}.writes", self.root.prefix());
        if location == staging || location.starts_with(&format!("{staging}/")) {
            return Err(StorageError::InvalidLocation(location.to_owned()));
        }
        Ok(())
    }
}

impl BlobStore for LocalBlobStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: true,
            erasure_journal: false,
        }
    }

    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        let upload = upload.clone();
        self.blocking(move |store| store.abort_upload(&upload))
    }

    fn append_journal<'a>(
        &'a self,
        _name: &'a str,
        _entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Err(StorageError::Unsupported("erasure journal")) }.boxed()
    }

    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        let upload = upload.clone();
        self.blocking(move |store| store.complete_upload(&upload, parts))
    }

    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        let location = location.to_owned();
        self.blocking(move |store| store.create_object(&location, &bytes))
    }

    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        let location = location.to_owned();
        self.blocking(move |store| store.start_upload(&location))
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        let location = location.to_owned();
        self.blocking(move |store| store.delete_object(&location))
    }

    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        let prefix = prefix.to_owned();
        let cursor = cursor.map(str::to_owned);
        self.blocking(move |store| store.list_objects(&prefix, cursor.as_deref()))
    }

    fn list_journal<'a>(
        &'a self,
        _after: &'a str,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        async { Err(StorageError::Unsupported("erasure journal")) }.boxed()
    }

    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        let upload = upload.clone();
        self.blocking(move |store| store.write_part(&upload, number, &bytes))
    }

    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        self.read_object(location, range, max_bytes).boxed()
    }
}

fn create_dir_synced(path: &Path, boundary: &Path, created: &mut Vec<PathBuf>) -> io::Result<()> {
    if path == boundary {
        return Ok(());
    }
    let parent = parent_dir(path);
    create_dir_synced(parent, boundary, created)?;
    match DirBuilder::new().mode(DIR_MODE).create(path) {
        Ok(()) => {
            created.push(path.to_path_buf());
            fs::set_permissions(path, Permissions::from_mode(DIR_MODE))?;
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists && path.is_dir() => (),
        Err(error) => return Err(error),
    }
    File::open(parent)?.sync_all()
}

fn io_error(error: io::Error) -> StorageError {
    match error.kind() {
        ErrorKind::NotFound => StorageError::NotFound,
        _ => StorageError::Other(error.into()),
    }
}

fn missing_ok(result: io::Result<()>) -> Result<(), StorageError> {
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

fn parent_dir(path: &Path) -> &Path {
    let parent = path.parent().unwrap_or(path);
    if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
}

fn upload_hash(location: &str) -> String {
    digest(&SHA256, location.as_bytes()).as_ref()[..16]
        .iter()
        .fold(String::new(), |hash, byte| format!("{hash}{byte:02x}"))
}
