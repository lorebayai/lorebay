use std::fmt::{self, Debug, Formatter};
use std::future::ready;
use std::sync::Arc;

use axum::body::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use lorebay_storage::{
    BlobStore, ByteStream, Location, Scope, ScopeChain, ScopeKeys, ScopeKind, StorageError, open,
    seal, sealed_len, write,
};
use uuid::Uuid;

/// A tenant's sealed Host files. The Host authorizes access and owns the file metadata.
#[derive(Clone)]
pub struct HostFiles {
    blobs: Arc<dyn BlobStore>,
    keys: ScopeKeys,
    tenant_id: Uuid,
}

impl Debug for HostFiles {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HostFiles")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl HostFiles {
    pub(crate) fn new(blobs: Arc<dyn BlobStore>, keys: ScopeKeys, tenant_id: Uuid) -> Self {
        Self {
            blobs,
            keys,
            tenant_id,
        }
    }

    /// The required storage path prefix, including its trailing slash.
    pub fn prefix(&self) -> String {
        format!("ext/tenants/{}/", self.tenant_id)
    }

    /// Seals bytes at a path under the tenant's prefix. An occupied path refuses the write.
    pub async fn write(&self, path: &str, bytes: Bytes) -> Result<(), StorageError> {
        let location = self.location(path)?;
        let key = self.keys.for_write(&self.chain()?).await?;
        let sealed = seal(&key, &location, stream::once(ready(Ok(bytes))).boxed());
        write(Arc::clone(&self.blobs), location.as_str(), sealed).await?;
        Ok(())
    }

    /// Reads authenticated bytes up to the plaintext limit. An erased tenant cannot read files.
    pub async fn read(&self, path: &str, max_bytes: u64) -> Result<Bytes, StorageError> {
        let location = self.location(path)?;
        let key = self.keys.for_read(&self.chain()?).await?;
        let sealed = self.read_sealed(&location, max_bytes).await?;
        let len = sealed.len() as u64;
        collect(open(
            &key,
            &location,
            len,
            stream::once(ready(Ok(sealed))).boxed(),
        ))
        .await
    }

    /// Deletes a file if present, including after tenant erasure.
    pub async fn delete(&self, path: &str) -> Result<(), StorageError> {
        let location = self.location(path)?;
        self.blobs.delete(location.as_str()).await
    }

    fn location(&self, path: &str) -> Result<Location, StorageError> {
        if !path.starts_with(&self.prefix()) {
            return Err(StorageError::InvalidLocation(path.to_owned()));
        }
        Location::ext(path)
    }

    fn chain(&self) -> Result<ScopeChain, StorageError> {
        ScopeChain::new(vec![Scope {
            kind: ScopeKind::Tenant,
            id: self.tenant_id,
        }])
    }

    async fn read_sealed(
        &self,
        location: &Location,
        max_bytes: u64,
    ) -> Result<Bytes, StorageError> {
        async {
            let bytes = self
                .blobs
                .read(location.as_str(), None, sealed_len(max_bytes))
                .await?;
            collect(bytes).await
        }
        .await
        .map_err(|error| match error {
            StorageError::TooLarge { .. } => StorageError::TooLarge { limit: max_bytes },
            error => error,
        })
    }
}

async fn collect(stream: ByteStream<'_>) -> Result<Bytes, StorageError> {
    let bytes = stream
        .try_fold(Vec::new(), |mut bytes, chunk| {
            bytes.extend_from_slice(&chunk);
            ready(Ok(bytes))
        })
        .await?;
    Ok(Bytes::from(bytes))
}
