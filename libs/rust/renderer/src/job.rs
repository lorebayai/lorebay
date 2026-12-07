use std::time::Duration;

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::wire::{deserialize_object, deserialize_objects};
use crate::{Facts, FileKind, HiddenRun, RenditionKind};

pub(crate) const CONVERT_BUDGET: Duration = Duration::from_secs(45);
pub(crate) const EXIT_PASSWORD_PROTECTED: u8 = 3;
pub(crate) const EXIT_TEXT_CHANGED: u8 = 4;
pub(crate) const MAX_EXTENSION_CHARS: usize = 32;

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
    pub(crate) text_sha256: Option<String>,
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

/// The most bytes a job's source can have: 100,000,000 for an extract, else 40,000,000.
pub(crate) const fn source_limit(rendition_kind: RenditionKind) -> u64 {
    match rendition_kind {
        RenditionKind::Extract => EXTRACT_SOURCE_LIMIT,
        _ => SOURCE_LIMIT,
    }
}

// An extract's answer can hold 100,000,000 bytes of text, so its source can be as large.
const EXTRACT_SOURCE_LIMIT: u64 = 100_000_000;
const SOURCE_LIMIT: u64 = 40_000_000;
