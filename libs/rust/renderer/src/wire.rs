use std::fmt::{self, Formatter};
use std::marker::PhantomData;
use std::time::Duration;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// A `Refused` with this code means the renderer is down: the server hands the attempt back uncounted and retries a minute later by default.
pub const RENDER_UNAVAILABLE_CODE: &str = "render.unavailable";
/// The `reason` of `render.unrenderable` for a source over the renderer's limit, which a retry can't change.
pub const REASON_SOURCE_TOO_LARGE: &str = "source_too_large";

pub(crate) const FACTS_TRAILER: &str = "lorebay-facts";
// Fixed: the server's claim of a job and its grant outlast this.
pub(crate) const JOB_TIMEOUT: Duration = Duration::from_secs(50);
#[cfg(feature = "sidecar")]
pub(crate) const JSON: &str = "application/json";
#[cfg(feature = "sidecar")]
pub(crate) const OCTET_STREAM: &str = "application/octet-stream";
pub(crate) const REASON_FAILED: &str = "failed";
pub(crate) const RENDER_BUSY_CODE: &str = "render.busy";
pub(crate) const RENDER_SOURCE_FAILED_CODE: &str = "render.source_failed";
pub(crate) const RENDER_UNRENDERABLE_CODE: &str = "render.unrenderable";
pub(crate) const RENDERS_PATH: &str = "/v1/renders";

/// Uses the record's named JSON members, which Serde's struct decoder also accepts positionally.
pub(crate) struct JsonObject<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for JsonObject<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_object(deserializer).map(Self)
    }
}

pub(crate) fn deserialize_object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_map(ObjectVisitor(PhantomData))
}

pub(crate) fn deserialize_objects<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Vec::<JsonObject<T>>::deserialize(deserializer)
        .map(|objects| objects.into_iter().map(|object| object.0).collect())
}

struct ObjectVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
}
