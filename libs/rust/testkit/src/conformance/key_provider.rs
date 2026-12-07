/// Expands to `mod key_provider_conformance`, the scenarios every key provider passes.
/// `$make` is an `async fn() -> anyhow::Result<(Arc<dyn KeyProvider>, _)>`; the second
/// value keeps the provider's backend for the scenario.
#[macro_export]
macro_rules! conformance_key_provider {
    ($make:ident) => {
        mod key_provider_conformance {
            use ::anyhow::{Context as _, Result, bail};
            use ::lorebay_storage::{
                KeyMaterial, KeyProviderError, TOKEN_SIGNING_CONTEXT, WrappedKey,
            };
            use ::uuid::Uuid;

            use super::$make;

            const CONTEXT: &str = "tenant:a";
            const KEY_BYTES: usize = 32;

            #[::tokio::test]
            async fn unwrap_opens_key_under_its_context() -> Result<()> {
                let (provider, _backend) = $make().await?;

                let first = provider.generate(CONTEXT).await?;
                let second = provider.generate(CONTEXT).await?;
                let signing = KeyMaterial::new(vec![42; 137]);
                let wrapped = provider.wrap(TOKEN_SIGNING_CONTEXT, &signing).await?;

                assert_eq!(
                    first.key.expose().len(),
                    KEY_BYTES,
                    "a generated key has 256 bits"
                );
                assert_ne!(
                    first.key.expose(),
                    second.key.expose(),
                    "each generated key is random"
                );
                assert_eq!(
                    provider.unwrap(CONTEXT, &first.wrapped).await?.expose(),
                    first.key.expose(),
                    "a wrapped key opens under the context it was bound to"
                );
                assert_eq!(
                    provider
                        .unwrap(TOKEN_SIGNING_CONTEXT, &wrapped)
                        .await?
                        .expose(),
                    signing.expose(),
                    "a key of any length, such as a signing key, wraps and opens"
                );
                Ok(())
            }

            #[::tokio::test]
            async fn unwrap_refuses_key_under_another_context_or_master() -> Result<()> {
                let (provider, _backend) = $make().await?;
                let generated = provider.generate(CONTEXT).await?;

                for context in ["tenant:b", TOKEN_SIGNING_CONTEXT] {
                    let refused = provider.unwrap(context, &generated.wrapped).await;
                    assert!(
                        matches!(refused, Err(KeyProviderError::InvalidKey)),
                        "a key bound to one context never opens under another: {refused:?}"
                    );
                }
                let mut corrupt = generated.wrapped.clone();
                let last = corrupt
                    .bytes
                    .last_mut()
                    .context("a wrapped key holds ciphertext")?;
                *last ^= 1;
                let refused = provider.unwrap(CONTEXT, &corrupt).await;
                assert!(
                    matches!(refused, Err(KeyProviderError::InvalidKey)),
                    "a changed wrapped key never opens: {refused:?}"
                );
                let master = Uuid::now_v7();
                let moved = WrappedKey::builder()
                    .master_key_id(master)
                    .bytes(generated.wrapped.bytes.clone())
                    .build();
                let refused = provider.unwrap(CONTEXT, &moved).await;
                let Err(KeyProviderError::UnknownMaster(named)) = &refused else {
                    bail!("a key opens only under the master that wrapped it: {refused:?}");
                };
                assert_eq!(*named, master, "a refusal names the unknown master");
                Ok(())
            }
        }
    };
}
