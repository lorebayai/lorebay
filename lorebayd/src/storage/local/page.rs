use std::fs::File;
use std::io::{ErrorKind, Seek, SeekFrom};
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use lorebay_lib_core::{FilePage, StoredFile, StoredFilePage};
use rustix::fs::RawDir;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;

use super::super::listing::storage_directory;
use super::valid_location;

pub(super) async fn list(directory: PathBuf, page: FilePage<'_>) -> Result<StoredFilePage> {
    ensure!(page.limit > 0, "File page limit must be positive");
    storage_directory(&directory).await?;
    let cursor = page
        .cursor
        .map(serde_json::from_str::<DirectoryCursor>)
        .transpose()?;
    let limit = page.limit;
    let path = directory.clone();
    let entries = spawn_blocking(move || read_page(path, cursor, limit)).await??;
    let mut files = Vec::new();
    for location in entries.locations {
        let metadata = match fs::symlink_metadata(directory.join(&location)).await {
            Ok(metadata) => metadata,
            Err(cause) if cause.kind() == ErrorKind::NotFound => continue,
            Err(cause) => return Err(cause.into()),
        };
        if metadata.is_file() {
            files.push(StoredFile {
                location,
                modified: metadata.modified()?,
            });
        }
    }
    Ok(StoredFilePage {
        files,
        next_cursor: entries.next_cursor,
    })
}

const READ_BUFFER_BYTES: usize = 8192;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DirectoryCursor {
    device: u64,
    inode: u64,
    cookie: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DirectoryPage {
    locations: Vec<String>,
    next_cursor: Option<String>,
}

fn read_page(
    directory: PathBuf,
    cursor: Option<DirectoryCursor>,
    limit: usize,
) -> Result<DirectoryPage> {
    let mut file = File::open(directory)?;
    let metadata = file.metadata()?;
    let mut next = DirectoryCursor {
        device: metadata.dev(),
        inode: metadata.ino(),
        cookie: 0,
    };
    if let Some(cursor) = cursor
        && cursor.device == next.device
        && cursor.inode == next.inode
    {
        file.seek(SeekFrom::Start(cursor.cookie))
            .context("could not resume the directory cursor")?;
    }
    let mut buffer = [MaybeUninit::uninit(); READ_BUFFER_BYTES];
    let mut entries = RawDir::new(file, &mut buffer);
    let mut locations = Vec::new();
    for _ in 0..limit {
        let Some(entry) = entries.next() else {
            return Ok(DirectoryPage {
                locations,
                next_cursor: None,
            });
        };
        let entry = entry?;
        next.cookie = entry.next_entry_cookie();
        if let Ok(name) = entry.file_name().to_str()
            && valid_location(name)
        {
            locations.push(name.to_owned());
        }
    }
    Ok(DirectoryPage {
        locations,
        next_cursor: Some(serde_json::to_string(&next)?),
    })
}
