use thiserror::Error;

/// Refuses an operation that this server's adapter for the named port doesn't offer.
#[derive(Clone, Debug, Error)]
#[error("this server's {0} doesn't support the operation")]
pub struct Unsupported(pub &'static str);
