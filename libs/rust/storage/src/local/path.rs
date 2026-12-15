use std::ffi::{CStr, OsStr, OsString};
use std::fs::File;
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, fstat, open, openat, statat, unlinkat};
use rustix::io::Errno;

use super::{LocalBlobStore, io_error, upload_hash};
use crate::StorageError;

const DIRECTORY_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

impl LocalBlobStore {
    pub(super) fn open_directory(&self, relative: &Path) -> Result<OwnedFd, StorageError> {
        let mut directory = open(
            &self.base,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(path_error)?;
        for component in relative.components() {
            directory = open_child(&directory, component.as_os_str())?;
        }
        Ok(directory)
    }

    pub(super) fn open_parent(&self, location: &str) -> Result<(OwnedFd, OsString), StorageError> {
        self.path_of(location)?;
        let path = Path::new(location);
        let name = path
            .file_name()
            .ok_or_else(|| StorageError::InvalidLocation(location.to_owned()))?;
        let directory = self.open_directory(path.parent().unwrap_or(Path::new("")))?;
        Ok((directory, name.to_os_string()))
    }

    pub(super) fn open_regular(&self, location: &str) -> Result<File, StorageError> {
        let (directory, name) = self.open_parent(location)?;
        let stat = statat(&directory, &name, AtFlags::SYMLINK_NOFOLLOW).map_err(path_error)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(StorageError::NotFound);
        }
        let descriptor = match openat(
            &directory,
            &name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(descriptor) => descriptor,
            Err(error) => {
                let stat =
                    statat(&directory, &name, AtFlags::SYMLINK_NOFOLLOW).map_err(path_error)?;
                if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                    return Err(StorageError::NotFound);
                }
                return Err(path_error(error));
            }
        };
        let stat = fstat(&descriptor).map_err(path_error)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(StorageError::NotFound);
        }
        Ok(File::from(descriptor))
    }

    pub(super) fn unlink_location(&self, location: &str) -> Result<(), StorageError> {
        let (directory, name) = match self.open_parent(location) {
            Err(StorageError::NotFound) => return Ok(()),
            result => result?,
        };
        absent_ok(unlinkat(&directory, &name, AtFlags::empty()))
    }

    pub(super) fn remove_staging_parent(&self, location: &str) -> Result<(), StorageError> {
        let Some((parent, _)) = location.rsplit_once('/') else {
            return Ok(());
        };
        if parent == format!("{}.writes", self.root.prefix()) {
            return Ok(());
        }
        let (directory, name) = match self.open_parent(parent) {
            Err(StorageError::NotFound) => return Ok(()),
            result => result?,
        };
        match unlinkat(&directory, &name, AtFlags::REMOVEDIR) {
            Err(Errno::NOTEMPTY) => Ok(()),
            result => absent_ok(result),
        }
    }

    pub(super) fn remove_uploads(&self, location: &str) -> Result<(), StorageError> {
        let directory =
            match self.open_directory(Path::new(&format!("{}.writes", self.root.prefix()))) {
                Err(StorageError::NotFound) => return Ok(()),
                result => result?,
            };
        let hash = format!("{}.", upload_hash(location));
        let mut names = Vec::new();
        for entry in entries(&directory)? {
            let entry = entry.map_err(path_error)?;
            if entry.file_name().to_string_lossy().starts_with(&hash) {
                names.push(entry.file_name().to_owned());
            }
        }
        for name in names {
            remove_entry(&directory, &name)?;
        }
        Ok(())
    }
}

pub(super) fn entries(directory: &OwnedFd) -> Result<Dir, StorageError> {
    Dir::new(directory.try_clone().map_err(io_error)?).map_err(path_error)
}

pub(super) fn open_child(directory: &OwnedFd, name: &OsStr) -> Result<OwnedFd, StorageError> {
    openat(directory, name, DIRECTORY_FLAGS, Mode::empty()).map_err(path_error)
}

pub(super) fn path_error(error: Errno) -> StorageError {
    match error {
        Errno::NOENT | Errno::NOTDIR | Errno::LOOP => StorageError::NotFound,
        error => io_error(error.into()),
    }
}

fn absent_ok(result: Result<(), Errno>) -> Result<(), StorageError> {
    match result.map_err(path_error) {
        Err(StorageError::NotFound) => Ok(()),
        result => result,
    }
}

fn remove_entry(directory: &OwnedFd, name: &CStr) -> Result<(), StorageError> {
    let stat = match statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(path_error) {
        Err(StorageError::NotFound) => return Ok(()),
        result => result?,
    };
    let flags = if FileType::from_raw_mode(stat.st_mode) == FileType::Directory {
        let child =
            match openat(directory, name, DIRECTORY_FLAGS, Mode::empty()).map_err(path_error) {
                Err(StorageError::NotFound) => return Ok(()),
                result => result?,
            };
        let names = entries(&child)?
            .map(|entry| entry.map(|entry| entry.file_name().to_owned()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(path_error)?;
        for name in names {
            if !matches!(name.to_bytes(), b"." | b"..") {
                remove_entry(&child, &name)?;
            }
        }
        AtFlags::REMOVEDIR
    } else {
        AtFlags::empty()
    };
    absent_ok(unlinkat(directory, name, flags))
}
