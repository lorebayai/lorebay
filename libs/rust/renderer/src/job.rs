use std::time::Duration;

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::config::{OutputSettings, SidecarSettings};
use crate::wire::{deserialize_object, deserialize_objects};
use crate::{Facts, FileKind, HiddenRun, RenditionKind};

// Fixed: it ends before the sidecar's 50-second kill.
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
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) limits: ConvertLimits,
}

/// What the sandbox needs of the sidecar's settings, which it can't read itself.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ConvertLimits {
    pub(crate) page_time: Duration,
    pub(crate) probe_time: Duration,
    pub(crate) tool_poll: Duration,
    /// The threads FFmpeg and LibreOffice run.
    pub(crate) threads: u32,
    /// The most bytes of a PDF LibreOffice writes.
    pub(crate) pdf_size: u64,
    /// The most styles of a flat ODF file: they stay in memory for the whole read, and a source can declare more than
    /// the sandbox holds.
    pub(crate) styles: usize,
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) output: OutputSettings,
}

/// The line a sandbox writes before the pack's `length` bytes.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenditionHead {
    pub(crate) length: u64,
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) facts: Facts,
}

impl ConvertLimits {
    /// The caps a hostile file meets grow with the sandbox's memory: 4 GiB gives 512 MiB of PDF and 1,000,000
    /// styles.
    pub(crate) fn new(settings: &SidecarSettings) -> Self {
        let (sandbox, limits) = (&settings.sandbox, &settings.limits);
        Self::builder()
            .page_time(limits.page_time)
            .probe_time(limits.probe_time)
            .tool_poll(limits.tool_poll)
            .threads(sandbox.cpus)
            // The PDF sits in scratch and in memory at once, which leaves PDFium room to draw it, or lopdf to parse
            // it for places.
            .pdf_size(sandbox.memory / PDF_SHARE)
            .styles(usize::try_from(sandbox.memory / BYTES_PER_STYLE).unwrap_or(usize::MAX))
            .output(settings.output)
            .build()
    }
}

const PDF_SHARE: u64 = 8;
const BYTES_PER_STYLE: u64 = (4 << 30) / 1_000_000;
