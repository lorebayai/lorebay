use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use lorebay_config::{DURATION_RANGE, DurationText, Group, SizeText};
use lorebay_core::{FilesConfig, PreviewWorkConfig, ScannedPdfConfig, TrimConfig};
use lorebay_storage::check_keep_after_restore;
use lorebay_types::Parts;
use lorebay_web_api::UploadSlots;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::preview_grants::{GrantTimes, TabRenewedEvery};

/// The server config's `files` section, as written: the limits on files, previews and exports.
/// The crate that reads a key checks it.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Files {
    /// The largest file taken, `1MB` to `5GB`; `100MB` by default.
    pub largest_file: Option<SizeText>,
    /// The largest file that shows a preview, `1MB` to `1GB` and at most `largest_file`;
    /// the smaller of `40MB` and that by default.
    pub largest_preview: Option<SizeText>,
    /// How long a finished export can be downloaded, `1h` to `90d`; `7d` by default.
    pub export_ready_for: Option<DurationText>,
    pub advanced: FilesAdvanced,
}

/// The `files.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct FilesAdvanced {
    /// Bounds and lifetimes of file version counts and trim runs.
    pub trim: TrimConfig,
    /// The largest file sent inside one call, `64KiB` to `8MiB`, at most `part_size` and
    /// `largest_file`; the smallest of `1MiB` and both by default.
    pub inline_upload: Option<SizeText>,
    /// The largest part of an upload, `5MiB` to `64MiB` in whole 64 KiB frames; `8MiB` by default.
    pub part_size: Option<SizeText>,
    /// The parts one caller uploads at once, 1 to 32; 4 by default.
    pub uploads_at_once: Option<i64>,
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
    pub preview_link: PreviewLink,
    pub preview_work: PreviewWorkConfig,
    /// How long one export may take to build, `1h` to `14d`; `2d` by default.
    pub export_time_limit: Option<DurationText>,
    /// The most people one file link can name, 1 to 500; 50 by default.
    pub link_people: Option<i64>,
    /// How long after a restore release file deletes wait, `1d` to `365d`; `35d` by default.
    pub keep_after_restore: Option<DurationText>,
}

/// The `files.advanced.preview_link` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct PreviewLink {
    /// How long a preview link lasts unless it is renewed, `10s` to `1h`; `60s` by default.
    pub lasts: Option<DurationText>,
    /// How long the record of a lapsed link is kept, `2h` to `30d`; `24h` by default.
    pub kept: Option<DurationText>,
    /// How often an open tab page renews its link, below `lasts`; the smaller of `30s` and half
    /// of `lasts` by default.
    pub renewed_every: Option<DurationText>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct KeepAfterRestore(pub Duration);

/// What the Web API and the server built from `files`, past what sits in Core's settings.
#[derive(Debug)]
pub(crate) struct BuiltFiles {
    upload_slots: Arc<UploadSlots>,
    grant_times: GrantTimes,
    tab_renewed_every: TabRenewedEvery,
    keep_after_restore: KeepAfterRestore,
}

impl Files {
    /// Checks every key through the `files` group, setting Core's in its settings.
    pub(crate) fn check(
        &self,
        group: &mut Group<'_>,
        core: &mut lorebay_core::Settings,
    ) -> BuiltFiles {
        self.core().check(group, core);
        let mut advanced = group.group("advanced");
        let upload_slots = UploadSlots::check(&mut advanced, self.advanced.uploads_at_once);
        let (grant_times, tab_renewed_every) = self.advanced.preview_link.check(&mut advanced);
        let keep_after_restore = KeepAfterRestore(check_keep_after_restore(
            self.advanced.keep_after_restore.as_ref(),
            &mut advanced,
        ));
        BuiltFiles {
            upload_slots: Arc::new(upload_slots),
            grant_times,
            tab_renewed_every,
            keep_after_restore,
        }
    }

    /// The keys Core reads.
    fn core(&self) -> FilesConfig {
        let advanced = &self.advanced;
        FilesConfig::builder()
            .trim(advanced.trim.clone())
            .largest_file(self.largest_file.clone())
            .largest_preview(self.largest_preview.clone())
            .export_ready_for(self.export_ready_for.clone())
            .inline_upload(advanced.inline_upload.clone())
            .part_size(advanced.part_size.clone())
            .unfinished_upload(advanced.unfinished_upload.clone())
            .prepared_text(advanced.prepared_text.clone())
            .scanned_text(advanced.scanned_text.clone())
            .largest_comparison(advanced.largest_comparison.clone())
            .text_index_every(advanced.text_index_every.clone())
            .scanned_pdf(advanced.scanned_pdf.clone())
            .preview_time(advanced.preview_time.clone())
            .preview_memory(advanced.preview_memory.clone())
            .preview_work(advanced.preview_work.clone())
            .export_time_limit(advanced.export_time_limit.clone())
            .link_people(advanced.link_people)
            .build()
    }
}

impl PreviewLink {
    fn check(&self, advanced: &mut Group<'_>) -> (GrantTimes, TabRenewedEvery) {
        let mut group = advanced.group("preview_link");
        let lasts = group.duration("lasts", self.lasts.as_ref(), DEFAULT_LASTS, LASTS_RANGE);
        let kept = group.duration("kept", self.kept.as_ref(), DEFAULT_KEPT, KEPT_RANGE);
        let renewed = group.duration(
            "renewed_every",
            self.renewed_every.as_ref(),
            DEFAULT_RENEWED_EVERY.min(lasts.value / 2),
            DURATION_RANGE,
        );
        // A tab's next renewal must come before the link its last one extended lapses.
        group.less_than(&renewed, &lasts);
        let times = GrantTimes {
            lasts: lasts.value,
            kept: kept.value,
        };
        (times, TabRenewedEvery(renewed.value))
    }
}

impl BuiltFiles {
    pub(crate) fn insert_into(self, parts: &mut Parts) {
        parts.insert(self.upload_slots);
        parts.insert(self.grant_times);
        parts.insert(self.tab_renewed_every);
        parts.insert(self.keep_after_restore);
    }
}

const DEFAULT_LASTS: Duration = Duration::from_secs(60);
const LASTS_RANGE: RangeInclusive<Duration> = Duration::from_secs(10)..=Duration::from_secs(3_600);
const DEFAULT_KEPT: Duration = Duration::from_secs(24 * 3_600);
const KEPT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(2 * 3_600)..=Duration::from_secs(30 * 24 * 3_600);
const DEFAULT_RENEWED_EVERY: Duration = Duration::from_secs(30);
