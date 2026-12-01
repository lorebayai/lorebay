use std::fs::File;
use std::io::{ErrorKind, Seek, SeekFrom};
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    let started = Instant::now();
    ensure!(page.limit > 0, "File page limit must be positive");
    storage_directory(&directory).await?;
    let cursor = page
        .cursor
        .map(serde_json::from_str::<DirectoryCursor>)
        .transpose()?;
    let limit = page.limit;
    let path = directory.clone();
    let page = spawn_blocking(move || read_page(path, cursor, limit)).await??;
    let mut cursor = page.cursor;
    let mut files = Vec::new();
    for entry in page.entries {
        if let Some(location) = entry.location
            && let Some(file) = stored_file(&directory, location).await?
        {
            files.push(file);
        }
        cursor.cookie = entry.cookie;
        if started.elapsed() >= PAGE_WORK_BUDGET {
            return Ok(StoredFilePage {
                files,
                next_cursor: Some(serde_json::to_string(&cursor)?),
            });
        }
    }
    Ok(StoredFilePage {
        files,
        next_cursor: if page.complete {
            None
        } else {
            Some(serde_json::to_string(&cursor)?)
        },
    })
}

const READ_BUFFER_BYTES: usize = 8192;
// Leave time in the cleanup call for reference checks and its checkpoint commit.
const PAGE_WORK_BUDGET: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DirectoryCursor {
    device: u64,
    inode: u64,
    cookie: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DirectoryEntry {
    location: Option<String>,
    cookie: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DirectoryPage {
    cursor: DirectoryCursor,
    entries: Vec<DirectoryEntry>,
    complete: bool,
}

fn read_page(
    directory: PathBuf,
    cursor: Option<DirectoryCursor>,
    limit: usize,
) -> Result<DirectoryPage> {
    let mut file = File::open(directory)?;
    let metadata = file.metadata()?;
    let cursor = cursor
        .filter(|cursor| cursor.device == metadata.dev() && cursor.inode == metadata.ino())
        .unwrap_or(DirectoryCursor {
            device: metadata.dev(),
            inode: metadata.ino(),
            cookie: 0,
        });
    file.seek(SeekFrom::Start(cursor.cookie))
        .context("could not resume the directory cursor")?;
    let mut buffer = [MaybeUninit::uninit(); READ_BUFFER_BYTES];
    let mut directory = RawDir::new(file, &mut buffer);
    let mut entries = Vec::new();
    for _ in 0..limit {
        let Some(entry) = directory.next() else {
            return Ok(DirectoryPage {
                cursor,
                entries,
                complete: true,
            });
        };
        let entry = entry?;
        entries.push(DirectoryEntry {
            location: entry
                .file_name()
                .to_str()
                .ok()
                .filter(|name| valid_location(name))
                .map(str::to_owned),
            cookie: entry.next_entry_cookie(),
        });
    }
    Ok(DirectoryPage {
        cursor,
        entries,
        complete: false,
    })
}

async fn stored_file(directory: &Path, location: String) -> Result<Option<StoredFile>> {
    let metadata = match fs::symlink_metadata(directory.join(&location)).await {
        Ok(metadata) => metadata,
        Err(cause) if cause.kind() == ErrorKind::NotFound => return Ok(None),
        Err(cause) => return Err(cause.into()),
    };
    if !metadata.is_file() {
        return Ok(None);
    }
    Ok(Some(StoredFile {
        location,
        modified: metadata.modified()?,
    }))
}
