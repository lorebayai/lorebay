use std::borrow::Cow;
use std::collections::BTreeMap;
use std::slice;

use encoding_rs::{BIG5, EUC_JP, EUC_KR, Encoding as Charset, GB18030, SHIFT_JIS, UTF_16BE};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Encoding, Object, ObjectId};
use lorebay_types::{TextHiddenKind, TextHiddenRun, character_hidden_runs};

use super::{Gap, PdfPage, TEXT_UNREADABLE, Verdict, has_non_whitespace, strip_hidden};
use crate::text_safety::find_first_secret;

pub(super) struct Reading {
    pub(super) raw: String,
    pub(super) page: PdfPage,
    pub(super) projection_has_secret: bool,
}

pub(super) fn read_page(
    document: &Document,
    page_id: ObjectId,
    limit: usize,
) -> Result<Option<Reading>, Verdict> {
    let resources = page_resources(document, page_id).ok_or(TEXT_UNREADABLE)?;
    let Some(fonts) = resources
        .and_then(|dict| dict.get_deref(b"Font", document).ok())
        .and_then(|object| object.as_dict().ok())
    else {
        return Ok(None);
    };
    let fonts: BTreeMap<_, _> = fonts
        .iter()
        .filter_map(|(name, obj)| {
            let (_, font) = document.dereference(obj).ok()?;
            Some((name.as_slice(), font.as_dict().ok()?))
        })
        .collect();
    let legacy: BTreeMap<_, _> = fonts
        .iter()
        .filter_map(|(&name, dict)| {
            let cmap = declared_cmap(document, dict)?;
            matches!(
                dict.get_font_encoding_with_limit(document, limit),
                Ok(Encoding::SimpleEncoding(_))
            )
            .then_some((name, cmap))
        })
        .collect();
    if legacy.is_empty() {
        return Ok(None);
    }
    let bytes = document
        .get_page_content_with_limit(page_id, limit)
        .map_err(|_| TEXT_UNREADABLE)?;
    if !shows_legacy(&bytes, &legacy) {
        return Ok(None);
    }
    let content = strict_content(document, page_id, limit).ok_or(TEXT_UNREADABLE)?;
    check_graphics(document, resources, &content.operations).ok_or(TEXT_UNREADABLE)?;
    let fonts = fonts
        .iter()
        .map(|(&name, dictionary)| {
            let reader = match legacy.get(name) {
                Some(cmap) => {
                    cmap.check_collection(document, dictionary)?;
                    Font::Legacy(*cmap)
                }
                None => Font::pdf(document, dictionary, limit)?,
            };
            Some((name, reader))
        })
        .collect::<Option<BTreeMap<_, _>>>()
        .ok_or(TEXT_UNREADABLE)?;
    read_operations(&content.operations, &fonts, limit)
        .map(Some)
        .ok_or(TEXT_UNREADABLE)
}

pub(super) fn check_other_page_graphics(
    document: &Document,
    page_id: ObjectId,
    limit: usize,
) -> Option<()> {
    let content = strict_content(document, page_id, limit)?;
    check_graphics(
        document,
        page_resources(document, page_id)?,
        &content.operations,
    )
}

fn check_secrets(raw: &str, page: &PdfPage, array_spaces: &[(usize, usize)]) -> bool {
    let mut hidden = page.hidden_runs.clone();
    hidden.extend(character_hidden_runs(&page.text));
    if has_secret_at_script_boundary(raw)
        || has_secret_at_script_boundary(&page.text)
        || projection_has_secret(&page.text, &hidden)
    {
        return true;
    }
    if array_spaces.is_empty() {
        return false;
    }
    // Array-end spaces keep word boundaries in the displayed text but can also split a key.
    let raw_spaces: Vec<_> = array_spaces
        .iter()
        .map(|&(raw, _)| array_space(raw))
        .collect();
    hidden.extend(
        array_spaces
            .iter()
            .map(|&(_, visible)| array_space(visible)),
    );
    projection_has_secret(raw, &raw_spaces) || projection_has_secret(&page.text, &hidden)
}

fn projection_has_secret(text: &str, omitted: &[TextHiddenRun]) -> bool {
    strip_hidden(text, omitted).is_some_and(|(text, _)| {
        find_first_secret(&text).is_some() || has_secret_at_script_boundary(&text)
    })
}

fn array_space(offset: usize) -> TextHiddenRun {
    TextHiddenRun {
        start: offset as u64,
        end: offset as u64 + 1,
        kind: TextHiddenKind::HiddenStyle,
    }
}

fn has_secret_at_script_boundary(text: &str) -> bool {
    fn boundary(left: char, right: char) -> bool {
        !left.is_ascii()
            && left.is_alphanumeric()
            && (right.is_ascii_alphanumeric() || right == '_')
    }

    if !text
        .chars()
        .zip(text.chars().skip(1))
        .any(|(left, right)| boundary(left, right) || boundary(right, left))
    {
        return false;
    }
    let mut chars = text.chars().peekable();
    let mut previous = None;
    let mut separated = String::with_capacity(text.len());
    // A non-word, non-space stand-in exposes ASCII word boundaries without splitting values.
    while let Some(ch) = chars.next() {
        separated.push(
            if previous.is_some_and(|prev| boundary(ch, prev))
                || chars.peek().is_some_and(|&next| boundary(ch, next))
            {
                '·'
            } else {
                ch
            },
        );
        previous = Some(ch);
    }
    find_first_secret(&separated).is_some()
}

fn declared_cmap<'a>(document: &'a Document, dict: &'a Dictionary) -> Option<CMap<'a>> {
    if !type0(dict) {
        return None;
    }
    let name = dict.get_deref(b"Encoding", document).ok()?.as_name().ok()?;
    CMap::from_name(name)
}

fn type0(dict: &Dictionary) -> bool {
    matches!(dict.get(b"Subtype").and_then(Object::as_name), Ok(b"Type0"))
}

fn shows_legacy(bytes: &[u8], legacy: &BTreeMap<&[u8], CMap<'_>>) -> bool {
    let mut current = false;
    let mut stack = Vec::new();
    Content::decode_iter(bytes).map_while(Result::ok).any(|op| {
        match op.operator.as_str() {
            "q" => stack.push(current),
            "Q" => current = stack.pop().unwrap_or(false),
            "Tf" => current = font_name(&op).is_some_and(|name| legacy.contains_key(name)),
            "Tj" | "TJ" | "'" | "\"" if current => return true,
            _ => {}
        }
        false
    })
}

fn strict_content(
    document: &Document,
    page_id: ObjectId,
    limit: usize,
) -> Option<Content<Vec<Operation>>> {
    let page = document.get_dictionary(page_id).ok()?;
    let Ok(contents) = page.get(b"Contents") else {
        return Some(Content {
            operations: Vec::new(),
        });
    };
    let (_, contents) = document.dereference(contents).ok()?;
    let mut bytes = Vec::new();
    let streams = contents
        .as_array()
        .map_or_else(|_| slice::from_ref(contents), Vec::as_slice);
    for stream in streams {
        let (_, object) = document.dereference(stream).ok()?;
        let stream = object.as_stream().ok()?;
        if stream.dict.has(b"Filter") {
            stream.filters().ok()?;
        }
        let remaining = limit.checked_sub(bytes.len())?;
        bytes.extend(stream.get_plain_content_with_limit(remaining).ok()?);
        if bytes.len() == limit {
            return None;
        }
        bytes.push(b'\n');
    }
    Content::decode_strict(&bytes).ok()
}

fn page_resources(document: &Document, page: ObjectId) -> Option<Option<&Dictionary>> {
    let (inline, refs) = document.get_page_resources(page).ok()?;
    if let (None, Some(&id)) = (inline, refs.first()) {
        return Some(Some(document.get_dictionary(id).ok()?));
    }
    Some(inline)
}

fn graphics_resource<'a>(
    document: &'a Document,
    resources: Option<&'a Dictionary>,
    group: &[u8],
    op: &Operation,
) -> Option<&'a Object> {
    resources?
        .get_deref(group, document)
        .ok()?
        .as_dict()
        .ok()?
        .get_deref(font_name(op)?, document)
        .ok()
}

fn check_graphics(
    document: &Document,
    resources: Option<&Dictionary>,
    ops: &[Operation],
) -> Option<()> {
    for op in ops {
        match op.operator.as_str() {
            "Do" => {
                // Invoked forms can contain text the page's text operators never show.
                let stream = graphics_resource(document, resources, b"XObject", op)?
                    .as_stream()
                    .ok()?;
                if !matches!(
                    stream
                        .dict
                        .get_deref(b"Subtype", document)
                        .and_then(Object::as_name),
                    Ok(b"Image")
                ) {
                    return None;
                }
            }
            "gs" => {
                let state = graphics_resource(document, resources, b"ExtGState", op)?
                    .as_dict()
                    .ok()?;
                if state.has(b"Font")
                    || state
                        .get(b"SMask")
                        .is_ok_and(|mask| !matches!(mask.as_name(), Ok(b"None")))
                {
                    return None;
                }
            }
            _ => {}
        }
    }
    Some(())
}

fn font_name(op: &Operation) -> Option<&[u8]> {
    op.operands.first()?.as_name().ok()
}

#[derive(Clone, Copy, Debug)]
struct CMap<'a> {
    stem: &'a [u8],
    charset: &'static Charset,
}

impl<'a> CMap<'a> {
    fn from_name(name: &'a [u8]) -> Option<Self> {
        if name == b"83pv-RKSJ-V" {
            return None;
        }
        let stem = name
            .strip_suffix(b"-H")
            .or_else(|| name.strip_suffix(b"-V"))?;
        let charset = match stem {
            b"GB-EUC" | b"GBpc-EUC" | b"GBK-EUC" | b"GBKp-EUC" | b"GBK2K" => GB18030,
            b"B5pc" | b"ETen-B5" | b"ETenms-B5" | b"HKscs-B5" => BIG5,
            b"90ms-RKSJ" | b"90msp-RKSJ" | b"90pv-RKSJ" | b"83pv-RKSJ" | b"Ext-RKSJ"
            | b"Add-RKSJ" => SHIFT_JIS,
            b"EUC" => EUC_JP,
            b"KSC-EUC" | b"KSCms-UHC" | b"KSCms-UHC-HW" | b"KSCpc-EUC" => EUC_KR,
            _ => return None,
        };
        Some(Self { stem, charset })
    }

    fn check_collection(self, document: &Document, font: &Dictionary) -> Option<()> {
        let [descendant] = font
            .get_deref(b"DescendantFonts", document)
            .ok()?
            .as_array()
            .ok()?
            .as_slice()
        else {
            return None;
        };
        let (_, descendant) = document.dereference(descendant).ok()?;
        let system = descendant
            .as_dict()
            .ok()?
            .get_deref(b"CIDSystemInfo", document)
            .ok()?
            .as_dict()
            .ok()?;
        let expected: &[u8] = if self.charset == GB18030 {
            b"GB1"
        } else if self.charset == BIG5 {
            b"CNS1"
        } else if self.charset == EUC_KR {
            b"Korea1"
        } else {
            b"Japan1"
        };
        let registry = system
            .get_deref(b"Registry", document)
            .ok()?
            .as_str()
            .ok()?;
        let ordering = system
            .get_deref(b"Ordering", document)
            .ok()?
            .as_str()
            .ok()?;
        (registry == b"Adobe" && ordering == expected).then_some(())
    }

    fn code(self, bytes: &[u8]) -> Option<(usize, Cow<'_, str>)> {
        let len = match bytes {
            [b' '..=b'~', ..] => 1,
            [0xA1..=0xDF, ..] if self.charset == SHIFT_JIS => 1,
            [0x82, b'0'..=b'4', 0x81..=0xFE, b'0'..=b'9', ..] if self.stem == b"GBK2K" => 4,
            [lead, trail, ..] if self.accepts_pair(*lead, *trail) => 2,
            _ => return None,
        };
        let code = &bytes[..len];
        let text = match code {
            b"$" if matches!(self.stem, b"GB-EUC" | b"GBK-EUC") => "¥",
            b"\\" | b"|" | b"~" if self.charset == SHIFT_JIS || self.charset == EUC_JP => {
                return None;
            }
            _ => {
                // One legacy character can expand to several Unicode characters.
                let text = self
                    .charset
                    .decode_without_bom_handling_and_without_replacement(code)?;
                return valid_legacy(&text).then_some((len, text));
            }
        };
        Some((len, Cow::Borrowed(text)))
    }

    fn accepts_pair(self, lead: u8, trail: u8) -> bool {
        let code = u16::from_be_bytes([lead, trail]);
        let euc = matches!(trail, 0xA1..=0xFE);
        // These are the shared mappings, verified against the predefined CMaps in Table 118.
        match self.stem {
            b"GB-EUC" | b"GBpc-EUC" => {
                euc && matches!(lead, 0xA1..=0xA9 | 0xB0..=0xF7)
                    && !matches!(code, 0xA1AC | 0xA2A1..=0xA2AA | 0xA2E3 | 0xA8E7)
            }
            b"GBK-EUC" | b"GBKp-EUC" | b"GBK2K" => {
                let vertical_variants = matches!(lead, 0xA4 | 0xA5) && euc || code == 0xA960;
                matches!(lead, 0x81..=0xFE)
                    && matches!(trail, 0x40..=0x7E | 0x80..=0xFE)
                    && !matches!(code, 0xA1AC | 0xA2E3 | 0xA3A0 | 0xA8E7)
                    && !(self.stem == b"GBK2K" && vertical_variants)
            }
            b"B5pc" | b"ETen-B5" | b"ETenms-B5" | b"HKscs-B5" => {
                let base = matches!(lead, 0xA1 | 0xA4..=0xC5 | 0xC9..=0xF8);
                let hkscs = self.stem == b"HKscs-B5"
                    && matches!(lead, 0x87..=0xA0 | 0xF9..=0xFE)
                    && !matches!(
                        code,
                        0x8862 | 0x8864 | 0x88A3 | 0x88A5 | 0x8BC0 | 0x90C4 | 0xF9FA
                            ..=0xF9FD | 0xFBF4 | 0xFBFD | 0xFCD3 | 0xFEC1
                    );
                (base || hkscs)
                    && matches!(trail, 0x40..=0x7E | 0xA1..=0xFE)
                    && !matches!(code, 0xA156 | 0xA15A | 0xA1E3 | 0xA1FE)
            }
            b"Ext-RKSJ" | b"Add-RKSJ" => matches!(code, 0x8140..=0x8160 | 0x824F..=0x8396),
            b"90ms-RKSJ" | b"90msp-RKSJ" | b"90pv-RKSJ" | b"83pv-RKSJ" => {
                matches!(lead, 0x81..=0x84 | 0x88..=0x9F | 0xE0..=0xEA)
                    && !matches!(code, 0x8161 | 0x8165..=0x8168 | 0x81AC)
            }
            b"EUC" => {
                (euc && matches!(lead, 0xA1..=0xAC | 0xAE..=0xF4)
                    && !matches!(code, 0xA1C2 | 0xA1C6..=0xA1C9))
                    || matches!(code, 0x8EA1..=0x8EDF)
            }
            _ => {
                let excluded = matches!(code, 0xA1A6 | 0xA1A9..=0xA1AB | 0xA1AD | 0xA1EC..=0xA1ED
                    | 0xA2A6 | 0xA2B0 | 0xA2C1 | 0xA2E6..=0xA2E7 | 0xA4D4);
                let uhc = matches!(self.stem, b"KSCms-UHC" | b"KSCms-UHC-HW");
                !excluded
                    && ((euc
                        && matches!(lead, 0xA1..=0xFD)
                        && !(self.stem == b"KSCpc-EUC" && matches!(code, 0xA1A2 | 0xA1A3)))
                        || (uhc
                            && matches!(lead, 0x81..=0xFE)
                            && matches!(trail, 0x41..=0x5A | 0x61..=0x7A | 0x81..=0xFE)))
            }
        }
    }
}

fn valid_legacy(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|ch| {
            !ch.is_control() && !matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{FFFD}'..='\u{FFFF}')
        })
}

#[derive(Debug)]
enum Font<'a> {
    Legacy(CMap<'a>),
    Pdf(Encoding<'a>),
    Unmapped(Encoding<'a>),
    Utf16,
}

impl<'a> Font<'a> {
    fn pdf(document: &'a Document, font: &'a Dictionary, limit: usize) -> Option<Self> {
        let encoding = font.get_font_encoding_with_limit(document, limit).ok()?;
        Some(match encoding {
            Encoding::OneByteEncoding(_) if type0(font) => Self::Unmapped(encoding),
            Encoding::SimpleEncoding(_)
                if encoding.bytes_to_string(b"\0a").as_deref().ok() == Some("a") =>
            {
                Self::Utf16
            }
            _ => Self::Pdf(encoding),
        })
    }

    fn code(&self, bytes: &[u8], scratch: &mut String, remaining: usize) -> Option<usize> {
        scratch.clear();
        match self {
            Self::Legacy(cmap) => {
                let (len, text) = cmap.code(bytes)?;
                (text.len() <= remaining).then_some(())?;
                scratch.push_str(&text);
                Some(len)
            }
            Self::Utf16 => {
                let [first, second, ..] = bytes else {
                    return None;
                };
                let unit = u16::from_be_bytes([*first, *second]);
                let len = if matches!(unit, 0xD800..=0xDBFF) {
                    4
                } else {
                    2
                };
                let text = UTF_16BE
                    .decode_without_bom_handling_and_without_replacement(bytes.get(..len)?)?;
                (text.len() <= remaining).then_some(())?;
                scratch.push_str(&text);
                Some(len)
            }
            Self::Pdf(encoding @ Encoding::UnicodeMapEncoding(_)) => {
                bounded_unicode(encoding, bytes, scratch, remaining)
            }
            Self::Pdf(Encoding::Differences(differences))
                if matches!(*differences.base, Encoding::UnicodeMapEncoding(_))
                    && !differences.map.contains_key(&bytes[0]) =>
            {
                bounded_unicode(&differences.base, &bytes[..1], scratch, remaining)
            }
            Self::Pdf(encoding) | Self::Unmapped(encoding) => {
                encoding.write_to_string(&bytes[..1], scratch).ok()?;
                (scratch.len() <= remaining
                    && (!scratch.is_empty() || matches!(self, Self::Unmapped(_))))
                .then_some(1)
            }
        }
    }
}

fn bounded_unicode(
    encoding: &Encoding<'_>,
    bytes: &[u8],
    output: &mut String,
    remaining: usize,
) -> Option<usize> {
    let Encoding::UnicodeMapEncoding(map) = encoding else {
        return None;
    };
    let mut code = 0;
    // At most one PDF character code is decoded at a time, since ToUnicode can expand each code.
    for (index, &byte) in bytes.iter().take(4).enumerate() {
        code = (code << 8) | u32::from(byte);
        let length = index + 1;
        let Some(units) = map.get(code, length as u8) else {
            continue;
        };
        for scalar in char::decode_utf16(units) {
            let ch = scalar.ok()?;
            (ch.len_utf8() <= remaining.checked_sub(output.len())?).then_some(())?;
            output.push(ch);
        }
        // The library also validates the CMap's codespace when decoding.
        let decoded = encoding.bytes_to_string(&bytes[..length]).ok()?;
        return (!decoded.is_empty() && decoded == *output).then_some(length);
    }
    None
}

#[derive(Clone, Copy, Debug, Default)]
struct Graphics<'a> {
    font: Option<&'a Font<'a>>,
    invisible: bool,
}

fn read_operations(
    ops: &[Operation],
    fonts: &BTreeMap<&[u8], Font<'_>>,
    limit: usize,
) -> Option<Reading> {
    let mut reader = Reader::new(limit);
    let mut state = Graphics::default();
    let mut stack = Vec::new();
    for op in ops {
        match (op.operator.as_str(), op.operands.as_slice()) {
            ("q", _) => stack.push(state),
            ("Q", _) => state = stack.pop()?,
            ("Tf", _) => state.font = font_name(op).and_then(|name| fonts.get(name)),
            ("Tr", [Object::Integer(mode @ 0..=7)]) => state.invisible = matches!(mode, 3 | 7),
            ("Tj", [Object::String(bytes, _)]) => reader.show(bytes, state)?,
            ("TJ", [Object::Array(items)]) => reader.show_array(items, state)?,
            ("'", [Object::String(bytes, _)]) | ("\"", [_, _, Object::String(bytes, _)]) => {
                reader.line_break(state.invisible)?;
                reader.show(bytes, state)?;
            }
            ("T*" | "ET", _) => reader.line_break(false)?,
            ("Tj" | "TJ" | "'" | "\"" | "Tr", _) => return None,
            _ => {}
        }
    }
    Some(reader.finish())
}

#[derive(Debug)]
struct Reader {
    raw: String,
    page: PdfPage,
    limit: usize,
    scratch: String,
    array_spaces: Vec<(usize, usize)>,
}

impl Reader {
    fn new(limit: usize) -> Self {
        Self {
            raw: String::new(),
            page: PdfPage {
                text: String::new(),
                gap: Gap::None,
                hidden_runs: Vec::new(),
            },
            limit,
            scratch: String::new(),
            array_spaces: Vec::new(),
        }
    }

    fn show(&mut self, mut bytes: &[u8], state: Graphics<'_>) -> Option<()> {
        if bytes.is_empty() {
            return Some(());
        }
        let font = state.font?;
        let start = self.page.text.len();
        while !bytes.is_empty() {
            let length = font.code(
                bytes,
                &mut self.scratch,
                self.limit.checked_sub(self.raw.len())?,
            )?;
            self.raw.push_str(&self.scratch);
            if matches!(font, Font::Unmapped(_)) {
                self.page.gap = Gap::Part;
            } else if self.scratch.contains('\u{FFFD}') {
                return None;
            } else {
                self.page.text.push_str(&self.scratch);
            }
            bytes = bytes.get(length..)?;
        }
        self.hide_since(start, state.invisible);
        Some(())
    }

    fn show_array(&mut self, items: &[Object], state: Graphics<'_>) -> Option<()> {
        // lopdf treats this spacing adjustment as a word gap.
        const WORD_GAP: i64 = -100;
        for item in items {
            match item {
                Object::String(bytes, _) => self.show(bytes, state)?,
                Object::Integer(spacing) if *spacing < WORD_GAP => {
                    self.separator(' ', state.invisible)?;
                }
                Object::Integer(_) | Object::Real(_) => {}
                _ => return None,
            }
        }
        self.array_spaces
            .push((self.raw.len(), self.page.text.len()));
        self.separator(' ', state.invisible)?;
        Some(())
    }

    fn line_break(&mut self, invisible: bool) -> Option<()> {
        if !self.raw.ends_with('\n') {
            self.separator('\n', invisible)?;
        }
        Some(())
    }

    fn separator(&mut self, ch: char, invisible: bool) -> Option<()> {
        (ch.len_utf8() <= self.limit.checked_sub(self.raw.len())?).then_some(())?;
        self.raw.push(ch);
        let start = self.page.text.len();
        self.page.text.push(ch);
        self.hide_since(start, invisible);
        Some(())
    }

    fn hide_since(&mut self, start: usize, invisible: bool) {
        let end = self.page.text.len();
        if !invisible || start == end {
            return;
        }
        if let Some(last) = self.page.hidden_runs.last_mut()
            && last.end == start as u64
        {
            last.end = end as u64;
        } else {
            self.page.hidden_runs.push(TextHiddenRun {
                start: start as u64,
                end: end as u64,
                kind: TextHiddenKind::HiddenStyle,
            });
        }
    }

    fn finish(mut self) -> Reading {
        let projection_has_secret = check_secrets(&self.raw, &self.page, &self.array_spaces);
        if self.page.gap == Gap::Part && !has_non_whitespace(&self.page.text) {
            self.page.gap = Gap::Whole;
            self.page.text.clear();
            self.page.hidden_runs.clear();
        }
        Reading {
            raw: self.raw,
            page: self.page,
            projection_has_secret,
        }
    }
}
