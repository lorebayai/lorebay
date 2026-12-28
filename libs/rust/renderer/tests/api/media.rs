use std::ops::{Range, RangeInclusive};
use std::time::Duration;

use anyhow::Result;
use bytes::BytesMut;
use lorebay_renderer::{
    Facts, FileKind, PreviewKind, RendererClient, RenditionKind, SIDECAR_KINDS, read_pack,
};
use reqwest::Client;
use tokio::time::Instant;
use wiremock::MockServer;

use crate::helpers::{
    RENDERER_IMAGE, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable, image_output,
    pack_part, post_render, render_request, render_target, serve_source,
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

async fn render_playable(
    client: &RendererClient,
    source: &MockServer,
    script: &str,
    route: &'static str,
    file_kind: FileKind,
) -> Result<(BytesMut, Facts)> {
    let size = serve_fixture(source, script, route).await?;
    let target = media_target(route, file_kind, RenditionKind::Playable);
    render_target(client, source, target, size).await
}

/// Makes the fixture in the image and serves it at `route`; answers its size.
async fn serve_fixture(source: &MockServer, script: &str, route: &str) -> Result<usize> {
    let media = image_output(script, b"").await?;
    let size = media.len();
    serve_source(source, route, media).await;
    Ok(size)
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
const FTYP: &[u8; 4] = b"ftyp";
const FTYP_AT: Range<usize> = 4..8;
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
const SIDECAR_KILL: Duration = Duration::from_secs(50);
// One second of 8K looped by stream copy to 3 minutes: cheap to build, about 95 s to transcode.
const SLOW_MKV: &str = "ffmpeg -nostdin -v error -f lavfi -i color=c=gray:size=7680x4320:rate=30:duration=1 \
    -c:v libx264 -preset ultrafast -crf 51 -x264-params keyint=infinite:scenecut=0 -f matroska one.mkv \
    && ffmpeg -nostdin -v error -stream_loop 179 -i one.mkv -c copy -f matroska slow.mkv && cat slow.mkv";
const SLOW_ROUTE: &str = "/render-sources/slow-mkv";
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
