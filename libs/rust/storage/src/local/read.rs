use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use futures_util::{TryStreamExt, stream};
use rustix::fs::{AtFlags, FileType, Stat, statat};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;
use typed_builder::TypedBuilder;

use super::path::{entries, open_child, path_error};
use super::{LocalBlobStore, io_error};
use crate::scope::valid_path;
use crate::{BlobObject, BlobPage, ByteStream, LIST_PAGE_LIMIT, StorageError};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Listing<'a> {
    prefix: &'a str,
    cursor: Option<&'a str>,
    limit: usize,
    #[builder(default = Vec::new())]
    objects: Vec<BlobObject>,
}

impl LocalBlobStore {
    pub(super) fn delete_object(&self, location: &str) -> Result<(), StorageError> {
        let staging = format!("{}.writes/", self.root.prefix());
        if location.starts_with(&staging) {
            self.unlink_location(location)?;
            return self.remove_staging_parent(location);
        }
        self.remove_uploads(location)?;
        self.unlink_location(location)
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
        let empty = BlobPage {
            objects: Vec::new(),
            cursor: None,
        };
        let directory_prefix = format!("{directory}/");
        if !directory.is_empty()
            && cursor.is_some_and(|cursor| {
                directory_prefix.as_str() <= cursor && !cursor.starts_with(&directory_prefix)
            })
        {
            return Ok(empty);
        }
        let descriptor = match self.open_directory(Path::new(directory)) {
            Err(StorageError::NotFound) => return Ok(empty),
            result => result?,
        };
        let limit = usize::try_from(LIST_PAGE_LIMIT).map_err(anyhow::Error::from)?;
        let mut listing = Listing::builder()
            .prefix(prefix)
            .cursor(cursor)
            .limit(limit + 1)
            .build();
        listing.walk(descriptor, directory)?;
        let mut objects = listing.objects;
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
        self.path_of(location)?;
        if range.as_ref().is_some_and(Range::is_empty) {
            return Ok(Box::pin(stream::empty()));
        }
        let location = location.to_owned();
        let file = self
            .blocking(move |store| store.open_regular(&location))
            .await?;
        let mut file = File::from_std(file);
        let metadata = file.metadata().await.map_err(io_error)?;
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
    fn walk(&mut self, directory: OwnedFd, prefix: &str) -> Result<(), StorageError> {
        for (location, name) in self.ordered_entries(&directory, prefix)? {
            match self.visit(&directory, location, &name) {
                Err(StorageError::NotFound) => (),
                result => result?,
            }
            if self.objects.len() == self.limit {
                break;
            }
        }
        Ok(())
    }

    fn visit(
        &mut self,
        directory: &OwnedFd,
        location: String,
        name: &OsStr,
    ) -> Result<(), StorageError> {
        if location.ends_with('/') {
            let child = open_child(directory, name)?;
            return self.walk(child, location.trim_end_matches('/'));
        }
        let stat = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(path_error)?;
        if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile {
            self.objects.push(BlobObject {
                location,
                modified_at: modified_at(&stat)?,
            });
        }
        Ok(())
    }

    fn ordered_entries(
        &self,
        directory: &OwnedFd,
        prefix: &str,
    ) -> Result<Vec<(String, OsString)>, StorageError> {
        let mut ordered = Vec::new();
        for entry in entries(directory)? {
            let entry = entry.map_err(path_error)?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if matches!(name.as_bytes(), b"." | b"..") {
                continue;
            }
            let stat = match statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(path_error)
            {
                Err(StorageError::NotFound) => continue,
                result => result?,
            };
            let kind = FileType::from_raw_mode(stat.st_mode);
            if !matches!(kind, FileType::Directory | FileType::RegularFile) {
                continue;
            }
            let mut key = if prefix.is_empty() {
                name.to_string_lossy().into_owned()
            } else {
                format!("{prefix}/{}", name.to_string_lossy())
            };
            if kind == FileType::Directory {
                key.push('/');
            }
            if self.includes(&key, kind) {
                ordered.push((key, name.to_os_string()));
            }
        }
        ordered.sort_unstable();
        Ok(ordered)
    }

    fn includes(&self, key: &str, kind: FileType) -> bool {
        let directory = kind == FileType::Directory;
        (key.starts_with(self.prefix) || directory && self.prefix.starts_with(key))
            && !self
                .cursor
                .is_some_and(|cursor| key <= cursor && !(directory && cursor.starts_with(key)))
    }
}

fn modified_at(stat: &Stat) -> Result<SystemTime, StorageError> {
    let seconds = i128::from(stat.st_mtime);
    let whole =
        Duration::from_secs(u64::try_from(seconds.unsigned_abs()).map_err(anyhow::Error::from)?);
    let nanos = u32::try_from(i128::from(stat.st_mtime_nsec)).map_err(anyhow::Error::from)?;
    let time = if seconds < 0 {
        UNIX_EPOCH.checked_sub(whole)
    } else {
        UNIX_EPOCH.checked_add(whole)
    };
    time.and_then(|time| time.checked_add(Duration::new(0, nanos)))
        .ok_or_else(|| anyhow!("object modification time is out of range").into())
}
