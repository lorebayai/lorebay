use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DURATION_RANGE, DurationText, Group, SizeText, format_size};
use lorebay_renderer::RenditionKind;
use lorebay_storage::FRAME_LEN;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::Settings;

/// The `files` keys Core reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct FilesConfig {
    pub trim: TrimConfig,
    /// The largest file taken, `1MB` to `5GB`; `100MB` by default.
    pub largest_file: Option<SizeText>,
    /// The largest file that shows a preview, `1MB` to `1GB` and at most `largest_file`;
    /// the smaller of `40MB` and that by default.
    pub largest_preview: Option<SizeText>,
    /// How long a finished export can be downloaded, `1h` to `90d`; `7d` by default.
    pub export_ready_for: Option<DurationText>,
    /// The largest file sent inside one call, `64KiB` to `8MiB`, at most `part_size` and
    /// `largest_file`; the smallest of `1MiB` and both by default.
    pub inline_upload: Option<SizeText>,
    /// The largest part of an upload, `5MiB` to `64MiB` in whole 64 KiB frames; `8MiB` by default.
    pub part_size: Option<SizeText>,
    /// How long an upload address takes bytes, `1m` to `24h`; `1h` by default.
    pub unfinished_upload: Option<DurationText>,
    /// How long text read from a file waits for its write, `1m` to `24h`; `30m` by default.
    pub prepared_text: Option<DurationText>,
    /// The most text of a file an agent reads, `64KB` to `16MB`; `1MB` by default.
    pub scanned_text: Option<SizeText>,
    /// The largest version compared as text, `64KB` to `16MB`; `1MB` by default.
    pub largest_comparison: Option<SizeText>,
    /// How often committed file text is added to search, `1s` to `1h`; `5s` by default.
    pub text_index_every: Option<DurationText>,
    pub scanned_pdf: ScannedPdfConfig,
    /// How long one preview may take, `10s` to `50s`; `50s` by default.
    pub preview_time: Option<DurationText>,
    /// The memory of the process that draws an image, `64MB` to `4GB`; `512MB` by default.
    pub preview_memory: Option<SizeText>,
    pub preview_work: PreviewWorkConfig,
    /// How long one export may take to build, `1h` to `14d`; `2d` by default.
    pub export_time_limit: Option<DurationText>,
    /// The most people one file link can name, 1 to 500; 50 by default.
    pub link_people: Option<i64>,
}

/// The `files.advanced.scanned_pdf` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ScannedPdfConfig {
    /// The most a PDF's text and unpacked streams can each take, `1MiB` to `100MiB`; `16MiB` by default.
    pub size: Option<SizeText>,
    /// The most pages of a PDF read for text, 1 to 10,000; 1,024 by default.
    pub pages: Option<i64>,
}

/// The `files.advanced.preview_work` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct PreviewWorkConfig {
    /// The longest line of code that is highlighted, `256B` to `64KiB`; `4KiB` by default.
    pub highlight_line: Option<SizeText>,
    /// The most highlighted pieces of one file, 1,000 to 1,000,000; 100,000 by default.
    pub highlight_pieces: Option<i64>,
    /// How long highlighting may take, below `preview_time`; two fifths of it by default.
    pub highlight_time: Option<DurationText>,
    /// The most cells of a table preview, 1,000 to 1,000,000; 100,000 by default.
    pub table_cells: Option<i64>,
    /// How deep a Markdown preview nests blocks, 4 to 56; 32 by default.
    pub markdown_depth: Option<i64>,
    /// The longest side of an image preview in pixels, 512 to 8,192; 4,096 by default.
    pub image_side: Option<i64>,
    /// The shortest long side a drawing is rendered at, 256 to 8,192 pixels; 1,600 by default.
    pub drawing_side: Option<i64>,
    /// The stack of the process that draws an image, `2MiB` to `32MiB`; `8MiB` by default.
    pub stack: Option<SizeText>,
    /// How long a stopped attempt's stored bytes wait for removal, `10m` to `24h`; `1h` by default.
    pub leftovers: Option<DurationText>,
    /// The most bytes of a text or image preview, `10MB` to `100MB`; `100MB` by default.
    /// Other renditions take the same share of their own bound.
    pub largest_output: Option<SizeText>,
}

/// The limits on files, previews and exports, checked.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct FileSettings {
    pub trim: TrimSettings,
    pub largest_file: u64,
    pub largest_preview: u64,
    pub export_ready_for: Duration,
    pub export_time_limit: Duration,
    pub inline_upload: u64,
    pub part_size: u64,
    pub unfinished_upload: Duration,
    pub prepared_text: Duration,
    pub scanned_text: usize,
    pub largest_comparison: u64,
    pub text_index_every: Duration,
    pub scanned_pdf_size: usize,
    pub scanned_pdf_pages: usize,
    pub preview_time: Duration,
    pub preview_memory: u64,
    pub preview_work: PreviewWork,
    pub link_people: usize,
}

/// The work one preview may do, checked.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct PreviewWork {
    pub highlight_line: usize,
    pub highlight_pieces: usize,
    pub highlight_time: Duration,
    pub table_cells: u64,
    pub markdown_depth: usize,
    pub image_side: u32,
    pub drawing_side: u32,
    pub stack: u64,
    pub leftovers: Duration,
    pub largest_output: u64,
}

/// Bounds on a trim's counted versions, work and lifetime.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TrimConfig {
    /// Versions a plan counts, 1 to 100,000; 100,000 by default.
    pub candidates: Option<i64>,
    /// Candidates read together, 1 to 1,000; 1,000 by default.
    pub page: Option<i64>,
    /// Counted versions checked per step, 1 to 200; 200 by default.
    pub batch: Option<i64>,
    /// How long a count can start a run, `1s` to `1d`; `15m` by default.
    pub plan_lasts: Option<DurationText>,
    /// Time reserved between steps, `1s` to `5m`; `20s` by default.
    /// Claims also include the write budgets for every batch-reduction attempt.
    pub claim_lasts: Option<DurationText>,
    /// How long a finished run can be read, `1s` to `3650d`; `30d` by default.
    pub record_kept: Option<DurationText>,
}

/// Checked trim bounds; lowering a count leaves existing plans whole.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct TrimSettings {
    pub candidates: usize,
    pub page: u64,
    pub batch: u64,
    pub plan_lasts: Duration,
    pub claim_lasts: Duration,
    pub record_kept: Duration,
}

impl FilesConfig {
    /// Checks them through the `files` group and sets Core's numbers.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let files = &mut settings.files;
        let largest_file = group.size(
            "largest_file",
            self.largest_file.as_ref(),
            files.largest_file,
            LARGEST_FILE_RANGE,
        );
        files.largest_file = largest_file.value;
        let largest_preview = group.size(
            "largest_preview",
            self.largest_preview.as_ref(),
            files.largest_preview.min(largest_file.value),
            LARGEST_PREVIEW_RANGE,
        );
        group.at_most(&largest_preview, &largest_file);
        files.largest_preview = largest_preview.value;
        files.export_ready_for = group
            .duration(
                "export_ready_for",
                self.export_ready_for.as_ref(),
                files.export_ready_for,
                EXPORT_READY_FOR_RANGE,
            )
            .value;
        let mut advanced = group.group("advanced");
        let part_size = advanced.size(
            "part_size",
            self.part_size.as_ref(),
            files.part_size,
            PART_SIZE_RANGE,
        );
        if !part_size.value.is_multiple_of(FRAME_LEN as u64) {
            let frame = format_size(FRAME_LEN as u64);
            advanced.refuse_number(&part_size, format!("a whole number of {frame} frames"), &[]);
        }
        files.part_size = part_size.value;
        let inline = advanced.size(
            "inline_upload",
            self.inline_upload.as_ref(),
            files
                .inline_upload
                .min(part_size.value)
                .min(largest_file.value),
            INLINE_UPLOAD_RANGE,
        );
        advanced.at_most(&inline, &part_size);
        advanced.at_most(&inline, &largest_file);
        files.inline_upload = inline.value;
        files.largest_comparison = advanced
            .size(
                "largest_comparison",
                self.largest_comparison.as_ref(),
                files.largest_comparison,
                SCANNED_TEXT_RANGE,
            )
            .value;
        self.trim
            .check(&mut advanced.group("trim"), &mut files.trim);
        self.check_reading(&mut advanced, files);
        self.check_previews(&mut advanced, files);
    }

    fn check_reading(&self, advanced: &mut Group<'_>, files: &mut FileSettings) {
        for (key, written, value, allowed) in [
            (
                "unfinished_upload",
                &self.unfinished_upload,
                &mut files.unfinished_upload,
                UPLOAD_LIFETIME_RANGE,
            ),
            (
                "text_index_every",
                &self.text_index_every,
                &mut files.text_index_every,
                TEXT_INDEX_RANGE,
            ),
            (
                "prepared_text",
                &self.prepared_text,
                &mut files.prepared_text,
                UPLOAD_LIFETIME_RANGE,
            ),
            (
                "export_time_limit",
                &self.export_time_limit,
                &mut files.export_time_limit,
                EXPORT_TIME_LIMIT_RANGE,
            ),
        ] {
            *value = advanced
                .duration(key, written.as_ref(), *value, allowed)
                .value;
        }
        let scanned = advanced.size(
            "scanned_text",
            self.scanned_text.as_ref(),
            files.scanned_text as u64,
            SCANNED_TEXT_RANGE,
        );
        files.scanned_text = as_length(scanned.value);
        files.link_people = advanced
            .count(
                "link_people",
                self.link_people,
                files.link_people,
                LINK_PEOPLE_RANGE,
            )
            .value;
        self.check_scanned_pdf(advanced, files);
    }

    fn check_scanned_pdf(&self, advanced: &mut Group<'_>, files: &mut FileSettings) {
        let mut pdf = advanced.group("scanned_pdf");
        let size = pdf.size(
            "size",
            self.scanned_pdf.size.as_ref(),
            files.scanned_pdf_size as u64,
            SCANNED_PDF_SIZE_RANGE,
        );
        files.scanned_pdf_size = as_length(size.value);
        files.scanned_pdf_pages = pdf
            .count(
                "pages",
                self.scanned_pdf.pages,
                files.scanned_pdf_pages,
                SCANNED_PDF_PAGES_RANGE,
            )
            .value;
    }

    fn check_previews(&self, advanced: &mut Group<'_>, files: &mut FileSettings) {
        let time = advanced.duration(
            "preview_time",
            self.preview_time.as_ref(),
            files.preview_time,
            PREVIEW_TIME_RANGE,
        );
        files.preview_time = time.value;
        files.preview_memory = advanced
            .size(
                "preview_memory",
                self.preview_memory.as_ref(),
                files.preview_memory,
                PREVIEW_MEMORY_RANGE,
            )
            .value;
        let mut group = advanced.group("preview_work");
        let highlight = group.duration(
            "highlight_time",
            self.preview_work.highlight_time.as_ref(),
            time.value * 2 / 5,
            DURATION_RANGE,
        );
        group.less_than(&highlight, &time);
        files.preview_work.highlight_time = highlight.value;
        self.preview_work.check(&mut group, &mut files.preview_work);
    }
}

impl PreviewWorkConfig {
    /// Checks every key but `highlight_time`, which follows `preview_time`.
    fn check(&self, group: &mut Group<'_>, work: &mut PreviewWork) {
        for (key, written, value, allowed) in [
            (
                "highlight_pieces",
                self.highlight_pieces,
                &mut work.highlight_pieces,
                HIGHLIGHT_PIECES_RANGE,
            ),
            (
                "markdown_depth",
                self.markdown_depth,
                &mut work.markdown_depth,
                MARKDOWN_DEPTH_RANGE,
            ),
        ] {
            *value = group.count(key, written, *value, allowed).value;
        }
        for (key, written, value, allowed) in [
            (
                "image_side",
                self.image_side,
                &mut work.image_side,
                IMAGE_SIDE_RANGE,
            ),
            (
                "drawing_side",
                self.drawing_side,
                &mut work.drawing_side,
                DRAWING_SIDE_RANGE,
            ),
        ] {
            *value = group.count(key, written, *value, allowed).value;
        }
        work.table_cells = group
            .count(
                "table_cells",
                self.table_cells,
                work.table_cells,
                TABLE_CELLS_RANGE,
            )
            .value;
        self.check_sizes(group, work);
    }

    fn check_sizes(&self, group: &mut Group<'_>, work: &mut PreviewWork) {
        let line = group.size(
            "highlight_line",
            self.highlight_line.as_ref(),
            work.highlight_line as u64,
            HIGHLIGHT_LINE_RANGE,
        );
        work.highlight_line = as_length(line.value);
        for (key, written, value, allowed) in [
            ("stack", &self.stack, &mut work.stack, STACK_RANGE),
            (
                "largest_output",
                &self.largest_output,
                &mut work.largest_output,
                LARGEST_OUTPUT_RANGE,
            ),
        ] {
            *value = group.size(key, written.as_ref(), *value, allowed).value;
        }
        work.leftovers = group
            .duration(
                "leftovers",
                self.leftovers.as_ref(),
                work.leftovers,
                LEFTOVERS_RANGE,
            )
            .value;
    }
}

impl PreviewWork {
    /// A rendition's most bytes: the share of its own bound that `largest_output` is of its range.
    pub(crate) fn rendition_bound(&self, kind: RenditionKind) -> u64 {
        kind.bound_limit() * self.largest_output / LARGEST_OUTPUT_RANGE.end()
    }
}

impl Default for FileSettings {
    fn default() -> Self {
        Self {
            largest_file: 100_000_000,
            largest_preview: 40_000_000,
            export_ready_for: Duration::from_secs(7 * DAY),
            export_time_limit: Duration::from_secs(2 * DAY),
            trim: TrimSettings::default(),
            inline_upload: 1 << 20,
            part_size: 8 << 20,
            // The address sends bytes without a token, so it lasts a short time.
            unfinished_upload: Duration::from_secs(HOUR),
            prepared_text: Duration::from_secs(30 * 60),
            scanned_text: 1_000_000,
            largest_comparison: 1_000_000,
            text_index_every: Duration::from_secs(5),
            scanned_pdf_size: 16 << 20,
            scanned_pdf_pages: 1_024,
            preview_time: Duration::from_secs(50),
            preview_memory: 512_000_000,
            preview_work: PreviewWork::default(),
            link_people: 50,
        }
    }
}

impl Default for PreviewWork {
    fn default() -> Self {
        Self {
            highlight_line: 4 << 10,
            highlight_pieces: 100_000,
            highlight_time: Duration::from_secs(20),
            table_cells: 100_000,
            markdown_depth: 32,
            image_side: 4_096,
            drawing_side: 1_600,
            stack: 8 << 20,
            leftovers: Duration::from_secs(HOUR),
            largest_output: 100_000_000,
        }
    }
}

fn as_length(bytes: u64) -> usize {
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;
const LARGEST_FILE_RANGE: RangeInclusive<u64> = 1_000_000..=5_000_000_000;
const LARGEST_PREVIEW_RANGE: RangeInclusive<u64> = 1_000_000..=1_000_000_000;
const EXPORT_READY_FOR_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(HOUR)..=Duration::from_secs(90 * DAY);
const EXPORT_TIME_LIMIT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(HOUR)..=Duration::from_secs(14 * DAY);
// S3 takes no smaller part of a multipart upload.
const PART_SIZE_RANGE: RangeInclusive<u64> = 5 << 20..=64 << 20;
const INLINE_UPLOAD_RANGE: RangeInclusive<u64> = 64 << 10..=8 << 20;
// Stored bytes of a stopped write must go before the one-day lifecycle and local orphan cleanup.
const UPLOAD_LIFETIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(DAY);
const SCANNED_TEXT_RANGE: RangeInclusive<u64> = 64_000..=16_000_000;
const TEXT_INDEX_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(HOUR);
const SCANNED_PDF_SIZE_RANGE: RangeInclusive<u64> = 1 << 20..=100 << 20;
const SCANNED_PDF_PAGES_RANGE: RangeInclusive<usize> = 1..=10_000;
const LINK_PEOPLE_RANGE: RangeInclusive<usize> = 1..=500;
// The renderer's own bound on one rendition is 50 seconds.
const PREVIEW_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(10)..=Duration::from_secs(50);
const PREVIEW_MEMORY_RANGE: RangeInclusive<u64> = 64_000_000..=4_000_000_000;
const HIGHLIGHT_LINE_RANGE: RangeInclusive<u64> = 256..=64 << 10;
const HIGHLIGHT_PIECES_RANGE: RangeInclusive<usize> = 1_000..=1_000_000;
const TABLE_CELLS_RANGE: RangeInclusive<u64> = 1_000..=1_000_000;
// Each block takes two levels of JSON, and readers stop at 128.
const MARKDOWN_DEPTH_RANGE: RangeInclusive<usize> = 4..=56;
const IMAGE_SIDE_RANGE: RangeInclusive<u32> = 512..=8_192;
const DRAWING_SIDE_RANGE: RangeInclusive<u32> = 256..=8_192;
const STACK_RANGE: RangeInclusive<u64> = 2 << 20..=32 << 20;
const LEFTOVERS_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(600)..=Duration::from_secs(DAY);
const LARGEST_OUTPUT_RANGE: RangeInclusive<u64> = 10_000_000..=100_000_000;

impl Default for TrimSettings {
    fn default() -> Self {
        Self {
            candidates: 100_000,
            page: 1_000,
            batch: 200,
            plan_lasts: Duration::from_secs(15 * 60),
            claim_lasts: Duration::from_secs(20),
            record_kept: Duration::from_secs(30 * DAY),
        }
    }
}

impl TrimConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut TrimSettings) {
        settings.candidates = group
            .count(
                "candidates",
                self.candidates,
                settings.candidates,
                1..=100_000,
            )
            .value;
        settings.page = group
            .count("page", self.page, settings.page, 1..=1_000)
            .value;
        // A step must fit its erasures and events in the journal entry's byte ceiling.
        settings.batch = group
            .count("batch", self.batch, settings.batch, 1..=200)
            .value;
        group.durations([
            (
                "plan_lasts",
                self.plan_lasts.as_ref(),
                &mut settings.plan_lasts,
                Duration::from_secs(1)..=Duration::from_secs(DAY),
            ),
            (
                "claim_lasts",
                self.claim_lasts.as_ref(),
                &mut settings.claim_lasts,
                Duration::from_secs(1)..=Duration::from_secs(300),
            ),
            (
                "record_kept",
                self.record_kept.as_ref(),
                &mut settings.record_kept,
                DURATION_RANGE,
            ),
        ]);
    }
}
