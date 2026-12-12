mod issuer;
mod provider;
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
            $crate::__identity_provider!();
        }
    };
}

/// Defines only the hosted AccountStore adapter for a host with an external provider.
/// Bind its `FakeHostedStore` to `AccountInbound` before creating accounts.
#[macro_export]
macro_rules! hosted_account_store {
    () => {
        mod hosted_account_store {
            pub use store::FakeHostedStore;
            $crate::__identity_store!();
        }
    };
}
