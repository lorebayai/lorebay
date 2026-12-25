use std::time::Duration;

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
use crate::{JOURNAL_ENTRY_MAX_BYTES, JournalEntry, JournalPage, StorageError};

const JOURNAL_PAGE_LIMIT: i32 = 32;
const JOURNAL_WRITE_ATTEMPTS: u32 = 3;
const JOURNAL_RETRY_BACKOFF: Duration = Duration::from_millis(100);
const RETENTION_DAYS: u64 = 42;
// S3 counts a year of default retention as 365 days.
const YEAR_DAYS: i32 = 365;
const JOURNAL_BUCKET_KEY: &str = "storage.s3.journal_bucket";
const NO_LOCK_CONFIGURATION: &str = "ObjectLockConfigurationNotFoundError";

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
        journal: &Journal<'_>,
        entries: &mut Vec<JournalEntry>,
    ) -> Result<(), StorageError> {
        let Some(candidate) = self.candidate.take() else {
            return Ok(());
        };
        let bytes = read_entry(journal, &candidate.name, &candidate.version_id).await?;
        self.last_name = Some(candidate.name.clone());
        entries.push(JournalEntry {
            name: candidate.name,
            bytes,
        });
        Ok(())
    }
}

/// The journal bucket one call reads, and how long each request may take.
pub(super) struct Journal<'a> {
    pub(super) client: &'a Client,
    pub(super) bucket: &'a str,
    pub(super) timeout: Duration,
}

/// A bucket that holds the journal, and how long it keeps each entry locked.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct JournalBucket {
    pub name: String,
    pub lock: Duration,
}

pub(super) async fn check_lock(
    client: &Client,
    bucket: Option<&str>,
    limit: Duration,
) -> Result<Option<JournalBucket>, StorageError> {
    let Some(bucket) = bucket else {
        tracing::error!("`{JOURNAL_BUCKET_KEY}` is not set; no erasure journal is offered");
        return Ok(None);
    };
    let config = match timeout(
        limit,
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
    let lock = config.as_ref().and_then(compliance_lock);
    if lock.is_none() {
        tracing::error!(%bucket, "erasure journal needs Object Lock in compliance mode with at least 42 days of default retention");
    }
    Ok(lock.map(|lock| JournalBucket::builder().name(bucket).lock(lock).build()))
}

/// The default retention of a bucket that can hold the journal: compliance mode, 42 days or more.
fn compliance_lock(config: &ObjectLockConfiguration) -> Option<Duration> {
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
    (days >= RETENTION_DAYS).then(|| Duration::from_secs(days.saturating_mul(86_400)))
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
    journal: &Journal<'_>,
    after: &str,
    cursor: Option<&str>,
) -> Result<JournalPage, StorageError> {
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
    let request = journal
        .client
        .list_object_versions()
        .bucket(journal.bucket)
        .max_keys(JOURNAL_PAGE_LIMIT)
        .set_key_marker((!state.key_marker.is_empty()).then(|| state.key_marker.clone()))
        .set_version_id_marker(state.version_id_marker.take());
    let page = timeout(journal.timeout, request.send())
        .await
        .map_err(|_| anyhow!("erasure journal listing timed out"))?
        .map_err(client::request_error)?;
    let mut entries = read_versions(journal, after, &mut state, &page).await?;
    let cursor = if page.is_truncated().unwrap_or(false) {
        state.key_marker = page
            .next_key_marker()
            .ok_or_else(|| anyhow!("truncated journal listing without a marker"))?
            .to_owned();
        state.version_id_marker = page.next_version_id_marker().map(str::to_owned);
        Some(serde_json::to_string(&state).map_err(anyhow::Error::from)?)
    } else {
        state.emit(journal, &mut entries).await?;
        None
    };
    Ok(JournalPage { entries, cursor })
}

async fn read_versions(
    journal: &Journal<'_>,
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
            state.emit(journal, &mut entries).await?;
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
    journal: &Journal<'_>,
    name: &str,
    version_id: &str,
) -> Result<Bytes, StorageError> {
    timeout(journal.timeout, async {
        let mut stream = reader::read(
            journal.client,
            journal.bucket,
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
