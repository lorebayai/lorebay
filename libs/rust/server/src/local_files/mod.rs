use std::collections::BTreeMap;
use std::fs::Permissions;
use std::io::{ErrorKind, Result as IoResult};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use axum::Error as BodyError;
use axum::body::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use futures_util::{Stream, StreamExt};
use lorebay_core::{
    DownloadRequest, DownloadSpec, FilePage, FileStorage, StoredFilePage, UploadRequest, UploadSpec,
};
use lorebay_storage::{
    FileOperation, LocalFile, StoredFileKind, list_files, load_key, sign, storage_directory, verify,
};
use lorebay_types::{Secret, now_millis};
use lorebay_web_api::{LocalFiles, LocalFilesError};
use tempfile::{Builder, TempPath};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::ServerConfig;
use crate::bases::resolve as resolve_bases;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LocalDirectory {
    files: PathBuf,
    temporary: PathBuf,
    key: Secret<Vec<u8>>,
    origin: String,
    pub size_limit: u64,
    slots: Arc<Semaphore>,
    idle_timeout: Duration,
}

impl LocalDirectory {
    pub async fn open(config: &ServerConfig, size_limit: u64) -> Result<Self> {
        let bases = resolve_bases(&config.bases)?;
        Self::open_with_web(config, size_limit, &bases.web).await
    }

    pub(crate) async fn open_with_web(
        config: &ServerConfig,
        size_limit: u64,
        web: &Url,
    ) -> Result<Self> {
        let files = config.data_directory.join("agent_files");
        let temporary = config.data_directory.join("uploads");
        create_storage_directory(&files).await?;
        create_storage_directory(&temporary).await?;
        storage_directory(&files).await?;
        storage_directory(&temporary).await?;
        File::open(&config.data_directory).await?.sync_all().await?;
        Ok(Self::builder()
            .files(files)
            .temporary(temporary)
            .key(load_key(&config.data_directory)?)
            .origin(web.as_str().trim_end_matches('/'))
            .size_limit(size_limit)
            .idle_timeout(Duration::from_secs(config.upload_idle_timeout_seconds))
            .slots(Arc::new(Semaphore::new(
                config.upload_concurrency_limit as usize,
            )))
            .build())
    }

    pub fn authorize(
        &self,
        operation: FileOperation<'_>,
        location: &str,
        expiry: i64,
        signature: &str,
    ) -> Result<(), LocalFilesError> {
        if !valid_location(location)
            || !verify(self.key.expose(), operation, location, expiry, signature)
        {
            return Err(LocalFilesError::UrlInvalid);
        }
        if expiry <= now_millis().map_err(|_| LocalFilesError::UrlInvalid)? {
            return Err(LocalFilesError::UrlExpired);
        }
        Ok(())
    }

    pub async fn open_download(&self, location: &str) -> Result<(File, u64), LocalFilesError> {
        let path = self
            .resolve(location)
            .map_err(|_| LocalFilesError::UrlInvalid)?;
        let file = File::open(path).await.map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                LocalFilesError::NotFound
            } else {
                LocalFilesError::Io(error)
            }
        })?;
        let metadata = file.metadata().await?;
        if !metadata.is_file() {
            return Err(LocalFilesError::NotFound);
        }
        Ok((file, metadata.len()))
    }

    pub fn admit(&self) -> Result<OwnedSemaphorePermit, LocalFilesError> {
        self.slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| LocalFilesError::TooMany)
    }

    pub async fn receive<S, D, E>(
        &self,
        location: &str,
        mut stream: S,
    ) -> Result<(), LocalFilesError>
    where
        S: Stream<Item = Result<D, E>> + Unpin,
        D: AsRef<[u8]>,
    {
        let destination = self
            .resolve(location)
            .map_err(|_| LocalFilesError::UrlInvalid)?;
        if fs::try_exists(&destination).await? {
            return Err(LocalFilesError::AlreadyExists);
        }
        let temporary = Builder::new()
            .prefix("upload-")
            .tempfile_in(&self.temporary)?;
        let (file, path) = temporary.into_parts();
        let mut file = File::from_std(file);
        file.set_permissions(Permissions::from_mode(STORED_FILE_MODE))
            .await?;
        let mut size = 0u64;
        while let Some(chunk) = timeout(self.idle_timeout, stream.next())
            .await
            .map_err(|_| LocalFilesError::Interrupted)?
        {
            let chunk = chunk.map_err(|_| LocalFilesError::Interrupted)?;
            let bytes = chunk.as_ref();
            size = size
                .checked_add(bytes.len() as u64)
                .ok_or(LocalFilesError::TooLarge)?;
            if size > self.size_limit {
                return Err(LocalFilesError::TooLarge);
            }
            file.write_all(bytes).await?;
        }
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        self.publish(path, destination).await
    }

    async fn publish(
        &self,
        temporary: TempPath,
        destination: PathBuf,
    ) -> Result<(), LocalFilesError> {
        let directory = File::open(&self.files).await?;
        match fs::hard_link(&temporary, &destination).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(LocalFilesError::AlreadyExists);
            }
            Err(error) => return Err(error.into()),
        }
        let result = async {
            directory.sync_all().await?;
            temporary.close()?;
            Ok(())
        }
        .await;
        if result.is_err() {
            fs::remove_file(destination).await?;
            directory.sync_all().await?;
        }
        result
    }

    fn signed_url(
        &self,
        operation: FileOperation<'_>,
        location: &str,
        lifetime: Duration,
    ) -> Result<(Url, i64)> {
        self.resolve(location)?;
        let expiry = now_millis()
            .map_err(anyhow::Error::from)?
            .checked_add(i64::try_from(lifetime.as_millis())?)
            .context("file URL expiry overflow")?;
        let signature = sign(self.key.expose(), operation, location, expiry)?;
        let mut url = Url::parse(&format!("{}/files/{location}", self.origin))?;
        url.query_pairs_mut()
            .append_pair("expires", &expiry.to_string())
            .append_pair("signature", &signature);
        Ok((url, expiry))
    }

    fn resolve(&self, location: &str) -> Result<PathBuf> {
        if !valid_location(location) {
            bail!("invalid file storage location");
        }
        Ok(self.files.join(location))
    }
}

impl LocalFiles for LocalDirectory {
    fn authorize(
        &self,
        operation: FileOperation<'_>,
        location: &str,
        expiry: i64,
        signature: &str,
    ) -> Result<(), LocalFilesError> {
        self.authorize(operation, location, expiry, signature)
    }

    fn size_limit(&self) -> u64 {
        self.size_limit
    }

    fn admit(&self) -> Result<OwnedSemaphorePermit, LocalFilesError> {
        self.admit()
    }

    fn open_download<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<(File, u64), LocalFilesError>> {
        Box::pin(self.open_download(location))
    }

    fn receive<'a>(
        &'a self,
        location: &'a str,
        stream: BoxStream<'a, Result<Bytes, BodyError>>,
    ) -> BoxFuture<'a, Result<(), LocalFilesError>> {
        Box::pin(self.receive(location, stream))
    }
}

impl FileStorage for LocalDirectory {
    fn download_url<'a>(
        &'a self,
        download: DownloadSpec<'a>,
    ) -> BoxFuture<'a, Result<DownloadRequest>> {
        Box::pin(async move {
            let file_name = download.presentation.file_name;
            let (mut url, expires_at) = self.signed_url(
                FileOperation::Download(&file_name),
                download.location,
                download.lifetime,
            )?;
            url.query_pairs_mut().append_pair("file_name", &file_name);
            Ok(DownloadRequest {
                url: Secret::from(String::from(url)),
                expires_at,
            })
        })
    }

    fn upload_url<'a>(&'a self, upload: UploadSpec<'a>) -> BoxFuture<'a, Result<UploadRequest>> {
        Box::pin(async move {
            let (url, expires_at) =
                self.signed_url(FileOperation::Upload, upload.location, upload.lifetime)?;
            Ok(UploadRequest {
                method: "PUT".to_owned(),
                url: Secret::from(String::from(url)),
                headers: BTreeMap::from([("If-None-Match".to_owned(), "*".to_owned())]),
                expires_at,
            })
        })
    }

    fn size<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<Option<u64>>> {
        Box::pin(async move {
            match fs::symlink_metadata(self.resolve(location)?).await {
                Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
                Ok(_) => bail!("file storage location is not a regular file"),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            storage_directory(&self.files).await?;
            match fs::remove_file(self.resolve(location)?).await {
                Ok(()) => File::open(&self.files).await?.sync_all().await?,
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Ok(())
        })
    }

    fn list<'a>(&'a self, request: FilePage<'a>) -> BoxFuture<'a, Result<StoredFilePage>> {
        Box::pin(page::list(self.files.clone(), request))
    }
}

impl LocalDirectory {
    pub async fn remove_local_leftovers(&self, lifetime: Duration) -> Result<u64> {
        let cutoff = SystemTime::now()
            .checked_sub(lifetime)
            .context("Local file cleanup cutoff is out of range")?;
        let uploads = list_files(self.temporary.clone(), StoredFileKind::Temporary);
        let agent_files = list_files(self.files.clone(), StoredFileKind::AgentFile);
        let mut entries = uploads.chain(agent_files).boxed();
        let mut removed = 0;
        while let Some(file) = entries.next().await {
            let file = file?;
            if file.modified < cutoff
                && (file.kind == StoredFileKind::Temporary
                    || !file.name.to_str().is_some_and(valid_location))
            {
                removed += u64::from(self.remove_listed(&file).await?);
            }
        }
        Ok(removed)
    }

    async fn remove_listed(&self, file: &LocalFile) -> Result<bool> {
        let directory = match file.kind {
            StoredFileKind::AgentFile => &self.files,
            StoredFileKind::Temporary => &self.temporary,
        };
        storage_directory(directory).await?;
        let mut components = Path::new(&file.name).components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            bail!("invalid listed storage file name");
        }
        let path = directory.join(&file.name);
        let metadata = match fs::symlink_metadata(&path).await {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() || metadata.modified()? != file.modified {
            return Ok(false);
        }
        match fs::remove_file(path).await {
            Ok(()) => File::open(directory).await?.sync_all().await?,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }
}

const STORAGE_DIRECTORY_MODE: u32 = 0o700;
const STORED_FILE_MODE: u32 = 0o600;

async fn create_storage_directory(directory: &Path) -> IoResult<()> {
    match fs::DirBuilder::new()
        .mode(STORAGE_DIRECTORY_MODE)
        .create(directory)
        .await
    {
        // The umask can clear owner bits, so set the exact mode after creation.
        Ok(()) => {
            fs::set_permissions(directory, Permissions::from_mode(STORAGE_DIRECTORY_MODE)).await
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

fn valid_location(location: &str) -> bool {
    Uuid::parse_str(location)
        .is_ok_and(|id| id.get_version_num() == 7 && id.to_string() == location)
}

mod page;
