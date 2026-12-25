use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use image::load_from_memory;
use typed_builder::TypedBuilder;

use crate::config::OutputSettings;
use crate::convert::{ConvertError, Converted, failed};
use crate::job::{ConvertLimits, SandboxJob};
use crate::pack::{Pack, write_pack};
use crate::probe::{FFPROBE_INPUT, Probe, plays_from_source, probe};
use crate::raster::{STILL_MAX_ASPECT, STILL_WIDTH, add_still, encode, fit_width};
use crate::tool::{SCRATCH, TOOL_LIMIT, Tool, read_capped, write_source};
use crate::{Facts, FileKind};

/// Answers no bytes when a browser plays the source as it is, else one part: H.264 and AAC in MP4 for a video,
/// AAC in M4A for audio. The facts give the duration and whether the source plays.
pub(crate) fn playable(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let input = write_source(source, job.extension.as_deref())?;
    let probed = probe(&input, &job.limits)?;
    let facts = source_facts(source, job.file_kind, &probed);
    let pack = if facts.plays_from_source == Some(true) {
        Vec::new()
    } else {
        transcode(&input, job)?
    };
    Ok(Converted::builder().pack(pack).facts(facts).build())
}

/// A poster from the video's frame at `output.poster_at`, or from its first frame when it has no frame there or no
/// known duration, 240, 480 and 960 px wide, as JPEG, or PNG when the frame has transparency. The facts give the
/// largest poster's size, the duration and whether the source plays.
pub(crate) fn still(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let input = write_source(source, job.extension.as_deref())?;
    let probed = probe(&input, &job.limits)?;
    let poster = Path::new(SCRATCH).join(POSTER_FILE);
    let output = &job.limits.output;
    let poster_at_ms = milliseconds(output.poster_at);
    let lasts = probed.duration_ms.is_some_and(|ms| ms >= poster_at_ms);
    // The picture can end before that time while the file lasts that long, as when its sound runs on; the first frame
    // stands in.
    let written = (lasts && write_poster(&input, poster_at_ms, &poster, &job.limits)?)
        || write_poster(&input, 0, &poster, &job.limits)?;
    if !written {
        return Err(failed("the video has no frame to show"));
    }
    let image = load_from_memory(&read_capped(&poster, PNG_LIMIT)?).map_err(failed)?;
    let mut pack = Pack::default();
    let (width, height) = add_still(&mut pack, fit_width(image, STILL_WIDTH), |picture| {
        encode(picture, output.jpeg_quality)
    })
    .map_err(failed)?;
    let facts = Facts {
        width: Some(width),
        height: Some(height),
        ..source_facts(source, job.file_kind, &probed)
    };
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

/// One sheet of the video's frames, `output.sprite_every` or more apart from 0 and at most `output.sprite_frames`,
/// each fitting inside 160 × 90 px, up to 10 a row. The facts give the frames' interval and one frame's size, the
/// duration and whether the source plays; a video with no duration fails.
pub(crate) fn sprite(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let input = write_source(source, job.extension.as_deref())?;
    let probed = probe(&input, &job.limits)?;
    let duration_ms = probed
        .duration_ms
        .ok_or_else(|| failed("the video has no duration to space its frames by"))?;
    let layout = SheetLayout::of(duration_ms, &job.limits.output);
    let output = Path::new(SCRATCH).join(SPRITE_FILE);
    ffmpeg(
        &["-skip_frame", "nokey"],
        &input,
        &[
            "-map",
            MOVIE_STREAM,
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &layout.filter(),
            "-frames:v",
            "1",
            "-update",
            "1",
            "-c:v",
            "png",
        ],
        &output,
        &job.limits,
    )?;
    let sheet = load_from_memory(&read_capped(&output, PNG_LIMIT)?).map_err(failed)?;
    let encoded = encode(&sheet, job.limits.output.jpeg_quality).map_err(failed)?;
    let facts = Facts {
        width: Some(frame_side(sheet.width(), layout.columns)?),
        height: Some(frame_side(sheet.height(), layout.rows)?),
        frame_interval_ms: Some(layout.interval_ms),
        ..source_facts(source, job.file_kind, &probed)
    };
    let mut pack = Pack::default();
    pack.part(SPRITE_PART, encoded.media_type, encoded.bytes);
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

// FFmpeg's `ipod` muxer writes M4A.
const AUDIO_ENCODING: [&str; 13] = [
    "-map",
    "0:a:0",
    "-vn",
    "-sn",
    "-dn",
    "-c:a",
    "aac",
    "-b:a",
    "128k",
    "-movflags",
    "+faststart",
    "-f",
    "ipod",
];
const AUDIO_FILE: &str = "playable.m4a";
const AUDIO_MP4: &str = "audio/mp4";
const FFMPEG: &str = "/usr/bin/ffmpeg";
// `ffprobe`'s input flags, plus no stdin.
const FFMPEG_INPUT: [&str; 7] = {
    let [a, b, c, d, e, f] = FFPROBE_INPUT;
    [a, b, c, d, e, f, "-nostdin"]
};
// Fixed: the page reads a sheet by this layout, and stored sheets keep it.
// Frames fit inside 160 × 90 px, so 10 columns and 20 rows keep a sheet within 1,600 × 1,800.
const FRAME_MAX_HEIGHT: u32 = 90;
const FRAME_MAX_WIDTH: u32 = 160;
const HEAD_LENGTH: usize = 64;
// `V` skips attached pictures, which the mov demuxer can list before the movie.
const MOVIE_STREAM: &str = "0:V:0";
const PLAYABLE_PART: &str = "playable";
// Holds an incompressible 1,600 × 1,800 sheet or 960 × 1,920 poster at 16 bits a channel with alpha.
const PNG_LIMIT: u64 = 32 << 20;
const POSTER_FILE: &str = "poster.png";
const SPRITE_COLUMNS: u64 = 10;
const SPRITE_FILE: &str = "sprite.png";
const SPRITE_PART: &str = "sprite";
// Non-square pixels widen or narrow to square ones, so a frame keeps the shape it plays at.
const SQUARE_PIXELS: &str = "scale=iw*sar:ih,setsar=1";
const VIDEO_ENCODING: [&str; 22] = [
    "-map",
    MOVIE_STREAM,
    "-map",
    "0:a:0?",
    "-sn",
    "-dn",
    "-c:v",
    "libx264",
    "-preset",
    "superfast",
    "-crf",
    "28",
    "-c:a",
    "aac",
    "-b:a",
    "128k",
    "-ac",
    "2",
    "-movflags",
    "+faststart",
    "-f",
    "mp4",
];
const VIDEO_FILE: &str = "playable.mp4";
const VIDEO_MP4: &str = "video/mp4";

/// A sheet's frames, `interval_ms` apart from 0, in `columns` and `rows` of at least 1.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SheetLayout {
    interval_ms: u64,
    frames: u64,
    columns: u64,
    rows: u64,
}

impl SheetLayout {
    fn of(duration_ms: u64, output: &OutputSettings) -> Self {
        let most = output.sprite_frames;
        let interval_ms = duration_ms
            .div_ceil(most)
            .max(milliseconds(output.sprite_every));
        // Rounds up: every interval that starts before the end gets its frame.
        let frames = duration_ms.div_ceil(interval_ms).clamp(1, most);
        Self::builder()
            .interval_ms(interval_ms)
            .frames(frames)
            .columns(frames.min(SPRITE_COLUMNS))
            .rows(frames.div_ceil(SPRITE_COLUMNS))
            .build()
    }

    fn filter(&self) -> String {
        let Self {
            interval_ms,
            frames,
            columns,
            rows,
        } = self;
        let shift_ms = interval_ms.saturating_sub(1);
        // Keyframes alone keep a long video within the time limit. Times count from the file's start, as for `-ss`;
        // a shift of an interval less 1 ms has `round=down` give each tile the latest keyframe at or before its time.
        format!(
            "{SQUARE_PIXELS},setpts=PTS+{shift_ms}/1000/TB,\
             fps=fps=1000/{interval_ms}:start_time=0:round=down:eof_action=pass,\
             tpad=stop_mode=clone:stop={frames},trim=end_frame={frames},\
             scale={FRAME_MAX_WIDTH}:{FRAME_MAX_HEIGHT}:force_original_aspect_ratio=decrease:force_divisible_by=2,\
             tile={columns}x{rows}"
        )
    }
}

fn source_facts(source: &[u8], file_kind: FileKind, probed: &Probe) -> Facts {
    let head = source.get(..HEAD_LENGTH).unwrap_or(source);
    Facts {
        duration_ms: probed.duration_ms,
        plays_from_source: Some(plays_from_source(probed, file_kind, head)),
        ..Facts::default()
    }
}

/// Answers whether FFmpeg wrote a poster: it exits with success and writes nothing when no frame comes at or after
/// the seek.
fn write_poster(
    input: &Path,
    seek_ms: u64,
    poster: &Path,
    limits: &ConvertLimits,
) -> Result<bool, ConvertError> {
    // `add_still` keeps a frame's top 1:2, so cropping to it before scaling bounds every frame at 960 × 1,920;
    // `exact` keeps an odd width, which cropping 4:2:0 would round down.
    let filter = format!(
        "{SQUARE_PIXELS},crop=iw:'min(ih,{STILL_MAX_ASPECT}*iw)':0:0:exact=1,scale={STILL_WIDTH}:-2"
    );
    ffmpeg(
        &["-ss", &format!("{seek_ms}ms")],
        input,
        &[
            "-map",
            MOVIE_STREAM,
            "-frames:v",
            "1",
            "-update",
            "1",
            "-vf",
            &filter,
            "-c:v",
            "png",
        ],
        poster,
        limits,
    )?;
    Ok(poster.is_file())
}

fn transcode(input: &Path, job: &SandboxJob) -> Result<Vec<u8>, ConvertError> {
    let (encoding, file, media_type): (&[&str], _, _) = match job.file_kind {
        FileKind::Video => (&VIDEO_ENCODING, VIDEO_FILE, VIDEO_MP4),
        _ => (&AUDIO_ENCODING, AUDIO_FILE, AUDIO_MP4),
    };
    let output = Path::new(SCRATCH).join(file);
    let size_limit = job.bound.saturating_add(1).to_string();
    // Every browser plays 4:2:0 H.264, which needs even sides.
    let scale = format!(
        "scale='min({},iw)':'min({},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,format=yuv420p",
        job.limits.output.video_width, job.limits.output.video_height
    );
    let filter: &[&str] = match job.file_kind {
        FileKind::Video => &["-vf", &scale],
        _ => &[],
    };
    let options: Vec<&str> = encoding
        .iter()
        .chain(filter)
        .copied()
        .chain(["-fs", size_limit.as_str()])
        .collect();
    ffmpeg(&[], input, &options, &output, &job.limits)?;
    // `-fs` stops FFmpeg once the file reaches the bound, yet the file it finishes can pass it, so the length decides.
    let bytes = read_capped(&output, job.bound)?;
    if bytes.is_empty() {
        return Err(failed("ffmpeg wrote an empty playable"));
    }
    let mut pack = Pack::default();
    pack.part(PLAYABLE_PART, media_type, bytes);
    write_pack(pack).map_err(failed)
}

fn ffmpeg(
    input_options: &[&str],
    input: &Path,
    output_options: &[&str],
    output: &Path,
    limits: &ConvertLimits,
) -> Result<(), ConvertError> {
    // FFmpeg sizes decoder, encoder and filter threads by the host's cores, not by the sandbox's CPUs and processes.
    let threads = limits.threads.to_string();
    let exit = Tool::new(FFMPEG)
        .args(FFMPEG_INPUT)
        .args(["-threads", &threads])
        .args(input_options)
        .args([OsStr::new("-i"), input.as_os_str()])
        .args(["-threads", &threads, "-filter_threads", &threads])
        .args(output_options)
        .args([output])
        .run(TOOL_LIMIT, limits.tool_poll)?;
    if exit.success {
        Ok(())
    } else {
        Err(failed(exit.stderr))
    }
}

fn milliseconds(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

fn frame_side(sheet_side: u32, count: u64) -> Result<u32, ConvertError> {
    u64::from(sheet_side)
        .checked_div(count)
        .and_then(|side| u32::try_from(side).ok())
        .ok_or_else(|| failed("the sheet has no frames"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rationale, duration in ms, then the interval in ms, frames, columns and rows.
    type Case = (&'static str, u64, (u64, u64, u64, u64));

    const CASES: [Case; 10] = [
        (
            "a video with no length still gets one frame",
            0,
            (1_000, 1, 1, 1),
        ),
        (
            "a video under a second gets one frame",
            520,
            (1_000, 1, 1, 1),
        ),
        ("a one-second video gets one frame", 1_000, (1_000, 1, 1, 1)),
        ("a frame a second, from 0", 3_000, (1_000, 3, 3, 1)),
        ("ten frames fill one row", 9_999, (1_000, 10, 10, 1)),
        (
            "an eleventh frame starts a second row",
            10_001,
            (1_000, 11, 10, 2),
        ),
        (
            "200 frames a second apart fill 20 rows",
            200_000,
            (1_000, 200, 10, 20),
        ),
        (
            "past 200 seconds the interval rounds up, keeping 200 frames",
            200_001,
            (1_001, 200, 10, 20),
        ),
        (
            "a longer video spaces its 200 frames further apart",
            400_000,
            (2_000, 200, 10, 20),
        ),
        (
            "the longest duration keeps 200 frames without overflow",
            u64::MAX,
            (92_233_720_368_547_759, 200, 10, 20),
        ),
    ];

    #[test]
    fn sheet_layout_spaces_at_most_200_frames_one_second_or_more_apart() {
        for (case, duration_ms, expected) in CASES {
            let layout = SheetLayout::of(duration_ms, &OutputSettings::default());
            assert_eq!(
                (
                    layout.interval_ms,
                    layout.frames,
                    layout.columns,
                    layout.rows
                ),
                expected,
                "{case}"
            );
        }
    }
}
