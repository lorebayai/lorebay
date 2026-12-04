use std::fs::{DirBuilder, Permissions, set_permissions};
use std::io::{ErrorKind, Result as IoResult};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;

/// Creates missing parents with mode 0700 and preserves permissions on existing directories.
pub(crate) fn create_data_directory(directory: &Path) -> IoResult<()> {
    match DirBuilder::new()
        .mode(DATA_DIRECTORY_MODE)
        .create(directory)
    {
        // The umask can clear owner bits, so set the exact mode after creation.
        Ok(()) => set_permissions(directory, Permissions::from_mode(DATA_DIRECTORY_MODE)),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let parent = directory
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .ok_or(error)?;
            create_data_directory(parent)?;
            create_data_directory(directory)
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists && directory.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

const DATA_DIRECTORY_MODE: u32 = 0o700;
