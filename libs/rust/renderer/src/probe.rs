use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::FileKind;
use crate::convert::{ConvertError, failed};
use crate::tool::{SCRATCH, Tool, read_capped};

// Sources are hostile: local files only, through a fixed list of demuxers, so no playlist reaches another file or the network.
pub(crate) const FFPROBE_INPUT: [&str; 6] = [
    "-v",
    "error",
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "aac,asf,avi,flac,flv,matroska,mov,mp3,mpeg,mpegts,ogg,wav",
];

/// What `ffprobe` read of a source: its container, duration and streams, attached pictures left out.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Probe {
    /// The demuxer's names, comma-separated, such as `mov,mp4,m4a,3gp,3g2,mj2`.
    pub(crate) format_name: String,
    pub(crate) major_brand: Option<String>,
    pub(crate) duration_ms: Option<u64>,
    pub(crate) video: Vec<VideoStream>,
    /// Each audio stream's codec name.
    pub(crate) audio: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VideoStream {
    pub(crate) codec: String,
    pub(crate) pix_fmt: Option<String>,
}

/// Runs `ffprobe` on `path` for at most 10 seconds; it fails when the report passes 1 MiB or isn't JSON.
pub(crate) fn probe(path: &Path) -> Result<Probe, ConvertError> {
    let report_path = Path::new(SCRATCH).join(REPORT_FILE);
    let exit = Tool::new(FFPROBE)
        .args(FFPROBE_INPUT)
        .args(SHOW_ENTRIES)
        .args([path])
        .stdout_to(&report_path)?
        .run(FFPROBE_LIMIT)?;
    if !exit.success {
        return Err(failed(exit.stderr));
    }
    let report = read_capped(&report_path, REPORT_LIMIT)?;
    let report: Report = serde_json::from_slice(&report).map_err(failed)?;
    Ok(report.into())
}

/// Whether a browser plays the source as it is: a video as MP4 with H.264 and AAC, or WebM with VP9 and Opus;
/// audio as MP3, AAC in MP4, or PCM in WAV. `head` holds the source's first bytes, where a WebM names its DocType.
pub(crate) fn plays_from_source(probe: &Probe, file_kind: FileKind, head: &[u8]) -> bool {
    match file_kind {
        FileKind::Audio => audio_plays(probe),
        FileKind::Video => video_plays(probe, head),
        _ => false,
    }
}

const AAC: &str = "aac";
const AUDIO_STREAM: &str = "audio";
const BROWSER_PIXEL_FORMATS: [&str; 2] = ["yuv420p", "yuvj420p"];
const FFPROBE: &str = "/usr/bin/ffprobe";
const FFPROBE_LIMIT: Duration = Duration::from_secs(10);
// ffprobe writes each disposition as 0 or 1.
const FLAG_SET: u8 = 1;
const H264: &str = "h264";
const MATROSKA: &str = "matroska";
const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
const MOV: &str = "mov";
const MP3: &str = "mp3";
const OPUS: &str = "opus";
const QUICKTIME_BRAND: &str = "qt  ";
const REPORT_FILE: &str = "probe.json";
// About 6,000 streams at 165 bytes each, far more than any real file carries.
const REPORT_LIMIT: u64 = 1 << 20;
const SHOW_ENTRIES: [&str; 4] = [
    "-show_entries",
    "format=format_name,duration:format_tags=major_brand\
     :stream=codec_type,codec_name,pix_fmt:stream_disposition=attached_pic",
    "-of",
    "json",
];
const VIDEO_STREAM: &str = "video";
const VP9: &str = "vp9";
const WAV: &str = "wav";
const WAV_CODECS: [&str; 5] = ["pcm_u8", "pcm_s16le", "pcm_s24le", "pcm_s32le", "pcm_f32le"];
// The EBML DocType element: its ID, a length of 4, then `webm`; a Matroska file names `matroska` here.
const WEBM_DOCTYPE: &[u8] = b"\x42\x82\x84webm";

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Report {
    format: ReportFormat,
    #[serde(default)]
    streams: Vec<ReportStream>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReportFormat {
    format_name: String,
    duration: Option<String>,
    #[serde(default)]
    tags: FormatTags,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FormatTags {
    major_brand: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReportStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    pix_fmt: Option<String>,
    #[serde(default)]
    disposition: Disposition,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Disposition {
    #[serde(default)]
    attached_pic: u8,
}

impl From<Report> for Probe {
    fn from(report: Report) -> Self {
        let (mut video, mut audio) = (Vec::new(), Vec::new());
        for stream in report.streams {
            let codec = stream.codec_name.unwrap_or_default();
            match stream.codec_type.as_deref() {
                Some(AUDIO_STREAM) => audio.push(codec),
                Some(VIDEO_STREAM) if stream.disposition.attached_pic != FLAG_SET => {
                    video.push(
                        VideoStream::builder()
                            .codec(codec)
                            .pix_fmt(stream.pix_fmt)
                            .build(),
                    );
                }
                _ => {}
            }
        }
        Self::builder()
            .format_name(report.format.format_name)
            .major_brand(report.format.tags.major_brand)
            .duration_ms(report.format.duration.as_deref().and_then(milliseconds))
            .video(video)
            .audio(audio)
            .build()
    }
}

fn milliseconds(seconds: &str) -> Option<u64> {
    let seconds: f64 = seconds.parse().ok()?;
    // The cast saturates, and only a finite, non-negative duration reaches it.
    (seconds.is_finite() && seconds >= 0.0)
        .then(|| (seconds * MILLISECONDS_PER_SECOND).round() as u64)
}

fn video_plays(probe: &Probe, head: &[u8]) -> bool {
    let mp4 = in_mp4(probe)
        && only_codecs(probe, H264, AAC)
        && probe.video.iter().all(|stream| {
            stream
                .pix_fmt
                .as_deref()
                .is_some_and(|format| BROWSER_PIXEL_FORMATS.contains(&format))
        });
    let webm =
        demuxed_by(probe, MATROSKA) && holds(head, WEBM_DOCTYPE) && only_codecs(probe, VP9, OPUS);
    !probe.video.is_empty() && (mp4 || webm)
}

fn audio_plays(probe: &Probe) -> bool {
    let all_audio_in = |codecs: &[&str]| {
        !probe.audio.is_empty()
            && probe
                .audio
                .iter()
                .all(|codec| codecs.contains(&codec.as_str()))
    };
    (demuxed_by(probe, MP3) && all_audio_in(&[MP3]))
        || (in_mp4(probe) && all_audio_in(&[AAC]))
        || (demuxed_by(probe, WAV) && all_audio_in(&WAV_CODECS))
}

fn only_codecs(probe: &Probe, video: &str, audio: &str) -> bool {
    probe.video.iter().all(|stream| stream.codec == video)
        && probe.audio.iter().all(|codec| codec == audio)
}

/// The `mov` demuxer reads MP4 and QuickTime alike; a major brand other than QuickTime's makes it MP4.
fn in_mp4(probe: &Probe) -> bool {
    demuxed_by(probe, MOV)
        && probe
            .major_brand
            .as_deref()
            .is_some_and(|brand| brand != QUICKTIME_BRAND)
}

fn demuxed_by(probe: &Probe, demuxer: &str) -> bool {
    probe.format_name.split(',').any(|name| name == demuxer)
}

fn holds(head: &[u8], bytes: &[u8]) -> bool {
    head.windows(bytes.len()).any(|window| window == bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Case = (&'static str, Probed, FileKind, &'static [u8], bool);
    type Probed = (
        &'static str,
        Option<&'static str>,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
    );

    const CASES: [Case; 23] = [
        (
            "mp4 with H.264 and AAC",
            (MOV_FAMILY, Some("isom"), &[H264_STREAM], &["aac"]),
            FileKind::Video,
            MP4_HEAD,
            true,
        ),
        (
            "mp4 with full-range H.264",
            (MOV_FAMILY, Some("isom"), &[("h264", "yuvj420p")], &["aac"]),
            FileKind::Video,
            MP4_HEAD,
            true,
        ),
        (
            "QuickTime movie with H.264 and AAC",
            (MOV_FAMILY, Some("qt  "), &[H264_STREAM], &["aac"]),
            FileKind::Video,
            MOV_HEAD,
            false,
        ),
        (
            "mov family without a major brand",
            (MOV_FAMILY, None, &[H264_STREAM], &["aac"]),
            FileKind::Video,
            b"",
            false,
        ),
        (
            "mp4 with 10-bit H.264",
            (
                MOV_FAMILY,
                Some("isom"),
                &[("h264", "yuv420p10le")],
                &["aac"],
            ),
            FileKind::Video,
            MP4_HEAD,
            false,
        ),
        (
            "mp4 with HEVC",
            (MOV_FAMILY, Some("isom"), &[("hevc", "yuv420p")], &["aac"]),
            FileKind::Video,
            MP4_HEAD,
            false,
        ),
        (
            "mp4 with AV1",
            (MOV_FAMILY, Some("isom"), &[("av1", "yuv420p")], &["aac"]),
            FileKind::Video,
            MP4_HEAD,
            false,
        ),
        (
            "mp4 with H.264 and MP3",
            (MOV_FAMILY, Some("isom"), &[H264_STREAM], &["mp3"]),
            FileKind::Video,
            MP4_HEAD,
            false,
        ),
        (
            "silent mp4 with H.264",
            (MOV_FAMILY, Some("isom"), &[H264_STREAM], &[]),
            FileKind::Video,
            MP4_HEAD,
            true,
        ),
        (
            "video file with AAC and no video stream",
            (MOV_FAMILY, Some("isom"), &[], &["aac"]),
            FileKind::Video,
            MP4_HEAD,
            false,
        ),
        (
            "WebM with VP9 and Opus",
            (MATROSKA_FAMILY, None, &[VP9_STREAM], &["opus"]),
            FileKind::Video,
            WEBM_HEAD,
            true,
        ),
        (
            "Matroska with VP9 and Opus",
            (MATROSKA_FAMILY, None, &[VP9_STREAM], &["opus"]),
            FileKind::Video,
            MATROSKA_HEAD,
            false,
        ),
        (
            "WebM with VP8 and Vorbis",
            (MATROSKA_FAMILY, None, &[("vp8", "yuv420p")], &["vorbis"]),
            FileKind::Video,
            WEBM_HEAD,
            false,
        ),
        (
            "mp4 whose head holds WebM's DocType, with VP9 and Opus",
            (MOV_FAMILY, Some("isom"), &[VP9_STREAM], &["opus"]),
            FileKind::Video,
            MP4_WITH_WEBM_BYTES_HEAD,
            false,
        ),
        (
            "MP3",
            ("mp3", None, &[], &["mp3"]),
            FileKind::Audio,
            b"ID3",
            true,
        ),
        (
            "m4a with AAC",
            (MOV_FAMILY, Some("M4A "), &[], &["aac"]),
            FileKind::Audio,
            M4A_HEAD,
            true,
        ),
        (
            "QuickTime audio with AAC",
            (MOV_FAMILY, Some("qt  "), &[], &["aac"]),
            FileKind::Audio,
            MOV_HEAD,
            false,
        ),
        (
            "m4a without an audio stream",
            (MOV_FAMILY, Some("M4A "), &[], &[]),
            FileKind::Audio,
            M4A_HEAD,
            false,
        ),
        (
            "WAV with 16-bit PCM",
            ("wav", None, &[], &["pcm_s16le"]),
            FileKind::Audio,
            b"RIFF",
            true,
        ),
        (
            "WAV with ADPCM",
            ("wav", None, &[], &["adpcm_ms"]),
            FileKind::Audio,
            b"RIFF",
            false,
        ),
        (
            "FLAC",
            ("flac", None, &[], &["flac"]),
            FileKind::Audio,
            b"fLaC",
            false,
        ),
        (
            "Ogg with Opus",
            ("ogg", None, &[], &["opus"]),
            FileKind::Audio,
            b"OggS",
            false,
        ),
        (
            "m4a with AAC and a video stream, as a cover picture would be",
            (MOV_FAMILY, Some("M4A "), &[("mjpeg", "yuvj420p")], &["aac"]),
            FileKind::Audio,
            M4A_HEAD,
            true,
        ),
    ];
    const H264_STREAM: (&str, &str) = ("h264", "yuv420p");
    const M4A_HEAD: &[u8] = b"\0\0\0\x1cftypM4A \0\0\x02\0";
    const MATROSKA_FAMILY: &str = "matroska,webm";
    const MATROSKA_HEAD: &[u8] =
        b"\x1a\x45\xdf\xa3\xa3\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\
        \x42\xf3\x81\x08\x42\x82\x88matroska\x42\x87\x81\x04\x42\x85\x81\x02";
    const MOV_FAMILY: &str = "mov,mp4,m4a,3gp,3g2,mj2";
    const MOV_HEAD: &[u8] = b"\0\0\0\x14ftypqt  \0\0\x02\0";
    const MP4_HEAD: &[u8] = b"\0\0\0\x20ftypisom\0\0\x02\0";
    const MP4_WITH_WEBM_BYTES_HEAD: &[u8] = b"\0\0\0\x1cftypisom\0\0\x02\0\x42\x82\x84webm";
    const VP9_STREAM: (&str, &str) = ("vp9", "yuv420p");
    const WEBM_HEAD: &[u8] =
        b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\
        \x42\xf3\x81\x08\x42\x82\x84webm\x42\x87\x81\x04\x42\x85\x81\x02";

    #[test]
    fn plays_from_source_accepts_only_browser_formats() {
        for (case, probed, file_kind, head, expected) in CASES {
            assert_eq!(
                plays_from_source(&probe_of(probed), file_kind, head),
                expected,
                "{case}"
            );
        }
    }

    fn probe_of((format_name, major_brand, video, audio): Probed) -> Probe {
        let video = video.iter().map(|&(codec, pix_fmt)| {
            VideoStream::builder()
                .codec(codec)
                .pix_fmt(pix_fmt.to_owned())
                .build()
        });
        Probe::builder()
            .format_name(format_name)
            .major_brand(major_brand.map(str::to_owned))
            .duration_ms(None::<u64>)
            .video(video.collect::<Vec<_>>())
            .audio(
                audio
                    .iter()
                    .map(|&codec| codec.to_owned())
                    .collect::<Vec<_>>(),
            )
            .build()
    }
}
