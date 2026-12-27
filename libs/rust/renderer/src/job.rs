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
    /// Remaining request time left when the sandbox starts, bounding optional work against the sidecar's deadline.
    #[builder(default = None)]
    #[serde(default)]
    pub(crate) time_left: Option<Duration>,
}

/// What the sandbox needs of the sidecar's settings, which it can't read itself.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ConvertLimits {
    pub(crate) page_time: Duration,
    pub(crate) probe_time: Duration,
    pub(crate) tool_poll: Duration,
    #[builder(default = Duration::from_secs(2))]
    #[serde(default = "default_optional_text_margin")]
    pub(crate) optional_text_margin: Duration,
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
            .optional_text_margin(limits.optional_text_margin)
            .threads(sandbox.cpus)
            // The PDF sits in scratch and in memory at once, which leaves PDFium room to draw it, or lopdf to parse
            // it for places.
            .pdf_size(sandbox.memory / PDF_SHARE)
            .styles(
                usize::try_from(sandbox.memory.saturating_mul(SHARE_STYLES) / SHARE_MEMORY)
                    .unwrap_or(usize::MAX),
            )
            .output(settings.output)
            .build()
    }
}

const PDF_SHARE: u64 = 8;
// Scaled as a ratio: a whole number of bytes per style would round the share up.
const SHARE_MEMORY: u64 = 4 << 30;
const SHARE_STYLES: u64 = 1_000_000;

fn default_optional_text_margin() -> Duration {
    Duration::from_secs(2)
}

#[cfg(test)]
mod tests {
    use lorebay_config::Checks;

    use super::*;
    use crate::SidecarConfig;

    #[test]
    fn new_caps_grow_with_sandbox_memory() {
        let mut checks = Checks::new(Vec::new());
        let mut settings = SidecarConfig::default().check(&mut checks.root());
        let cases = [
            (4 << 30, 512 << 20, 1_000_000),
            (1 << 30, 128 << 20, 250_000),
        ];
        for (memory, pdf_size, styles) in cases {
            settings.sandbox.memory = memory;
            let limits = ConvertLimits::new(&settings);
            assert_eq!(
                (limits.pdf_size, limits.styles),
                (pdf_size, styles),
                "{memory} bytes of memory"
            );
        }
    }
}
