use lorebay_messages::{Value, message};
use lorebay_renderer::{FileKind, PreviewKind, RenditionKind};

use super::super::file_scan::{classify_file_kind, format_decimal_mb};
use crate::messages;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PreviewFileKind {
    Archive,
    Audio,
    Code,
    Csv,
    Document,
    Image,
    Json,
    Markdown,
    Page,
    Pdf,
    PlainText,
    Slides,
    Spreadsheet,
    Svg,
    Video,
}

pub(super) enum Planned {
    Failed(Reason),
    Jobs(PreviewFileKind, Vec<RenditionKind>),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Reason {
    Failed,
    NoPreview,
    OverLimit,
    PasswordProtected,
    SourceTooLarge,
}

impl PreviewFileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Audio => "audio",
            Self::Code => "code",
            Self::Csv => "csv",
            Self::Document => "document",
            Self::Image => "image",
            Self::Json => "json",
            Self::Markdown => "markdown",
            Self::Page => "page",
            Self::Pdf => "pdf",
            Self::PlainText => "plain_text",
            Self::Slides => "slides",
            Self::Spreadsheet => "spreadsheet",
            Self::Svg => "svg",
            Self::Video => "video",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "archive" => Self::Archive,
            "audio" => Self::Audio,
            "code" => Self::Code,
            "csv" => Self::Csv,
            "document" => Self::Document,
            "image" => Self::Image,
            "json" => Self::Json,
            "markdown" => Self::Markdown,
            "page" => Self::Page,
            "pdf" => Self::Pdf,
            "plain_text" => Self::PlainText,
            "slides" => Self::Slides,
            "spreadsheet" => Self::Spreadsheet,
            "svg" => Self::Svg,
            "video" => Self::Video,
            _ => return None,
        })
    }
}

impl Reason {
    /// A failed job's stored reason; a job stores `no_preview` only for a source past the renderer's limit.
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Failed, Self::PasswordProtected, Self::SourceTooLarge]
            .into_iter()
            .find(|reason| reason.code() == value)
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::NoPreview | Self::SourceTooLarge => "no_preview",
            Self::OverLimit => "over_limit",
            Self::PasswordProtected => "password_protected",
        }
    }

    pub fn detail(&self, size: u64, largest: u64) -> String {
        match self {
            Self::Failed | Self::PasswordProtected => "preview failed".into(),
            Self::NoPreview => "no preview for this kind".into(),
            Self::SourceTooLarge => "too large to preview".into(),
            Self::OverLimit => message!(
                messages,
                "file-preview-over-limit",
                size = Value::Text(format_decimal_mb(size)),
                limit = Value::Size(largest)
            )
            .english(),
        }
    }
}

/// The renditions of a file, none for one larger than `largest`.
pub(super) fn plan(
    name: &str,
    (size, largest): (u64, u64),
    renderer: &[PreviewKind],
    scanned: bool,
) -> Planned {
    if size > largest {
        return Planned::Failed(Reason::OverLimit);
    }
    let Some(kind) = file_kind(name) else {
        return Planned::Failed(Reason::NoPreview);
    };
    let mut kinds = renditions(kind, renderer);
    // A renderer's text of an unscanned file would show its hidden passages unmarked.
    if !scanned && renderer_kind(kind).is_some() {
        kinds.retain(|&rendition| rendition != RenditionKind::Text);
    }
    if kinds.is_empty() {
        Planned::Failed(Reason::NoPreview)
    } else {
        Planned::Jobs(kind, kinds)
    }
}

pub(super) fn takes_rendition(name: &str, renderer: &[PreviewKind]) -> bool {
    let Some(kind) = file_kind(name) else {
        return false;
    };
    renditions(kind, renderer).iter().any(|rendition| {
        matches!(
            rendition,
            RenditionKind::Still
                | RenditionKind::Display
                | RenditionKind::Pages
                | RenditionKind::Sprite
        )
    })
}

pub(super) fn takes_media(name: &str, renderer: &[PreviewKind]) -> bool {
    file_kind(name)
        .is_some_and(|kind| renditions(kind, renderer).contains(&RenditionKind::Playable))
}

pub(super) fn takes_frame(name: &str, renderer: &[PreviewKind]) -> bool {
    let Some(kind) = file_kind(name) else {
        return false;
    };
    kind == PreviewFileKind::Svg || renditions(kind, renderer).contains(&RenditionKind::Scriptless)
}

pub(super) fn live_media_type(name: &str) -> Option<&'static str> {
    match file_kind(name)? {
        PreviewFileKind::Page => Some("text/html"),
        PreviewFileKind::Svg => Some("image/svg+xml"),
        _ => None,
    }
}

pub(crate) fn rendition_name(kind: RenditionKind) -> &'static str {
    match kind {
        RenditionKind::Display => "display",
        RenditionKind::Extract => "extract",
        RenditionKind::Listing => "listing",
        RenditionKind::Pages => "pages",
        RenditionKind::Playable => "playable",
        RenditionKind::Scriptless => "scriptless",
        RenditionKind::Sprite => "sprite",
        RenditionKind::Still => "still",
        RenditionKind::Text => "text",
    }
}

/// The lowercased text after the last dot of the file's base name, or nothing.
pub(super) fn extension(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The renderer kind and file kind a file of `kind` is sent as; `None` for a kind the server converts.
pub(super) fn renderer_kind(kind: PreviewFileKind) -> Option<(PreviewKind, FileKind)> {
    use PreviewFileKind::*;
    Some(match kind {
        Archive => (PreviewKind::Archive, FileKind::Archive),
        Audio => (PreviewKind::Media, FileKind::Audio),
        Document => (PreviewKind::Office, FileKind::Document),
        Page => (PreviewKind::Page, FileKind::Page),
        Pdf => (PreviewKind::Pdf, FileKind::Pdf),
        Slides => (PreviewKind::Office, FileKind::Slides),
        Spreadsheet => (PreviewKind::Office, FileKind::Spreadsheet),
        Video => (PreviewKind::Media, FileKind::Video),
        Code | Csv | Image | Json | Markdown | PlainText | Svg => return None,
    })
}

/// The job pairs the renderer's `offered` kinds make, from [`renditions`].
pub(super) fn renderer_pairs(offered: &[PreviewKind]) -> Vec<(&'static str, &'static str)> {
    use PreviewFileKind::*;
    [
        Archive,
        Audio,
        Document,
        Page,
        Pdf,
        Slides,
        Spreadsheet,
        Video,
    ]
    .into_iter()
    .flat_map(|kind| {
        renditions(kind, offered)
            .into_iter()
            .map(move |rendition| (kind.as_str(), rendition_name(rendition)))
    })
    .collect()
}

/// The content type of a file that plays as it is, among the five formats the renderer marks so.
pub(super) fn source_media_type(name: &str) -> &'static str {
    match (file_kind(name), extension(name).as_str()) {
        (Some(PreviewFileKind::Audio), "m4a") => "audio/mp4",
        (Some(PreviewFileKind::Audio), "wav") => "audio/wav",
        (Some(PreviewFileKind::Audio), _) => "audio/mpeg",
        (_, "webm") => "video/webm",
        _ => "video/mp4",
    }
}

pub(in crate::domain) fn file_kind(name: &str) -> Option<PreviewFileKind> {
    use PreviewFileKind::*;
    Some(match extension(name).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Image,
        "svg" => Svg,
        "md" | "markdown" => Markdown,
        "txt" | "log" => PlainText,
        "json" => Json,
        "csv" => Csv,
        "pdf" => Pdf,
        "doc" | "docx" | "odt" | "fodt" | "rtf" => Document,
        "ppt" | "pptx" | "odp" | "fodp" => Slides,
        "xls" | "xlsx" | "ods" | "fods" => Spreadsheet,
        "mp4" | "webm" | "mov" | "mkv" => Video,
        "mp3" | "m4a" | "wav" | "ogg" | "flac" => Audio,
        "html" | "htm" => Page,
        "zip" | "tar" | "tgz" | "gz" | "7z" => Archive,
        _ if classify_file_kind(name) == "code" => Code,
        _ => return None,
    })
}

pub(super) fn renditions(kind: PreviewFileKind, renderer: &[PreviewKind]) -> Vec<RenditionKind> {
    use PreviewFileKind::*;
    use RenditionKind::{Display, Listing, Pages, Playable, Scriptless, Sprite, Still, Text};
    let kinds: &[RenditionKind] = match kind {
        Image | Svg => &[Still, Display],
        Markdown | PlainText | Code | Json => &[Still, Text],
        Csv => &[Text],
        Pdf => &[Still, Pages],
        Document | Slides => &[Still, Pages, Text],
        Spreadsheet => &[Text],
        Video => &[Still, Sprite, Playable],
        Page => &[Still, Scriptless],
        Archive => &[Listing],
        Audio => &[Playable],
    };
    let required = renderer_kind(kind).map(|(required, _)| required);
    if required.is_some_and(|required| !renderer.contains(&required)) {
        Vec::new()
    } else {
        kinds.to_vec()
    }
}
