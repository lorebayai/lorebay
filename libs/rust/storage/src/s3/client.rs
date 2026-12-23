use std::error::Error;
use std::time::SystemTime;

use anyhow::anyhow;
use aws_config::BehaviorVersion;
use aws_sdk_s3::Client;
use aws_sdk_s3::config::http::HttpResponse;
use aws_sdk_s3::config::{Builder, Credentials, Region};
use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::primitives::ByteStream;
use bytes::Bytes;
use http::StatusCode;

use crate::{BlobObject, BlobPage, LIST_PAGE_LIMIT, S3Config, StorageError};

const ACCESS_KEY_ID_KEY: &str = "storage.s3.access_key_id";
const CREDENTIALS_SOURCE: &str = "storage.s3";
const SECRET_ACCESS_KEY_KEY: &str = "storage.s3.secret_access_key";

pub(super) async fn connect(config: &S3Config) -> Client {
    let mut loader = aws_config::defaults(BehaviorVersion::latest());
    if let Some(region) = &config.region {
        loader = loader.region(Region::new(region.clone()));
    }
    if let Some(credentials) = static_credentials(config) {
        loader = loader.credentials_provider(credentials);
    }
    if let Some(endpoint) = &config.endpoint {
        loader = loader.endpoint_url(endpoint);
    }
    let shared = loader.load().await;
    let path_style = config.endpoint.is_some()
        || [&config.bucket, &config.journal_bucket]
            .into_iter()
            .flatten()
            .any(|bucket| bucket.contains('.'));
    let s3 = Builder::from(&shared).force_path_style(path_style).build();
    Client::from_conf(s3)
}

/// The half of a static key left unset while the other half is set.
pub(super) fn unset_key_half(config: &S3Config) -> Option<&'static str> {
    match (&config.access_key_id, &config.secret_access_key) {
        (Some(_), None) => Some(SECRET_ACCESS_KEY_KEY),
        (None, Some(_)) => Some(ACCESS_KEY_ID_KEY),
        _ => None,
    }
}

pub(super) async fn create(
    client: &Client,
    bucket: &str,
    location: &str,
    bytes: Bytes,
) -> Result<(), StorageError> {
    client
        .put_object()
        .bucket(bucket)
        .key(location)
        .if_none_match("*")
        .body(ByteStream::from(bytes))
        .send()
        .await
        .map_err(create_error)?;
    Ok(())
}

pub(super) async fn delete(
    client: &Client,
    bucket: &str,
    location: &str,
) -> Result<(), StorageError> {
    client
        .delete_object()
        .bucket(bucket)
        .key(location)
        .send()
        .await
        .map_err(request_error)?;
    Ok(())
}

pub(super) async fn list(
    client: &Client,
    bucket: &str,
    prefix: &str,
    cursor: Option<&str>,
) -> Result<BlobPage, StorageError> {
    let page = client
        .list_objects_v2()
        .bucket(bucket)
        .prefix(prefix)
        .max_keys(LIST_PAGE_LIMIT)
        .set_continuation_token(cursor.map(str::to_owned))
        .send()
        .await
        .map_err(request_error)?;
    let objects = page
        .contents()
        .iter()
        .map(|object| {
            let location = object
                .key()
                .ok_or_else(|| anyhow!("a listed object has no key"))?;
            let modified_at = object
                .last_modified()
                .ok_or_else(|| anyhow!("listed object {location} has no modification time"))?;
            Ok(BlobObject {
                location: location.to_owned(),
                modified_at: SystemTime::try_from(*modified_at).map_err(anyhow::Error::new)?,
            })
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    let cursor = page
        .is_truncated()
        .unwrap_or(false)
        .then(|| page.next_continuation_token().map(str::to_owned))
        .flatten();
    Ok(BlobPage { objects, cursor })
}

/// Maps a refused conditional write: 412 to `AlreadyExists` and 409 to `Conflict`.
pub(super) fn create_error<E>(error: SdkError<E, HttpResponse>) -> StorageError
where
    E: Error + Send + Sync + 'static,
{
    match error
        .raw_response()
        .map(|response| response.status().as_u16())
    {
        Some(status) if status == StatusCode::PRECONDITION_FAILED.as_u16() => {
            StorageError::AlreadyExists(Box::new(error))
        }
        Some(status) if status == StatusCode::CONFLICT.as_u16() => {
            StorageError::Conflict(Box::new(error))
        }
        _ => request_error(error),
    }
}

pub(super) fn request_error<E>(error: SdkError<E, HttpResponse>) -> StorageError
where
    E: Error + Send + Sync + 'static,
{
    StorageError::Other(anyhow::Error::new(error))
}

fn static_credentials(config: &S3Config) -> Option<Credentials> {
    let id = config.access_key_id.as_ref()?;
    let secret = config.secret_access_key.as_ref()?;
    Some(Credentials::new(
        id.expose(),
        secret.expose(),
        None,
        None,
        CREDENTIALS_SOURCE,
    ))
}
