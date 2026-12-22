use lorebay_renderer::{PreviewKind, RenditionKind};

use super::super::file_scan::{classify_file_kind, decimal_mb_tenths};

pub const PREVIEW_SIZE_LIMIT: u64 = 40_000_000;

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

pub(super) enum Reason {
    Failed,
    NoPreview,
    OverLimit,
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
    /// A failed job's stored reason.
    pub fn parse(value: &str) -> Option<Self> {
        (value == Self::Failed.code()).then_some(Self::Failed)
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::NoPreview => "no_preview",
            Self::OverLimit => "over_limit",
        }
    }

    pub fn detail(&self, size: u64) -> String {
        match self {
            Self::Failed => "preview failed".into(),
            Self::NoPreview => "no preview for this kind".into(),
            Self::OverLimit => {
                let tenths = decimal_mb_tenths(size);
                let mb = if tenths.is_multiple_of(10) {
                    (tenths / 10).to_string()
                } else {
                    format!("{}.{}", tenths / 10, tenths % 10)
                };
                format!("{mb} MB; previews stop at 40 MB")
            }
        }
    }
}

pub(super) fn plan(name: &str, size: u64, renderer: &[PreviewKind]) -> Planned {
    if size > PREVIEW_SIZE_LIMIT {
        return Planned::Failed(Reason::OverLimit);
    }
    let Some(kind) = file_kind(name) else {
        return Planned::Failed(Reason::NoPreview);
    };
    let kinds = renditions(kind, renderer);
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

fn file_kind(name: &str) -> Option<PreviewFileKind> {
    use PreviewFileKind::*;
    let base = name.rsplit('/').next().unwrap_or(name);
    let extension = base
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    Some(match extension.as_str() {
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

fn renditions(kind: PreviewFileKind, renderer: &[PreviewKind]) -> Vec<RenditionKind> {
    use PreviewFileKind::*;
    use RenditionKind::{Display, Listing, Pages, Sprite, Still, Text};
    let (required, kinds): (Option<PreviewKind>, &[RenditionKind]) = match kind {
        Image | Svg => (None, &[Still, Display]),
        Markdown | PlainText | Code | Json => (None, &[Still, Text]),
        Csv => (None, &[Text]),
        Pdf => (Some(PreviewKind::Pdf), &[Still, Pages]),
        Document | Slides => (Some(PreviewKind::Office), &[Still, Pages, Text]),
        Spreadsheet => (Some(PreviewKind::Office), &[Text]),
        Video => (Some(PreviewKind::Media), &[Still, Sprite]),
        Page => (Some(PreviewKind::Page), &[Still]),
        Archive => (Some(PreviewKind::Archive), &[Listing]),
        Audio => (Some(PreviewKind::Media), &[]),
    };
    if required.is_some_and(|required| !renderer.contains(&required)) {
        Vec::new()
    } else {
        kinds.to_vec()
    }
}
