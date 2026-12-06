use std::time::Duration;

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::wire::{deserialize_object, deserialize_objects};
use crate::{Facts, FileKind, HiddenRun, RenditionKind};

pub(crate) const CONVERT_BUDGET: Duration = Duration::from_secs(45);
pub(crate) const EXIT_PASSWORD_PROTECTED: u8 = 3;
pub(crate) const MAX_EXTENSION_CHARS: usize = 32;
pub(crate) const MAX_RENDITION_SOURCE_SIZE: u64 = 40_000_000;

/// The line a sandbox reads before the source's `size` bytes.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SandboxJob {
    pub(crate) file_kind: FileKind,
    pub(crate) rendition_kind: RenditionKind,
    pub(crate) size: u64,
    pub(crate) bound: u64,
    #[serde(deserialize_with = "deserialize_objects")]
    pub(crate) hidden_runs: Vec<HiddenRun>,
    pub(crate) extension: Option<String>,
}

/// The line a sandbox writes before the pack's `length` bytes.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenditionHead {
    pub(crate) length: u64,
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) facts: Facts,
}
