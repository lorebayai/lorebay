// TODO(#350): replace URL-based local file storage with the blob store.
use std::path::Path;

use anyhow::{Result, bail};
use tokio::fs;

pub async fn storage_directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path).await?.is_dir() {
        bail!("file storage directory must be a directory, not a symbolic link");
    }
    Ok(())
}
