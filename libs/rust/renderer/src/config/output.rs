use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group, SizeText};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::lines::MAX_LINES;
use crate::{JPEG_QUALITY, LINES_MAX_BYTES, TABLE_MAX_BYTES, TABLE_MAX_ROWS};

/// The sidecar's `output` section, as written: how large and detailed the files the renderer converts are shown.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct OutputConfig {
    /// The most bytes of cell text a spreadsheet shows, `10KB` to `1500KB`; `1MB` by default.
    pub table_size: Option<SizeText>,
    /// The most rows a sheet shows, 1 to 10,000; 200 by default.
    pub table_rows: Option<i64>,
    /// The most bytes of text a document or deck shows, `10KB` to `2MB`; `1MB` by default.
    pub text_size: Option<SizeText>,
    /// The most lines a document or deck shows, 1 to 50,000; 5,000 by default.
    pub text_lines: Option<i64>,
    /// The most entries an archive lists, 1 to 50,000; 5,000 by default.
    pub listing_entries: Option<i64>,
    /// The most bytes of paths an archive lists, `10KB` to `2500KB`; `1MB` by default.
    pub listing_paths: Option<SizeText>,
    /// The quality of a JPEG, 1 to 100; 82 by default.
    pub jpeg_quality: Option<i64>,
    /// A page's long side in px, 320 to 4,096; 1,600 by default.
    pub page_side: Option<i64>,
    /// The long side tried when the pages pass their bound, 320 up to `page_side`; the smaller of 1,000 and
    /// `page_side` by default.
    pub small_page_side: Option<i64>,
    /// A page strip's long side in px, 80 to 480; 160 by default.
    pub strip_side: Option<i64>,
    /// The widest a transcoded video is, 320 to 3,840 px; 1,280 by default.
    pub video_width: Option<i64>,
    /// The tallest a transcoded video is, 240 to 2,160 px; 720 by default.
    pub video_height: Option<i64>,
    /// The time of the frame a video's poster shows, `0s` to `60s`; `1s` by default.
    pub poster_at: Option<DurationText>,
    /// The most frames a video's sheet holds, 1 to 200; 200 by default.
    pub sprite_frames: Option<i64>,
    /// The least time between a sheet's frames, `100ms` to `60s`; `1s` by default.
    pub sprite_every: Option<DurationText>,
    /// The smallest PDF font size treated as visible text, in whole points from 1 to 12; 3 by default.
    pub min_visible_font_pt: Option<i64>,
}

/// The checked `output` section, which the sandbox reads in its job line.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutputSettings {
    #[builder(default = TABLE_MAX_BYTES)]
    pub(crate) table_size: u64,
    #[builder(default = TABLE_MAX_ROWS)]
    pub(crate) table_rows: usize,
    #[builder(default = LINES_MAX_BYTES)]
    pub(crate) text_size: usize,
    #[builder(default = MAX_LINES)]
    pub(crate) text_lines: usize,
    #[builder(default = 5_000_usize)]
    pub(crate) listing_entries: usize,
    #[builder(default = 1_000_000_usize)]
    pub(crate) listing_paths: usize,
    #[builder(default = JPEG_QUALITY)]
    pub(crate) jpeg_quality: u8,
    #[builder(default = 1_600_u32)]
    pub(crate) page_side: u32,
    #[builder(default = 1_000_u32)]
    pub(crate) small_page_side: u32,
    #[builder(default = 160_u32)]
    pub(crate) strip_side: u32,
    #[builder(default = 1_280_u32)]
    pub(crate) video_width: u32,
    #[builder(default = 720_u32)]
    pub(crate) video_height: u32,
    #[builder(default = Duration::from_secs(1))]
    pub(crate) poster_at: Duration,
    #[builder(default = 200_u64)]
    pub(crate) sprite_frames: u64,
    #[builder(default = Duration::from_secs(1))]
    pub(crate) sprite_every: Duration,
    #[builder(default = 3_u32)]
    #[serde(default = "default_min_visible_font_pt")]
    pub(crate) min_visible_font_pt: u32,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl OutputConfig {
    pub(super) fn check(&self, group: &mut Group<'_>) -> OutputSettings {
        let mut settings = OutputSettings::default();
        self.check_text(group, &mut settings);
        self.check_pictures(group, &mut settings);
        self.check_video(group, &mut settings);
        settings
    }

    fn check_text(&self, group: &mut Group<'_>, settings: &mut OutputSettings) {
        settings.table_size = group
            .size(
                "table_size",
                self.table_size.as_ref(),
                settings.table_size,
                TABLE_SIZE_RANGE,
            )
            .value;
        for (key, written, size, allowed) in [
            (
                "text_size",
                &self.text_size,
                &mut settings.text_size,
                TEXT_SIZE_RANGE,
            ),
            (
                "listing_paths",
                &self.listing_paths,
                &mut settings.listing_paths,
                LISTING_PATHS_RANGE,
            ),
        ] {
            let checked = group.size(key, written.as_ref(), *size as u64, allowed);
            *size = usize::try_from(checked.value).unwrap_or(usize::MAX);
        }
        for (key, written, count, allowed) in [
            (
                "table_rows",
                self.table_rows,
                &mut settings.table_rows,
                TABLE_ROWS_RANGE,
            ),
            (
                "text_lines",
                self.text_lines,
                &mut settings.text_lines,
                TEXT_LINES_RANGE,
            ),
            (
                "listing_entries",
                self.listing_entries,
                &mut settings.listing_entries,
                LISTING_ENTRIES_RANGE,
            ),
        ] {
            *count = group.count(key, written, *count, allowed).value;
        }
        settings.min_visible_font_pt = group
            .count(
                "min_visible_font_pt",
                self.min_visible_font_pt,
                settings.min_visible_font_pt,
                MIN_VISIBLE_FONT_PT_RANGE,
            )
            .value;
    }

    fn check_pictures(&self, group: &mut Group<'_>, settings: &mut OutputSettings) {
        settings.jpeg_quality = group
            .count(
                "jpeg_quality",
                self.jpeg_quality,
                settings.jpeg_quality,
                JPEG_QUALITY_RANGE,
            )
            .value;
        let page = group.count(
            "page_side",
            self.page_side,
            settings.page_side,
            PAGE_SIDE_RANGE,
        );
        let small = group.count(
            "small_page_side",
            self.small_page_side,
            settings.small_page_side.min(page.value),
            PAGE_SIDE_RANGE,
        );
        group.at_most(&small, &page);
        (settings.page_side, settings.small_page_side) = (page.value, small.value);
        settings.strip_side = group
            .count(
                "strip_side",
                self.strip_side,
                settings.strip_side,
                STRIP_SIDE_RANGE,
            )
            .value;
    }

    fn check_video(&self, group: &mut Group<'_>, settings: &mut OutputSettings) {
        for (key, written, side, allowed) in [
            (
                "video_width",
                self.video_width,
                &mut settings.video_width,
                VIDEO_WIDTH_RANGE,
            ),
            (
                "video_height",
                self.video_height,
                &mut settings.video_height,
                VIDEO_HEIGHT_RANGE,
            ),
        ] {
            *side = group.count(key, written, *side, allowed).value;
        }
        settings.sprite_frames = group
            .count(
                "sprite_frames",
                self.sprite_frames,
                settings.sprite_frames,
                SPRITE_FRAMES_RANGE,
            )
            .value;
        settings.poster_at = group
            .duration(
                "poster_at",
                self.poster_at.as_ref(),
                settings.poster_at,
                POSTER_AT_RANGE,
            )
            .value;
        settings.sprite_every = group
            .duration(
                "sprite_every",
                self.sprite_every.as_ref(),
                settings.sprite_every,
                SPRITE_EVERY_RANGE,
            )
            .value;
    }
}

// The tops keep a text, a listing and a one-sheet table within 8 MB where JSON at most doubles a byte, as in XML 1.0.
// An archive with many control characters in its names, 6 JSON bytes each, can still pass it and fail to preview.
pub(crate) const TABLE_SIZE_RANGE: RangeInclusive<u64> = 10_000..=1_500_000;
pub(crate) const TEXT_SIZE_RANGE: RangeInclusive<u64> = 10_000..=2_000_000;
pub(crate) const LISTING_PATHS_RANGE: RangeInclusive<u64> = 10_000..=2_500_000;
pub(crate) const TABLE_ROWS_RANGE: RangeInclusive<usize> = 1..=10_000;
pub(crate) const TEXT_LINES_RANGE: RangeInclusive<usize> = 1..=50_000;
pub(crate) const LISTING_ENTRIES_RANGE: RangeInclusive<usize> = 1..=50_000;
const JPEG_QUALITY_RANGE: RangeInclusive<u8> = 1..=100;
const PAGE_SIDE_RANGE: RangeInclusive<u32> = 320..=4_096;
const STRIP_SIDE_RANGE: RangeInclusive<u32> = 80..=480;
const VIDEO_WIDTH_RANGE: RangeInclusive<u32> = 320..=3_840;
const VIDEO_HEIGHT_RANGE: RangeInclusive<u32> = 240..=2_160;
const POSTER_AT_RANGE: RangeInclusive<Duration> = Duration::ZERO..=Duration::from_secs(60);
const SPRITE_FRAMES_RANGE: RangeInclusive<u64> = 1..=200;
const SPRITE_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(60);
const MIN_VISIBLE_FONT_PT_RANGE: RangeInclusive<u32> = 1..=12;

fn default_min_visible_font_pt() -> u32 {
    3
}
