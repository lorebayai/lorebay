use anyhow::anyhow;
use aws_sdk_s3::Client;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use bytes::Bytes;

use super::client::{create_error, request_error};
use crate::{Part, StorageError, Upload};

pub(super) async fn abort(
    client: &Client,
    bucket: &str,
    upload: &Upload,
) -> Result<(), StorageError> {
    let aborted = client
        .abort_multipart_upload()
        .bucket(bucket)
        .key(&upload.location)
        .upload_id(&upload.upload_id)
        .send()
        .await;
    match aborted {
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|error| error.is_no_such_upload()) =>
        {
            Ok(())
        }
        Err(error) => Err(request_error(error)),
        Ok(_) => Ok(()),
    }
}

/// Aborts every multipart write open at `location`, page by page.
pub(super) async fn abort_all(
    client: &Client,
    bucket: &str,
    location: &str,
) -> Result<(), StorageError> {
    let mut markers: (Option<String>, Option<String>) = (None, None);
    loop {
        let page = client
            .list_multipart_uploads()
            .bucket(bucket)
            .prefix(location)
            .set_key_marker(markers.0.take())
            .set_upload_id_marker(markers.1.take())
            .send()
            .await
            .map_err(request_error)?;
        let uploads = page
            .uploads()
            .iter()
            .filter(|upload| upload.key() == Some(location))
            .filter_map(|upload| upload.upload_id());
        for upload_id in uploads {
            let upload = Upload {
                location: location.to_owned(),
                upload_id: upload_id.to_owned(),
            };
            abort(client, bucket, &upload).await?;
        }
        if !page.is_truncated().unwrap_or(false) {
            return Ok(());
        }
        markers = (
            page.next_key_marker().map(str::to_owned),
            page.next_upload_id_marker().map(str::to_owned),
        );
    }
}

pub(super) async fn complete(
    client: &Client,
    bucket: &str,
    upload: &Upload,
    parts: Vec<Part>,
) -> Result<(), StorageError> {
    let parts = parts
        .into_iter()
        .map(|part| {
            Ok(CompletedPart::builder()
                .part_number(part_number(part.number)?)
                .e_tag(part.tag)
                .build())
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    client
        .complete_multipart_upload()
        .bucket(bucket)
        .key(&upload.location)
        .upload_id(&upload.upload_id)
        .if_none_match("*")
        .multipart_upload(
            CompletedMultipartUpload::builder()
                .set_parts(Some(parts))
                .build(),
        )
        .send()
        .await
        .map_err(create_error)?;
    Ok(())
}

pub(super) async fn create(
    client: &Client,
    bucket: &str,
    location: &str,
) -> Result<Upload, StorageError> {
    let created = client
        .create_multipart_upload()
        .bucket(bucket)
        .key(location)
        .send()
        .await
        .map_err(request_error)?;
    let upload_id = created
        .upload_id()
        .ok_or_else(|| anyhow!("the multipart write at {location} has no upload ID"))?;
    Ok(Upload {
        location: location.to_owned(),
        upload_id: upload_id.to_owned(),
    })
}

pub(super) async fn put_part(
    client: &Client,
    bucket: &str,
    upload: &Upload,
    number: u32,
    bytes: Bytes,
) -> Result<Part, StorageError> {
    let uploaded = client
        .upload_part()
        .bucket(bucket)
        .key(&upload.location)
        .upload_id(&upload.upload_id)
        .part_number(part_number(number)?)
        .body(ByteStream::from(bytes))
        .send()
        .await
        .map_err(request_error)?;
    let tag = uploaded
        .e_tag()
        .ok_or_else(|| anyhow!("part {number} at {} has no tag", upload.location))?;
    Ok(Part {
        number,
        tag: tag.to_owned(),
    })
}

fn part_number(number: u32) -> Result<i32, StorageError> {
    i32::try_from(number).map_err(|_| anyhow!("part number {number} is out of range").into())
}
