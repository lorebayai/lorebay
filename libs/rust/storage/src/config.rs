use typed_builder::TypedBuilder;

use crate::S3Config;

/// The server config's `storage` section.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Config {
    /// The `storage.s3.*` keys.
    pub s3: S3Config,
}
