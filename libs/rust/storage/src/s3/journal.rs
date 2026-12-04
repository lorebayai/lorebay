use anyhow::anyhow;
use aws_sdk_s3::Client;
use aws_sdk_s3::types::{ObjectLockEnabled, ObjectLockRetentionMode};
use bytes::{Bytes, BytesMut};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::{client, reader};
use crate::{JOURNAL_ENTRY_MAX_BYTES, JournalEntry, JournalPage, StorageError};

const JOURNAL_PAGE_LIMIT: i32 = 32;
const RETENTION_DAYS: i32 = 42;
const JOURNAL_BUCKET_KEY: &str = "storage.s3.journal_bucket";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct Cursor {
    key_marker: String,
    version_id_marker: Option<String>,
    last_name: Option<String>,
}

pub(super) async fn check_lock(client: &Client, bucket: Option<&str>) -> Option<String> {
    let Some(bucket) = bucket else {
        tracing::error!("`{JOURNAL_BUCKET_KEY}` is not set; no erasure journal is offered");
        return None;
    };
    let config = match client
        .get_object_lock_configuration()
        .bucket(bucket)
        .send()
        .await
    {
        Ok(output) => output.object_lock_configuration,
        Err(error) => {
            tracing::error!(%bucket, %error, "could not check erasure journal Object Lock");
            return None;
        }
    };
    let accepted = config.as_ref().is_some_and(|config| {
        config.object_lock_enabled() == Some(&ObjectLockEnabled::Enabled)
            && config
                .rule()
                .and_then(|rule| rule.default_retention())
                .is_some_and(|retention| {
                    retention.mode() == Some(&ObjectLockRetentionMode::Compliance)
                        && (retention.days().is_some_and(|days| days >= RETENTION_DAYS)
                            || retention.years().is_some_and(|years| years >= 1))
                })
    });
    if !accepted {
        tracing::error!(%bucket, "erasure journal needs Object Lock in compliance mode with at least 42 days of default retention");
    }
    accepted.then(|| bucket.to_owned())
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
    match client::create(client, bucket, name, entry).await {
        Ok(()) | Err(StorageError::AlreadyExists(_) | StorageError::Conflict(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) async fn list(
    client: &Client,
    bucket: &str,
    after: &str,
    cursor: Option<&str>,
) -> Result<JournalPage, StorageError> {
    let cursor = cursor
        .map(serde_json::from_str::<Cursor>)
        .transpose()
        .map_err(|_| anyhow!("invalid journal cursor"))?;
    let mut request = client
        .list_object_versions()
        .bucket(bucket)
        .max_keys(JOURNAL_PAGE_LIMIT);
    let mut last_name = None;
    if let Some(cursor) = cursor {
        request = request
            .key_marker(cursor.key_marker)
            .set_version_id_marker(cursor.version_id_marker);
        last_name = cursor.last_name;
    } else if !after.is_empty() {
        request = request.key_marker(after);
    }
    let page = request.send().await.map_err(client::request_error)?;
    let mut entries = Vec::new();
    for version in page.versions() {
        let name = version
            .key()
            .ok_or_else(|| anyhow!("a journal version has no key"))?;
        if name <= after || last_name.as_deref().is_some_and(|last| name <= last) {
            continue;
        }
        let version_id = version
            .version_id()
            .ok_or_else(|| anyhow!("a journal version has no version ID"))?;
        let bytes = read_entry(client, bucket, name, version_id).await?;
        entries.push(JournalEntry {
            name: name.to_owned(),
            bytes,
        });
        last_name = Some(name.to_owned());
    }
    let cursor = if page.is_truncated().unwrap_or(false) {
        let key_marker = page
            .next_key_marker()
            .ok_or_else(|| anyhow!("truncated journal listing without a marker"))?
            .to_owned();
        Some(
            serde_json::to_string(&Cursor {
                key_marker,
                version_id_marker: page.next_version_id_marker().map(str::to_owned),
                last_name,
            })
            .map_err(anyhow::Error::from)?,
        )
    } else {
        None
    };
    Ok(JournalPage { entries, cursor })
}

async fn read_entry(
    client: &Client,
    bucket: &str,
    name: &str,
    version_id: &str,
) -> Result<Bytes, StorageError> {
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
}
