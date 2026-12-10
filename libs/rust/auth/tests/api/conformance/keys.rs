use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use lorebay_storage::{
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    TOKEN_SIGNING_CONTEXT, WrappedKey,
};
use typed_builder::TypedBuilder;

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct CapturingKeys {
    inner: Arc<dyn KeyProvider>,
    #[builder(default = Arc::default())]
    pub material: Arc<Mutex<Option<KeyMaterial>>>,
}

impl Debug for CapturingKeys {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("CapturingKeys")
    }
}

impl KeyProvider for CapturingKeys {
    fn capabilities(&self) -> KeyProviderCapabilities {
        self.inner.capabilities()
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        self.inner.generate(context)
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        self.inner.unwrap(context, wrapped)
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        material: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        Box::pin(async move {
            let wrapped = self.inner.wrap(context, material).await?;
            if context == TOKEN_SIGNING_CONTEXT {
                *self.material.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(material.clone());
            }
            Ok(wrapped)
        })
    }
}
