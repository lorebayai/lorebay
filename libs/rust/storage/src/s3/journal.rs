use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use aws_sdk_s3::Client;
use aws_sdk_s3::error::DisplayErrorContext;
use aws_sdk_s3::operation::list_object_versions::ListObjectVersionsOutput;
use aws_sdk_s3::types::{ObjectLockConfiguration, ObjectLockEnabled, ObjectLockRetentionMode};
use bytes::{Bytes, BytesMut};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;

use super::{client, reader};
use crate::{JOURNAL_ENTRY_MAX_BYTES, JOURNAL_TIMEOUT, JournalEntry, JournalPage, StorageError};

const JOURNAL_PAGE_LIMIT: i32 = 32;
const JOURNAL_WRITE_ATTEMPTS: u32 = 3;
const JOURNAL_RETRY_BACKOFF: Duration = Duration::from_millis(100);
const RETENTION_DAYS: u64 = 42;
// S3 counts a year of default retention as 365 days.
const YEAR_DAYS: i32 = 365;
const JOURNAL_BUCKET_KEY: &str = "storage.s3.journal_bucket";
const NO_LOCK_CONFIGURATION: &str = "ObjectLockConfigurationNotFoundError";
const DAY_SECONDS: u64 = 86_400;
// A lock note is named `!lock-<unix seconds>-<lock days>`, which sorts before every entry name.
const LOCK_NOTE_PREFIX: &str = "!lock-";
// Sorts after every lock note and before every entry name, so entry listings start here.
const LOCK_NOTES_END: &str = "!lock.";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct Cursor {
    key_marker: String,
    version_id_marker: Option<String>,
    last_name: Option<String>,
    candidate: Option<Candidate>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct Candidate {
    name: String,
    version_id: String,
}

impl Cursor {
    async fn emit(
        &mut self,
        client: &Client,
        bucket: &str,
        entries: &mut Vec<JournalEntry>,
    ) -> Result<(), StorageError> {
        let Some(candidate) = self.candidate.take() else {
            return Ok(());
        };
        let bytes = read_entry(client, bucket, &candidate.name, &candidate.version_id).await?;
        self.last_name = Some(candidate.name.clone());
        entries.push(JournalEntry {
            name: candidate.name,
            bytes,
        });
        Ok(())
    }
}

/// A bucket that holds the journal, and how far back every entry in it is sure to be locked.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct JournalBucket {
    pub name: String,
    pub lock: Duration,
}

pub(super) async fn check_lock(
    client: &Client,
    bucket: Option<&str>,
) -> Result<Option<JournalBucket>, StorageError> {
    let Some(bucket) = bucket else {
        tracing::error!("`{JOURNAL_BUCKET_KEY}` is not set; no erasure journal is offered");
        return Ok(None);
    };
    let config = match timeout(
        JOURNAL_TIMEOUT,
        client.get_object_lock_configuration().bucket(bucket).send(),
    )
    .await
    .map_err(|_| {
        tracing::error!(%bucket, "erasure journal Object Lock check timed out");
        anyhow!("erasure journal Object Lock check timed out")
    })? {
        Ok(output) => output.object_lock_configuration,
        Err(error) => {
            tracing::error!(%bucket, error = %DisplayErrorContext(&error), "could not check erasure journal Object Lock");
            if error
                .as_service_error()
                .and_then(|error| error.meta().code())
                == Some(NO_LOCK_CONFIGURATION)
            {
                return Ok(None);
            }
            return Err(client::request_error(error));
        }
    };
    let Some(days) = config.as_ref().and_then(compliance_days) else {
        tracing::error!(%bucket, "erasure journal needs Object Lock in compliance mode with at least 42 days of default retention");
        return Ok(None);
    };
    let lock = proven_lock(client, bucket, days).await?;
    Ok(Some(
        JournalBucket::builder().name(bucket).lock(lock).build(),
    ))
}

/// The default retention of a bucket that can hold the journal: compliance mode, 42 days or more.
fn compliance_days(config: &ObjectLockConfiguration) -> Option<u64> {
    if config.object_lock_enabled() != Some(&ObjectLockEnabled::Enabled) {
        return None;
    }
    let retention = config.rule()?.default_retention()?;
    if retention.mode() != Some(&ObjectLockRetentionMode::Compliance) {
        return None;
    }
    let days = retention.days().filter(|&days| days > 0).or_else(|| {
        retention
            .years()
            .map(|years| years.saturating_mul(YEAR_DAYS))
    })?;
    let days = u64::try_from(days).ok()?;
    (days >= RETENTION_DAYS).then_some(days)
}

/// An entry keeps the lock it was written under, and the bucket's default may have been shorter
/// before. So past 42 days the present lock counts only since a note first recorded it.
async fn proven_lock(client: &Client, bucket: &str, days: u64) -> Result<Duration, StorageError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(anyhow::Error::from)?
        .as_secs();
    let since = if let Some(since) = noted_since(client, bucket, days).await? {
        since
    } else {
        let name = format!("{LOCK_NOTE_PREFIX}{now:011}-{days}");
        timeout(JOURNAL_TIMEOUT, append(client, bucket, &name, Bytes::new()))
            .await
            .map_err(|_| anyhow!("erasure journal lock note write timed out"))??;
        now
    };
    // The replay limit is a day short of this, which leaves it the whole days since the note.
    let seen = now.saturating_sub(since) / DAY_SECONDS + 1;
    let proven = days.min(seen.max(RETENTION_DAYS));
    Ok(Duration::from_secs(proven.saturating_mul(DAY_SECONDS)))
}

/// When a lock of `days` was first noted, with no other lock noted since.
async fn noted_since(
    client: &Client,
    bucket: &str,
    days: u64,
) -> Result<Option<u64>, StorageError> {
    let mut since = None;
    let mut key_marker = None;
    let mut version_id_marker = None;
    loop {
        let request = client
            .list_object_versions()
            .bucket(bucket)
            .prefix(LOCK_NOTE_PREFIX)
            .set_key_marker(key_marker)
            .set_version_id_marker(version_id_marker);
        let page = timeout(JOURNAL_TIMEOUT, request.send())
            .await
            .map_err(|_| anyhow!("erasure journal lock note listing timed out"))?
            .map_err(client::request_error)?;
        for (noted, lock) in page
            .versions()
            .iter()
            .filter_map(|version| lock_note(version.key()?))
        {
            since = (lock == days).then(|| since.unwrap_or(noted));
        }
        if !page.is_truncated().unwrap_or(false) {
            return Ok(since);
        }
        key_marker = page.next_key_marker().map(str::to_owned);
        version_id_marker = page.next_version_id_marker().map(str::to_owned);
        if key_marker.is_none() {
            return Err(anyhow!("truncated journal listing without a marker").into());
        }
    }
}

fn lock_note(name: &str) -> Option<(u64, u64)> {
    let (noted, days) = name.strip_prefix(LOCK_NOTE_PREFIX)?.split_once('-')?;
    Some((noted.parse().ok()?, days.parse().ok()?))
}

pub(super) async fn append(
    client: &Client,
    bucket: &str,
    name: &str,
    entry: Bytes,
) -> Result<(), StorageError> {
    if entry.len() as u64 > JOURNAL_ENTRY_MAX_BYTES {
        return Err(StorageError::TooLarge {
            limit: JOURNAL_ENTRY_MAX_BYTES,
        });
    }
    let mut attempt = 0;
    let mut backoff = JOURNAL_RETRY_BACKOFF;
    loop {
        attempt += 1;
        match client::create(client, bucket, name, entry.clone()).await {
            Ok(()) | Err(StorageError::AlreadyExists(_)) => return Ok(()),
            // S3 requires retrying 409 uploads: https://docs.aws.amazon.com/AmazonS3/latest/API/API_PutObject.html
            Err(StorageError::Conflict(_)) if attempt < JOURNAL_WRITE_ATTEMPTS => {
                sleep(backoff).await;
                backoff *= 2;
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) async fn list(
    client: &Client,
    bucket: &str,
    after: &str,
    cursor: Option<&str>,
) -> Result<JournalPage, StorageError> {
    let after = after.max(LOCK_NOTES_END);
    let mut state = cursor
        .map(serde_json::from_str::<Cursor>)
        .transpose()
        .map_err(|_| anyhow!("invalid journal cursor"))?
        .unwrap_or_else(|| Cursor {
            key_marker: after.to_owned(),
            version_id_marker: None,
            last_name: None,
            candidate: None,
        });
    let request = client
        .list_object_versions()
        .bucket(bucket)
        .max_keys(JOURNAL_PAGE_LIMIT)
        .set_key_marker((!state.key_marker.is_empty()).then(|| state.key_marker.clone()))
        .set_version_id_marker(state.version_id_marker.take());
    let page = timeout(JOURNAL_TIMEOUT, request.send())
        .await
        .map_err(|_| anyhow!("erasure journal listing timed out"))?
        .map_err(client::request_error)?;
    let mut entries = read_versions(client, bucket, after, &mut state, &page).await?;
    let cursor = if page.is_truncated().unwrap_or(false) {
        state.key_marker = page
            .next_key_marker()
            .ok_or_else(|| anyhow!("truncated journal listing without a marker"))?
            .to_owned();
        state.version_id_marker = page.next_version_id_marker().map(str::to_owned);
        Some(serde_json::to_string(&state).map_err(anyhow::Error::from)?)
    } else {
        state.emit(client, bucket, &mut entries).await?;
        None
    };
    Ok(JournalPage { entries, cursor })
}

async fn read_versions(
    client: &Client,
    bucket: &str,
    after: &str,
    state: &mut Cursor,
    page: &ListObjectVersionsOutput,
) -> Result<Vec<JournalEntry>, StorageError> {
    let mut entries = Vec::new();
    for version in page.versions() {
        let name = version
            .key()
            .ok_or_else(|| anyhow!("a journal version has no key"))?;
        if name <= after || state.last_name.as_deref().is_some_and(|last| name <= last) {
            continue;
        }
        if state
            .candidate
            .as_ref()
            .is_some_and(|candidate| candidate.name != name)
        {
            state.emit(client, bucket, &mut entries).await?;
        }
        // S3 lists newest first; only the last version of a key is the protected original.
        state.candidate = Some(Candidate {
            name: name.to_owned(),
            version_id: version
                .version_id()
                .ok_or_else(|| anyhow!("a journal version has no version ID"))?
                .to_owned(),
        });
    }
    Ok(entries)
}

async fn read_entry(
    client: &Client,
    bucket: &str,
    name: &str,
    version_id: &str,
) -> Result<Bytes, StorageError> {
    timeout(JOURNAL_TIMEOUT, async {
        let mut stream = reader::read(
            client,
            bucket,
            reader::ReadRequest {
                location: name,
                range: None,
                max_bytes: JOURNAL_ENTRY_MAX_BYTES,
                version_id: Some(version_id),
            },
        )
        .await?;
        let mut bytes = BytesMut::new();
        while let Some(chunk) = stream.try_next().await? {
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes.freeze())
    })
    .await
    .map_err(|_| anyhow!("erasure journal entry read timed out"))?
}
