use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tempfile::{NamedTempFile, TempPath};
use uuid::Uuid;

use super::{DIR_MODE, LocalBlobStore, create_dir_synced, io_error, missing_ok, upload_hash};
use crate::scope::valid_path;
use crate::{Part, StorageError, Upload};

impl LocalBlobStore {
    pub(super) fn abort_upload(&self, upload: &Upload) -> Result<(), StorageError> {
        missing_ok(fs::remove_dir_all(self.upload_dir(upload)?))
    }

    pub(super) fn complete_upload(
        &self,
        upload: &Upload,
        parts: Vec<Part>,
    ) -> Result<(), StorageError> {
        let directory = self.upload_dir(upload)?;
        let target = self.path_of(&upload.location)?;
        for part in &parts {
            if part.tag != format!("part-{:05}", part.number) {
                return Err(StorageError::InvalidLocation(part.tag.clone()));
            }
        }
        File::open(directory.join("upload")).map_err(io_error)?;
        if parts.is_empty() {
            return Err(StorageError::InvalidLocation(upload.location.clone()));
        }
        // Removing the upload also removes the source of any pending final hard link.
        let mut temp = new_temp_file(&directory).map_err(io_error)?;
        for part in parts {
            let mut input = File::open(directory.join(part.tag)).map_err(io_error)?;
            io::copy(&mut input, &mut temp).map_err(io_error)?;
        }
        temp.as_file().sync_all().map_err(io_error)?;
        link_into_place(temp.into_temp_path(), &target, &self.base)?;
        fs::remove_dir_all(directory).map_err(io_error)
    }

    pub(super) fn create_object(&self, location: &str, bytes: &[u8]) -> Result<(), StorageError> {
        let target = self.path_of(location)?;
        self.refuse_staging(location)?;
        let mut temp = new_temp_file(&self.writes).map_err(io_error)?;
        temp.write_all(bytes).map_err(io_error)?;
        temp.as_file().sync_all().map_err(io_error)?;
        link_into_place(temp.into_temp_path(), &target, &self.base)
    }

    pub(super) fn start_upload(&self, location: &str) -> Result<Upload, StorageError> {
        self.path_of(location)?;
        self.refuse_staging(location)?;
        let upload = Upload {
            location: location.to_owned(),
            upload_id: format!("{}.{}", upload_hash(location), Uuid::now_v7()),
        };
        let directory = self.upload_dir(&upload)?;
        DirBuilder::new()
            .mode(DIR_MODE)
            .create(&directory)
            .map_err(io_error)?;
        fs::set_permissions(&directory, Permissions::from_mode(DIR_MODE)).map_err(io_error)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(super::FILE_MODE)
            .open(directory.join("upload"))
            .and_then(|file| file.set_permissions(Permissions::from_mode(super::FILE_MODE)))
            .map_err(io_error)?;
        Ok(upload)
    }

    pub(super) fn write_part(
        &self,
        upload: &Upload,
        number: u32,
        bytes: &[u8],
    ) -> Result<Part, StorageError> {
        let directory = self.upload_dir(upload)?;
        let mut temp = new_temp_file(&directory).map_err(io_error)?;
        temp.write_all(bytes).map_err(io_error)?;
        temp.as_file().sync_all().map_err(io_error)?;
        let tag = format!("part-{number:05}");
        fs::rename(temp.path(), directory.join(&tag)).map_err(io_error)?;
        Ok(Part { number, tag })
    }

    fn upload_dir(&self, upload: &Upload) -> Result<PathBuf, StorageError> {
        self.path_of(&upload.location)?;
        if !valid_path(&upload.upload_id)
            || upload.upload_id.contains('/')
            || !upload
                .upload_id
                .starts_with(&format!("{}.", upload_hash(&upload.location)))
        {
            return Err(StorageError::InvalidLocation(upload.upload_id.clone()));
        }
        Ok(self.writes.join(&upload.upload_id))
    }
}

fn new_temp_file(directory: &Path) -> io::Result<NamedTempFile> {
    let temp = NamedTempFile::new_in(directory)?;
    temp.as_file()
        .set_permissions(Permissions::from_mode(super::FILE_MODE))?;
    Ok(temp)
}

fn link_into_place(temp: TempPath, target: &Path, boundary: &Path) -> Result<(), StorageError> {
    let parent = target
        .parent()
        .ok_or_else(|| StorageError::InvalidLocation(target.display().to_string()))?;
    create_dir_synced(parent, boundary, &mut Vec::new()).map_err(io_error)?;
    // A hard link refuses an existing name atomically; rename would overwrite it.
    fs::hard_link(&temp, target).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => StorageError::AlreadyExists(Box::new(error)),
        _ => io_error(error),
    })?;
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(io_error)?;
    temp.close().map_err(io_error)
}
