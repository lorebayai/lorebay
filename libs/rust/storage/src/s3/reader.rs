use std::ops::Range;

use aws_sdk_s3::Client;
use aws_sdk_s3::primitives::ByteStream as Body;
use futures_util::stream::{self, StreamExt};

use super::client::request_error;
use crate::{ByteStream, StorageError};

pub(super) struct ReadRequest<'a> {
    pub(super) location: &'a str,
    pub(super) range: Option<Range<u64>>,
    pub(super) max_bytes: u64,
    pub(super) version_id: Option<&'a str>,
}

pub(super) async fn read(
    client: &Client,
    bucket: &str,
    request: ReadRequest<'_>,
) -> Result<ByteStream<'static>, StorageError> {
    let ReadRequest {
        location,
        range,
        max_bytes,
        version_id,
    } = request;
    if range.as_ref().is_some_and(Range::is_empty) {
        return Ok(stream::empty().boxed());
    }
    let object = client
        .get_object()
        .bucket(bucket)
        .key(location)
        .set_version_id(version_id.map(str::to_owned))
        .set_range(range.map(|range| format!("bytes={}-{}", range.start, range.end - 1)))
        .send()
        .await
        .map_err(|error| {
            if error
                .as_service_error()
                .is_some_and(|error| error.is_no_such_key())
            {
                StorageError::NotFound
            } else {
                request_error(error)
            }
        })?;
    let reported = object
        .content_length()
        .and_then(|length| u64::try_from(length).ok());
    if reported.is_some_and(|length| length > max_bytes) {
        return Err(StorageError::TooLarge { limit: max_bytes });
    }
    Ok(capped(object.body, max_bytes))
}

/// Counts every chunk against `max_bytes`, so a store that misreports the length still stops.
fn capped(body: Body, max_bytes: u64) -> ByteStream<'static> {
    stream::try_unfold((body, 0_u64), move |(mut body, read)| async move {
        let Some(chunk) = body
            .try_next()
            .await
            .map_err(|error| StorageError::Other(error.into()))?
        else {
            return Ok(None);
        };
        let read = read
            .checked_add(chunk.len() as u64)
            .filter(|read| *read <= max_bytes)
            .ok_or(StorageError::TooLarge { limit: max_bytes })?;
        Ok(Some((chunk, (body, read))))
    })
    .boxed()
}
