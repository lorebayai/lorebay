use std::ops::{Range, RangeInclusive};
use std::time::Duration;

use anyhow::{Context, Result};
use bytes::BytesMut;
use image::{Rgb, RgbImage, load_from_memory};
use lorebay_renderer::{
    Facts, FileKind, PreviewKind, PreviewRenderer, RendererClient, RenditionKind, SIDECAR_KINDS,
    read_pack,
};
use reqwest::{Client, StatusCode};
use tokio::time::Instant;
use wiremock::MockServer;

use crate::helpers::{
    RENDERER_IMAGE, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable, collect_render,
    image_output, pack_part, post_render, read_problem, render_request, serve_source,
};

/// A source that plays as it is: fixture script, route, file kind, duration range and rationale.
type PlaysCase = (
    &'static str,
    &'static str,
    FileKind,
    RangeInclusive<u64>,
    &'static str,
);
/// A source that is transcoded: fixture script, route, file kind, duration range, part type and its streams.
type TranscodeCase = (
    &'static str,
    &'static str,
    FileKind,
    RangeInclusive<u64>,
    (&'static str, &'static str),
);
/// A video with a poster and a sprite: fixture script, route, duration range, poster size and one frame's size.
type VideoCase = (
    &'static str,
    &'static str,
    RangeInclusive<u64>,
    (u32, u32),
    (u32, u32),
);

#[tokio::test]
async fn render_media_plays_from_source_or_transcodes() -> Result<()> {
    assert!(
        SIDECAR_KINDS.contains(&PreviewKind::Media),
        "the image offers media renditions"
    );
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;

    for (script, route, file_kind, durations, rationale) in PLAYS {
        let (pack, facts) = render_playable(&client, &source, script, route, file_kind).await?;
        assert!(pack.is_empty(), "{rationale}, so the answer holds no bytes");
        assert_playable_facts(&facts, true, durations);
    }

    for (script, route, file_kind, durations, (media_type, streams_expected)) in TRANSCODES {
        let (pack, facts) = render_playable(&client, &source, script, route, file_kind).await?;
        let names: Vec<_> = read_pack(&pack)?
            .into_iter()
            .map(|part| part.name)
            .collect();
        assert_eq!(
            names,
            [PLAYABLE_PART],
            "a playable is one part named after its kind"
        );
        let (part_type, bytes) = pack_part(&pack, PLAYABLE_PART)?;
        assert_eq!(
            part_type, media_type,
            "the part's type says whether it is video or audio"
        );
        assert_eq!(
            bytes.get(FTYP_AT),
            Some(FTYP.as_slice()),
            "a playable is an MP4 file"
        );
        let streams = image_output(PLAYABLE_STREAMS_SCRIPT, &bytes).await?;
        assert_eq!(
            str::from_utf8(&streams)?,
            streams_expected,
            "a playable holds codecs every browser plays"
        );
        assert_playable_facts(&facts, false, durations);
    }
    app.stop().await
}

#[tokio::test]
async fn render_media_makes_poster_and_sprite() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;

    for (script, route, durations, poster, frame) in VIDEOS {
        let size = serve_fixture(&source, script, route).await?;
        let still = media_target(route, FileKind::Video, RenditionKind::Still);
        let (pack, facts) = render_media(&client, &source, still, size).await?;
        assert_poster(&pack, poster)?;
        assert_media_facts(
            &facts,
            durations.clone(),
            Facts::builder()
                .width(poster.0)
                .height(poster.1)
                .plays_from_source(true)
                .build(),
            "a poster's facts give its size, the duration and whether the source plays",
        );

        let sprite = media_target(route, FileKind::Video, RenditionKind::Sprite);
        let (pack, facts) = render_media(&client, &source, sprite, size).await?;
        assert_sprite(&pack, &facts, frame)?;
        assert_media_facts(
            &facts,
            durations,
            Facts::builder()
                .width(frame.0)
                .height(frame.1)
                .frame_interval_ms(FRAME_INTERVAL_MS)
                .plays_from_source(true)
                .build(),
            "a sprite's facts give its frames' interval and one frame's size, the duration and \
             whether the source plays",
        );
    }

    let size = serve_fixture(&source, TONE_MP3, TONE_ROUTE).await?;
    let still = media_target(TONE_ROUTE, FileKind::Audio, RenditionKind::Still);
    let request = render_request(&source, still, size, still.rendition_kind.bound_limit())?;
    let problem = read_problem(
        post_render(&Client::new(), &app.base, &request).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
        "Some values in this call aren't valid.",
    )
    .await?;
    let fields: Vec<_> = problem["errors"]
        .as_array()
        .context("validation lists its fields")?
        .iter()
        .filter_map(|error| error["field"].as_str())
        .collect();
    assert_eq!(
        fields,
        ["rendition_kind"],
        "audio has no frame to show, so the renderer makes no still of it"
    );
    app.stop().await
}

#[tokio::test]
async fn render_media_fails_when_transcode_passes_time_limit() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    let size = serve_fixture(&source, SLOW_MKV, SLOW_ROUTE).await?;
    let target = media_target(SLOW_ROUTE, FileKind::Video, RenditionKind::Playable);
    let request = render_request(&source, target, size, target.rendition_kind.bound_limit())?;

    let began = Instant::now();
    let response = post_render(&Client::new(), &app.base, &request).await?;
    let elapsed = began.elapsed();

    assert_unrenderable(response, "failed").await?;
    assert!(
        (TOOL_LIMIT..SIDECAR_KILL).contains(&elapsed),
        "the converter's 40-second tool limit, not an early error, ends the job before the sidecar's 50-second kill"
    );
    app.stop().await
}

#[tokio::test]
async fn render_media_picks_poster_and_tiles_by_time() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let size = serve_fixture(&source, TIME_CODED_MP4, TIME_CODED_ROUTE).await?;

    let still = media_target(TIME_CODED_ROUTE, FileKind::Video, RenditionKind::Still);
    let (pack, _) = render_media(&client, &source, still, size).await?;
    let (_, poster) = pack_part(&pack, STILL_LARGEST_PART)?;
    assert_brightness(
        &poster,
        &[POSTER_BRIGHTNESS],
        "the poster shows the frame at 1 second, not the first frame",
    )?;

    let sprite = media_target(TIME_CODED_ROUTE, FileKind::Video, RenditionKind::Sprite);
    let (pack, _) = render_media(&client, &source, sprite, size).await?;
    let (_, sheet) = pack_part(&pack, SPRITE_PART)?;
    assert_brightness(
        &sheet,
        &TILE_BRIGHTNESS,
        "each tile shows the latest keyframe at or before its time",
    )?;
    app.stop().await
}

#[tokio::test]
async fn render_media_makes_poster_without_sprite_when_duration_is_unknown() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let size = serve_fixture(&source, PIPED_MKV, PIPED_ROUTE).await?;

    let still = media_target(PIPED_ROUTE, FileKind::Video, RenditionKind::Still);
    let (pack, facts) = render_media(&client, &source, still, size).await?;
    assert_poster(&pack, (960, 540))?;
    assert_eq!(
        facts,
        Facts::builder()
            .width(960_u32)
            .height(540_u32)
            .plays_from_source(false)
            .build(),
        "a video with no known duration still has a poster, and its facts give no duration"
    );

    let sprite = media_target(PIPED_ROUTE, FileKind::Video, RenditionKind::Sprite);
    let request = render_request(&source, sprite, size, sprite.rendition_kind.bound_limit())?;
    let response = post_render(&Client::new(), &app.base, &request).await?;
    assert_unrenderable(response, "failed").await?;
    app.stop().await
}

async fn render_playable(
    client: &RendererClient,
    source: &MockServer,
    script: &str,
    route: &'static str,
    file_kind: FileKind,
) -> Result<(BytesMut, Facts)> {
    let size = serve_fixture(source, script, route).await?;
    let target = media_target(route, file_kind, RenditionKind::Playable);
    render_media(client, source, target, size).await
}

/// Makes the fixture in the image and serves it at `route`; answers its size.
async fn serve_fixture(source: &MockServer, script: &str, route: &str) -> Result<usize> {
    let media = image_output(script, b"").await?;
    let size = media.len();
    serve_source(source, route, media).await;
    Ok(size)
}

async fn render_media(
    client: &RendererClient,
    source: &MockServer,
    target: Target,
    size: usize,
) -> Result<(BytesMut, Facts)> {
    let request = render_request(source, target, size, target.rendition_kind.bound_limit())?;
    collect_render(client.render(&request).await?).await
}

fn media_target(route: &'static str, file_kind: FileKind, rendition_kind: RenditionKind) -> Target {
    Target::builder()
        .route(route)
        .kind(PreviewKind::Media)
        .file_kind(file_kind)
        .rendition_kind(rendition_kind)
        .build()
}

fn assert_playable_facts(facts: &Facts, plays: bool, durations: RangeInclusive<u64>) {
    assert_media_facts(
        facts,
        durations,
        Facts {
            plays_from_source: Some(plays),
            ..Facts::default()
        },
        "the facts say whether the source plays as it is, and nothing more",
    );
}

/// Asserts the duration within `durations`, and every other fact exactly as `expected`.
fn assert_media_facts(
    facts: &Facts,
    durations: RangeInclusive<u64>,
    expected: Facts,
    rationale: &str,
) {
    assert!(
        facts
            .duration_ms
            .is_some_and(|duration| durations.contains(&duration)),
        "the facts give the source's duration"
    );
    assert_eq!(
        facts,
        &Facts {
            duration_ms: facts.duration_ms,
            ..expected
        },
        "{rationale}"
    );
}

fn assert_poster(pack: &[u8], (width, height): (u32, u32)) -> Result<()> {
    let parts = read_pack(pack)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, STILL_PARTS, "callers choose a poster size");
    for (part, part_width) in parts.iter().zip(STILL_WIDTHS) {
        assert_eq!(
            part.media_type, JPEG,
            "a video's poster is a JPEG, which keeps a grainy frame within the still's bound"
        );
        let image = load_from_memory(part.bytes)?;
        assert_eq!(
            image.width(),
            part_width,
            "each poster decodes at its advertised width"
        );
        if part_width == width {
            assert_eq!(
                image.height(),
                height,
                "the largest poster keeps the video's shape"
            );
        }
    }
    Ok(())
}

fn assert_sprite(pack: &[u8], facts: &Facts, (width, height): (u32, u32)) -> Result<()> {
    let names: Vec<_> = read_pack(pack)?.into_iter().map(|part| part.name).collect();
    assert_eq!(
        names,
        [SPRITE_PART],
        "a sprite is one sheet named after its kind"
    );
    let (media_type, bytes) = pack_part(pack, SPRITE_PART)?;
    assert_eq!(media_type, JPEG, "an opaque sheet is a JPEG");
    let sheet = load_from_memory(&bytes)?.to_rgb8();
    let frames = facts
        .duration_ms
        .context("a sprite's facts give the duration")?
        .div_ceil(FRAME_INTERVAL_MS);
    let columns = u32::try_from(frames.min(SPRITE_COLUMNS))?;
    let rows = u32::try_from(frames.div_ceil(SPRITE_COLUMNS))?;
    assert_eq!(
        sheet.dimensions(),
        (columns * width, rows * height),
        "the sheet holds a frame a second from 0, up to 10 a row, each fitting inside 160 × 90"
    );
    assert!(
        sheet.width() <= SHEET_LIMIT.0 && sheet.height() <= SHEET_LIMIT.1,
        "a sheet stays within 1,600 × 1,800"
    );
    for frame in 0..u32::try_from(frames)? {
        let center = (
            frame % columns * width + width / 2,
            frame / columns * height + height / 2,
        );
        assert!(
            lit(&sheet, center),
            "a clip with one keyframe still fills every tile"
        );
    }
    Ok(())
}

fn lit(sheet: &RgbImage, (x, y): (u32, u32)) -> bool {
    sheet
        .get_pixel_checked(x, y)
        .is_some_and(|Rgb(channels)| channels.iter().any(|&channel| channel > BLACK_CEILING))
}

/// Asserts the brightness at the center of each of `expected.len()` equal tiles in one row.
fn assert_brightness(image: &[u8], expected: &[u8], rationale: &str) -> Result<()> {
    let image = load_from_memory(image)?.to_luma8();
    let tiles = u32::try_from(expected.len())?;
    let width = image.width() / tiles;
    let mut brightness = Vec::new();
    for tile in 0..tiles {
        let pixel = image
            .get_pixel_checked(tile * width + width / 2, image.height() / 2)
            .context("each tile has a center")?;
        brightness.push(pixel[0]);
    }
    assert!(
        brightness
            .iter()
            .zip(expected)
            .all(|(&seen, &wanted)| seen.abs_diff(wanted) <= BRIGHTNESS_TOLERANCE),
        "{rationale}"
    );
    Ok(())
}

// JPEG leaves a black tile within a few levels of 0.
const BLACK_CEILING: u8 = 16;
// JPEG and the color conversions move a gray level by a few steps.
const BRIGHTNESS_TOLERANCE: u8 = 8;
// The mov demuxer lists a cover before the movie when `udta` precedes the `trak`s; swapping them moves no data.
const COVER_FIRST_MP4: &str = "set -e; ffmpeg -nostdin -v error -f lavfi -i color=c=red:size=64x64 -frames:v 1 cover.jpg; \
    ffmpeg -nostdin -v error -i cover.jpg -f lavfi -i testsrc2=size=320x180:rate=25:duration=3 \
    -f lavfi -i sine=frequency=440:duration=3 -map 0 -map 1 -map 2 -c:v:0 mjpeg -disposition:v:0 attached_pic \
    -c:v:1 mpeg4 -q:v 8 -c:a aac -movflags +faststart -f mp4 c.mp4; \
    u32() { od -An -tu1 -j\"$1\" -N4 c.mp4 | awk '{print $1*16777216+$2*65536+$3*256+$4}'; }; \
    box() { dd if=c.mp4 bs=1 skip=$(($1+4)) count=4 2>/dev/null; }; \
    m=0; while [ \"$(box $m)\" != moov ]; do m=$((m+$(u32 $m))); done; \
    e=$((m+$(u32 $m))); c=$((m+8)); t=; \
    while [ $c -lt $e ]; do case $(box $c) in trak) t=${t:-$c};; udta) u=$c;; esac; c=$((c+$(u32 $c))); done; \
    s=$(u32 $u); head -c $t c.mp4; tail -c +$((u+1)) c.mp4 | head -c $s; \
    tail -c +$((t+1)) c.mp4 | head -c $((u-t)); tail -c +$((u+s+1)) c.mp4";
const FRAME_INTERVAL_MS: u64 = 1_000;
const FTYP: &[u8; 4] = b"ftyp";
const FTYP_AT: Range<usize> = 4..8;
// Heavy grain: as PNG, its poster's parts made a 4,747,922-byte pack, past the still's 4,000,000-byte bound.
const GRAINY_PORTRAIT_MP4: &str = "ffmpeg -nostdin -v error -f lavfi \
    -i testsrc2=size=1080x1920:rate=2:duration=2,noise=alls=40:allf=t+u \
    -c:v libx264 -preset ultrafast -crf 23 -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
const JPEG: &str = "image/jpeg";
// 25 frames at 25 fps: the last starts at 0.96 s, so no frame comes at 1 s.
const ONE_SECOND_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=320x180:rate=25:duration=1 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
// Streamed Matroska has no room to write its duration afterwards, so ffprobe reports none.
const PIPED_MKV: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=320x180:rate=25:duration=3 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -f matroska - > v.mkv && cat v.mkv";
const PIPED_ROUTE: &str = "/render-sources/piped-mkv";
const PLAYABLE_PART: &str = "playable";
const PLAYABLE_STREAMS_SCRIPT: &str =
    "ffprobe -v error -show_entries stream=codec_name,width,height -of csv=p=0 -";
const PLAYS: [PlaysCase; 2] = [
    (
        PLAYS_MP4,
        "/render-sources/plays-mp4",
        FileKind::Video,
        3_000..=3_100,
        "a browser plays an MP4 with H.264 and AAC from its source",
    ),
    (
        TONE_MP3,
        TONE_ROUTE,
        FileKind::Audio,
        2_000..=2_100,
        "a browser plays an MP3 from its source",
    ),
];
const PLAYS_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=320x180:rate=25:duration=3 \
    -f lavfi -i sine=frequency=440:duration=3 -c:v libx264 -preset veryfast -pix_fmt yuv420p \
    -c:a aac -shortest -movflags +faststart v.mp4 && cat v.mp4";
const PORTRAIT_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=1080x1920:rate=25:duration=3 \
    -c:v libx264 -preset ultrafast -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
// 40 + 50 × 1 s: the frame at 1 second.
const POSTER_BRIGHTNESS: u8 = 90;
// 720 × 480 stored with pixels 32:27 wide, so it plays at 853 × 480.
const SAR_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=720x480:rate=25:duration=3,setsar=32/27 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
const SHEET_LIMIT: (u32, u32) = (1_600, 1_800);
// 13 frames at 25 fps, so ffprobe gives 520 ms.
const SHORT_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=320x180:rate=25:duration=0.5 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
const SIDECAR_KILL: Duration = Duration::from_secs(50);
// One second of 8K looped by stream copy to 3 minutes: cheap to build, about 95 s to transcode.
const SLOW_MKV: &str = "ffmpeg -nostdin -v error -f lavfi -i color=c=gray:size=7680x4320:rate=30:duration=1 \
    -c:v libx264 -preset ultrafast -crf 51 -x264-params keyint=infinite:scenecut=0 -f matroska one.mkv \
    && ffmpeg -nostdin -v error -stream_loop 179 -i one.mkv -c copy -f matroska slow.mkv && cat slow.mkv";
const SLOW_ROUTE: &str = "/render-sources/slow-mkv";
const SPRITE_COLUMNS: u64 = 10;
const SPRITE_PART: &str = "sprite";
const STILL_LARGEST_PART: &str = "960";
const STILL_PARTS: [&str; 3] = ["240", "480", "960"];
const STILL_WIDTHS: [u32; 3] = [240, 480, 960];
// Taller than 1:2, so the poster keeps its top 960 × 1,920.
const TALL_MP4: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=400x2000:rate=25:duration=2 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -movflags +faststart v.mp4 && cat v.mp4";
// 40 + 50 × each keyframe's time, 0, 0.92, 1.92 and 2.52 s, for the tiles at 0, 1, 2 and 3 s.
const TILE_BRIGHTNESS: [u8; 4] = [40, 86, 136, 166];
// Brightness 40 + 50 a second, with keyframes forced at 0, 0.9, 1.9 and 2.5 s, which land on 0, 0.92, 1.92, 2.52.
const TIME_CODED_MP4: &str = "ffmpeg -nostdin -v error \
    -f lavfi -i 'color=c=black:size=320x180:rate=25:duration=4,format=gray,geq=lum=40+T*50' \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -force_key_frames 0,0.9,1.9,2.5 \
    -x264-params keyint=1000:scenecut=0 -movflags +faststart v.mp4 && cat v.mp4";
const TIME_CODED_ROUTE: &str = "/render-sources/time-coded-mp4";
const TONE_FLAC: &str = "ffmpeg -nostdin -v error -f lavfi -i sine=frequency=440:duration=2 \
    -c:a flac -f flac a.flac && cat a.flac";
const TONE_MP3: &str = "ffmpeg -nostdin -v error -f lavfi -i sine=frequency=440:duration=2 \
    -c:a libmp3lame -f mp3 a.mp3 && cat a.mp3";
const TONE_ROUTE: &str = "/render-sources/tone-mp3";
// The converter's limit on each tool, which the library keeps to itself.
const TOOL_LIMIT: Duration = Duration::from_secs(40);
const TRANSCODE_AVI: &str = "ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=320x180:rate=25:duration=3 \
    -f lavfi -i sine=frequency=440:duration=3 -c:v mpeg4 -q:v 8 -c:a libmp3lame -shortest -f avi v.avi \
    && cat v.avi";
const TRANSCODES: [TranscodeCase; 3] = [
    (
        TRANSCODE_AVI,
        "/render-sources/transcode-avi",
        FileKind::Video,
        3_000..=3_100,
        ("video/mp4", "h264,320,180\naac\n"),
    ),
    (
        COVER_FIRST_MP4,
        "/render-sources/cover-first-mp4",
        FileKind::Video,
        3_000..=3_100,
        ("video/mp4", "h264,320,180\naac\n"),
    ),
    (
        TONE_FLAC,
        "/render-sources/tone-flac",
        FileKind::Audio,
        2_000..=2_100,
        ("audio/mp4", "aac\n"),
    ),
];
const VIDEOS: [VideoCase; 7] = [
    (
        PLAYS_MP4,
        "/render-sources/plays-mp4",
        3_000..=3_100,
        (960, 540),
        (160, 90),
    ),
    (
        SHORT_MP4,
        "/render-sources/short-mp4",
        500..=560,
        (960, 540),
        (160, 90),
    ),
    (
        ONE_SECOND_MP4,
        "/render-sources/one-second-mp4",
        1_000..=1_040,
        (960, 540),
        (160, 90),
    ),
    (
        PORTRAIT_MP4,
        "/render-sources/portrait-mp4",
        3_000..=3_100,
        (960, 1_706),
        (50, 90),
    ),
    (
        TALL_MP4,
        "/render-sources/tall-mp4",
        2_000..=2_040,
        (960, 1_920),
        (18, 90),
    ),
    (
        GRAINY_PORTRAIT_MP4,
        "/render-sources/grainy-portrait-mp4",
        2_000..=2_100,
        (960, 1_706),
        (50, 90),
    ),
    (
        SAR_MP4,
        "/render-sources/sar-mp4",
        3_000..=3_100,
        (960, 540),
        (160, 90),
    ),
];
