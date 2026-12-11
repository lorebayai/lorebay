mod issuer;
mod store;

/// Defines the HTTP identity platform and AccountStore adapter in the calling test module.
///
/// Bind `FakeHostedStore` to `AccountInbound` before returning it from a factory. Keep its
/// `IssuerGuard` alive for the scenario, then call `finish` to stop and join the HTTP server.
#[macro_export]
macro_rules! identity_fixture {
    () => {
        mod identity_fixture {
            pub use issuer::{FakeIssuer, IssuerGuard, TestSigningKey};
            pub use store::FakeHostedStore;

            $crate::__identity_issuer!();
            $crate::__identity_store!();
        }
    };
}
