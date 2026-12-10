mod issuer;
mod store;

/// Defines the HTTP identity platform and AccountStore adapter in the calling test module.
#[macro_export]
macro_rules! identity_fixture {
    () => {
        mod identity_fixture {
            $crate::__identity_issuer!();
            $crate::__identity_store!();
        }
    };
}
