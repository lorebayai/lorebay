use std::fs::{self, ReadDir};
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::path::{Path, PathBuf};

use futures_util::{TryStreamExt, stream};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;
use typed_builder::TypedBuilder;

use super::{LocalBlobStore, io_error, missing_ok, upload_hash};
use crate::scope::valid_path;
use crate::{BlobObject, BlobPage, ByteStream, LIST_PAGE_LIMIT, StorageError};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Listing<'a> {
    base: &'a Path,
    prefix: &'a str,
    cursor: Option<&'a str>,
    limit: usize,
    #[builder(default = Vec::new())]
    objects: Vec<BlobObject>,
}

impl LocalBlobStore {
    pub(super) fn delete_object(&self, location: &str) -> Result<(), StorageError> {
        let path = self.path_of(location)?;
        let staging = format!("{}.writes/", self.root.prefix());
        if location.starts_with(&staging) {
            match fs::remove_file(&path) {
                Err(error) if error.kind() == ErrorKind::NotADirectory => (),
                result => missing_ok(result)?,
            }
            if let Some(parent) = path.parent().filter(|parent| *parent != self.writes) {
                match fs::remove_dir(parent) {
                    Ok(()) => (),
                    Err(error)
                        if matches!(
                            error.kind(),
                            ErrorKind::NotFound
                                | ErrorKind::NotADirectory
                                | ErrorKind::DirectoryNotEmpty
                        ) => {}
                    Err(error) => return Err(io_error(error)),
                }
            }
            return Ok(());
        }
        match fs::remove_file(path) {
            Err(error) if error.kind() == ErrorKind::NotADirectory => (),
            result => missing_ok(result)?,
        }
        let hash = format!("{}.", upload_hash(location));
        for entry in fs::read_dir(&self.writes).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            if entry.file_name().to_string_lossy().starts_with(&hash) {
                missing_ok(fs::remove_dir_all(entry.path()))?;
            }
        }
        Ok(())
    }

    pub(super) fn list_objects(
        &self,
        prefix: &str,
        cursor: Option<&str>,
    ) -> Result<BlobPage, StorageError> {
        if !prefix.is_empty() && !valid_path(prefix.strip_suffix('/').unwrap_or(prefix)) {
            return Err(StorageError::InvalidLocation(prefix.to_owned()));
        }
        let directory = prefix
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory);
        let mut objects = Vec::new();
        let directory_prefix = format!("{directory}/");
        if !directory.is_empty()
            && cursor.is_some_and(|cursor| {
                directory_prefix.as_str() <= cursor && !cursor.starts_with(&directory_prefix)
            })
        {
            return Ok(BlobPage {
                objects,
                cursor: None,
            });
        }
        let entries = match fs::read_dir(self.base.join(directory)) {
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(BlobPage {
                    objects,
                    cursor: None,
                });
            }
            result => result.map_err(io_error)?,
        };
        let limit = usize::try_from(LIST_PAGE_LIMIT).map_err(anyhow::Error::from)?;
        let mut listing = Listing::builder()
            .base(self.base.as_path())
            .prefix(prefix)
            .cursor(cursor)
            .limit(limit + 1)
            .build();
        listing.walk(entries).map_err(io_error)?;
        objects = listing.objects;
        let more = objects.len() > limit;
        objects.truncate(limit);
        let cursor = if more {
            objects.last().map(|object| object.location.clone())
        } else {
            None
        };
        Ok(BlobPage { objects, cursor })
    }

    pub(super) async fn read_object(
        &self,
        location: &str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> Result<ByteStream<'static>, StorageError> {
        let path = self.path_of(location)?;
        if range.as_ref().is_some_and(Range::is_empty) {
            return Ok(Box::pin(stream::empty()));
        }
        let mut file = File::open(path).await.map_err(|error| match error.kind() {
            ErrorKind::NotADirectory => StorageError::NotFound,
            _ => io_error(error),
        })?;
        let metadata = file.metadata().await.map_err(io_error)?;
        if !metadata.is_file() {
            return Err(StorageError::NotFound);
        }
        let length = range
            .as_ref()
            .map_or(metadata.len(), |range| range.end - range.start);
        if length > max_bytes {
            return Err(StorageError::TooLarge { limit: max_bytes });
        }
        let reader = if let Some(range) = range {
            file.seek(SeekFrom::Start(range.start))
                .await
                .map_err(io_error)?;
            file.take(length)
        } else {
            file.take(metadata.len())
        };
        Ok(Box::pin(ReaderStream::new(reader).map_err(io_error)))
    }
}

impl Listing<'_> {
    fn walk(&mut self, entries: ReadDir) -> io::Result<()> {
        for (location, path) in self.ordered_entries(entries)? {
            match self.visit(location, path) {
                Err(error) if error.kind() == ErrorKind::NotFound => (),
                result => result?,
            }
            if self.objects.len() == self.limit {
                break;
            }
        }
        Ok(())
    }

    fn visit(&mut self, location: String, path: PathBuf) -> io::Result<()> {
        if location.ends_with('/') {
            return self.walk(fs::read_dir(&path)?);
        }
        self.objects.push(BlobObject {
            location,
            modified_at: fs::metadata(path)?.modified()?,
        });
        Ok(())
    }

    fn ordered_entries(&self, entries: ReadDir) -> io::Result<Vec<(String, PathBuf)>> {
        let mut ordered = Vec::new();
        for entry in entries {
            let result: io::Result<Option<_>> = (|| {
                let entry = entry?;
                let kind = entry.file_type()?;
                if !kind.is_dir() && !kind.is_file() {
                    return Ok(None);
                }
                let path = entry.path();
                let mut key = path
                    .strip_prefix(self.base)
                    .map_err(io::Error::other)?
                    .to_string_lossy()
                    .into_owned();
                if kind.is_dir() {
                    key.push('/');
                }
                if !(key.starts_with(self.prefix) || kind.is_dir() && self.prefix.starts_with(&key))
                    || self.cursor.is_some_and(|cursor| {
                        key.as_str() <= cursor && !(kind.is_dir() && cursor.starts_with(&key))
                    })
                {
                    return Ok(None);
                }
                Ok(Some((key, path)))
            })();
            let entry = match result {
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                result => result?,
            };
            let Some(entry) = entry else { continue };
            ordered.push(entry);
        }
        ordered.sort_unstable();
        Ok(ordered)
    }
}
