use std::fmt::{self, Debug, Display, Formatter};

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// Prints `[redacted]` in Debug and Display; serialization preserves the value.
#[derive(Clone, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(transparent)]
pub struct Secret<T> {
    value: T,
}

impl<T> Secret<T> {
    pub fn expose(&self) -> &T {
        &self.value
    }
}

impl<T> From<T> for Secret<T> {
    fn from(value: T) -> Self {
        Self { value }
    }
}

impl<T> Debug for Secret<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(REDACTED)
    }
}

impl<T> Display for Secret<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(REDACTED)
    }
}

const REDACTED: &str = "[redacted]";
