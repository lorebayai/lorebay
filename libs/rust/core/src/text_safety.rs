use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::iter::{from_fn, once, repeat_n};
use std::ops::Range;
use std::sync::LazyLock;

use lorebay_messages::{Message, Value, message};
use regex::{Captures, Regex};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::LibraryState;
use crate::config::{DEFAULT_REMOVED_ITEMS_NAMED, DEFAULT_SCAN_BYTES_PER_CHARACTER};
use crate::domain::{KNOWLEDGE_SUMMARY_MAX_CHARACTERS, encode_personal_context_json_string};
use crate::messages;
use lorebay_types::{HiddenTextKind, hidden_chars, html_comment_length, is_unseen, is_visible};

pub const PERSONAL_CONTEXT_MAX_CHARACTERS: usize = 2_000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovedTextKind {
    Hidden,
    Secret,
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PersonalContextTextError {
    #[error("{}", self.message().english())]
    Blank { removed: Vec<RemovedTextItem> },
    #[error("{}", self.message().english())]
    NulByte,
    #[error("{}", self.message().english())]
    TooManyCharacters {
        actual: usize,
        removed: Vec<RemovedTextItem>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemovedTextItem {
    pub count: usize,
    pub field: &'static str,
    pub kind: RemovedTextKind,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SanitizedPersonalContext {
    pub removed: Vec<RemovedTextItem>,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct SecretMatch {
    /// UTF-8 byte offsets of the secret value, excluding any surrounding assignment.
    pub range: Range<usize>,
    /// One-based line number of the secret's first byte.
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextSanitizer {
    removals: Vec<(String, RemovalCounts)>,
}

impl RemovedTextItem {
    /// Human-readable line-scoped removal warning; never echoes removed bytes.
    pub fn warning(&self) -> String {
        self.warning_message().english()
    }

    /// Line-scoped removal warning message; never echoes removed bytes.
    pub fn warning_message(&self) -> Message {
        let count = Value::Count(i64::try_from(self.count).unwrap_or(i64::MAX));
        if self.field == "summary" {
            return match self.kind {
                RemovedTextKind::Hidden => {
                    message!(messages, "knowledge-removed-summary-hidden", count = count)
                }
                RemovedTextKind::Secret => {
                    message!(messages, "knowledge-removed-summary-secret", count = count)
                }
            };
        }
        let line = Value::Count(i64::try_from(self.line).unwrap_or(i64::MAX));
        match self.kind {
            RemovedTextKind::Hidden => message!(
                messages,
                "knowledge-removed-line-hidden",
                count = count,
                line = line,
            ),
            RemovedTextKind::Secret => message!(
                messages,
                "knowledge-removed-line-secret",
                count = count,
                line = line,
            ),
        }
    }

    /// Line-scoped detection warning message for refused Personal context shares.
    pub(crate) fn detection_warning_message(&self) -> Message {
        let count = Value::Count(i64::try_from(self.count).unwrap_or(i64::MAX));
        let line = Value::Count(i64::try_from(self.line).unwrap_or(i64::MAX));
        match self.kind {
            RemovedTextKind::Hidden => message!(
                messages,
                "knowledge-detected-line-hidden",
                count = count,
                line = line,
            ),
            RemovedTextKind::Secret => message!(
                messages,
                "knowledge-detected-line-secret",
                count = count,
                line = line,
            ),
        }
    }
}

impl PersonalContextTextError {
    pub fn message(&self) -> Message {
        self.message_with_limit(DEFAULT_REMOVED_ITEMS_NAMED.get())
    }

    pub(crate) fn message_with_limit(&self, removed_items_named: usize) -> Message {
        let number = |value: usize| Value::Number(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::Blank { removed } => append_warnings(
                message!(messages, "core-validation-failed-personal-context-blank"),
                removed,
                removed_items_named,
            ),
            Self::NulByte => message!(messages, "core-validation-failed-personal-context-nul-byte"),
            Self::TooManyCharacters { actual, removed } => append_warnings(
                message!(
                    messages,
                    "core-validation-failed-personal-context-too-many-chars",
                    actual = number(*actual),
                    limit = number(PERSONAL_CONTEXT_MAX_CHARACTERS),
                ),
                removed,
                removed_items_named,
            ),
        }
    }

    pub const fn field_code(&self) -> &'static str {
        match self {
            Self::Blank { .. } => "required",
            Self::NulByte => "invalid",
            Self::TooManyCharacters { .. } => "too_long",
        }
    }

    pub fn removed(&self) -> &[RemovedTextItem] {
        match self {
            Self::Blank { removed } | Self::TooManyCharacters { removed, .. } => removed,
            Self::NulByte => &[],
        }
    }
}

impl TextSanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clean(&mut self, text: &mut String, location: &str) {
        let mut counts = RemovalCounts::default();
        loop {
            let before = (counts.bidi, counts.zero_width, counts.html_comments);
            strip_hidden_chars(text, &mut counts);
            strip_html_comments(text, &mut counts);
            if before == (counts.bidi, counts.zero_width, counts.html_comments) {
                break;
            }
        }
        let replaced = replace_secrets(text);
        counts.secrets += replaced;
        if replaced > 0 {
            strip_hidden_chars(text, &mut counts);
        }
        if counts.secrets == 0 && !counts.has_hidden() {
            return;
        }
        if let Some((_, total)) = self.removals.iter_mut().find(|(name, _)| name == location) {
            total.secrets += counts.secrets;
            total.bidi += counts.bidi;
            total.zero_width += counts.zero_width;
            total.html_comments += counts.html_comments;
        } else {
            self.removals.push((location.to_owned(), counts));
        }
    }

    pub fn clean_optional(&mut self, text: &mut Option<String>, location: &str) {
        if let Some(text) = text {
            self.clean(text, location);
        }
    }

    pub fn into_removals(self) -> Vec<String> {
        let mut removals = Vec::new();
        for (location, counts) in self.removals {
            if counts.secrets > 0 {
                let count = counts.secrets;
                let (noun, pronoun) = if count == 1 {
                    ("secret", "it")
                } else {
                    ("secrets", "them")
                };
                removals.push(format!(
                    "{count} {noun} removed from {location}; rotate {pronoun}."
                ));
            }
            if counts.has_hidden() {
                removals.push(format!(
                    "Hidden text removed from {location}: {}.",
                    counts.hidden_sentence()
                ));
            }
        }
        removals
    }
}

/// Validates and cleans Personal context across the full normalized document, tracking 1-based lines.
pub fn sanitize_personal_context(
    text: &str,
) -> Result<SanitizedPersonalContext, PersonalContextTextError> {
    sanitize_personal_context_with(text, DEFAULT_SCAN_BYTES_PER_CHARACTER.get())
}

/// Returns line-scoped removal warnings for a valid Knowledge proposal summary, or empty when clean or invalid.
pub fn personal_context_summary_warnings(summary: &str) -> Vec<String> {
    sanitize_personal_context_summary(summary, DEFAULT_SCAN_BYTES_PER_CHARACTER.get())
        .map(|(_, items)| summary_removal_warnings(&items))
        .unwrap_or_default()
}

/// Returns line-scoped removal warnings for a valid Knowledge proposal summary using `state`'s scan bound.
pub fn personal_context_summary_warnings_in(state: &LibraryState, summary: &str) -> Vec<String> {
    let scan_bytes = state.settings().core.scan_bytes_per_character.get();
    sanitize_personal_context_summary(summary, scan_bytes)
        .map(|(_, items)| summary_removal_warnings(&items))
        .unwrap_or_default()
}

pub(crate) fn summary_range_message() -> Message {
    message!(
        messages,
        "core-validation-failed-personal-context-summary-range"
    )
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub(crate) enum PersonalContextSelectionError {
    #[error("{}", self.message().english())]
    NeedsEditing { removed: Vec<RemovedTextItem> },
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub(crate) enum SummarySanitizeError {
    #[error("{}", self.message().english())]
    Blank { removed: Vec<RemovedTextItem> },
    #[error("{}", self.message().english())]
    MultiLine { removed: Vec<RemovedTextItem> },
    #[error("{}", self.message().english())]
    NulByte,
    #[error("{}", self.message().english())]
    TooLong { removed: Vec<RemovedTextItem> },
}

impl PersonalContextSelectionError {
    pub(crate) fn message(&self) -> Message {
        self.message_with_limit(DEFAULT_REMOVED_ITEMS_NAMED.get())
    }

    pub(crate) fn message_with_limit(&self, removed_items_named: usize) -> Message {
        match self {
            Self::NeedsEditing { removed } => append_detection_warnings(
                message!(
                    messages,
                    "core-validation-failed-personal-context-needs-editing"
                ),
                removed,
                removed_items_named,
            ),
        }
    }

    pub(crate) fn removed(&self) -> &[RemovedTextItem] {
        match self {
            Self::NeedsEditing { removed } => removed,
        }
    }
}

impl SummarySanitizeError {
    pub(crate) fn message(&self) -> Message {
        self.message_with_limit(DEFAULT_REMOVED_ITEMS_NAMED.get())
    }

    pub(crate) fn message_with_limit(&self, removed_items_named: usize) -> Message {
        match self {
            Self::Blank { removed } | Self::MultiLine { removed } | Self::TooLong { removed } => {
                append_warnings(summary_range_message(), removed, removed_items_named)
            }
            Self::NulByte => message!(messages, "core-validation-failed-personal-context-nul-byte"),
        }
    }

    pub(crate) const fn field_code(&self) -> &'static str {
        match self {
            Self::Blank { .. } => "required",
            Self::MultiLine { .. } | Self::NulByte => "invalid",
            Self::TooLong { .. } => "too_long",
        }
    }

    pub(crate) fn removed(&self) -> &[RemovedTextItem] {
        match self {
            Self::Blank { removed } | Self::MultiLine { removed } | Self::TooLong { removed } => {
                removed
            }
            Self::NulByte => &[],
        }
    }
}

pub(crate) fn split_lines_lf(text: &str) -> Vec<&str> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect()
}

pub(crate) fn sanitize_personal_context_with(
    text: &str,
    scan_bytes_per_char: usize,
) -> Result<SanitizedPersonalContext, PersonalContextTextError> {
    if text.len() > scan_byte_limit(PERSONAL_CONTEXT_MAX_CHARACTERS, scan_bytes_per_char) {
        return Err(PersonalContextTextError::TooManyCharacters {
            actual: text.chars().count(),
            removed: Vec::new(),
        });
    }
    if text.contains('\0') {
        return Err(PersonalContextTextError::NulByte);
    }
    let norm = normalize_line_endings(text);
    let (cleaned, removed) = scan_text_removals(norm, "text", None, 0);
    if cleaned.trim().is_empty() {
        return Err(PersonalContextTextError::Blank { removed });
    }
    let actual = cleaned.chars().count();
    if actual > PERSONAL_CONTEXT_MAX_CHARACTERS {
        return Err(PersonalContextTextError::TooManyCharacters { actual, removed });
    }
    Ok(SanitizedPersonalContext {
        removed,
        text: cleaned,
    })
}

pub(crate) fn check_personal_context_selection(
    selected: &str,
    first_line: usize,
) -> Result<(), PersonalContextSelectionError> {
    let norm = normalize_line_endings(selected);
    let (cleaned, removed) = scan_text_removals(norm, "body", None, first_line.saturating_sub(1));
    if selected.contains('\0') || !removed.is_empty() || cleaned != selected {
        return Err(PersonalContextSelectionError::NeedsEditing { removed });
    }
    Ok(())
}

pub(crate) fn sanitize_personal_context_summary(
    raw: &str,
    scan_bytes_per_char: usize,
) -> Result<(String, Vec<RemovedTextItem>), SummarySanitizeError> {
    if raw.len() > scan_byte_limit(KNOWLEDGE_SUMMARY_MAX_CHARACTERS, scan_bytes_per_char) {
        return Err(SummarySanitizeError::TooLong {
            removed: Vec::new(),
        });
    }
    if raw.contains('\0') {
        return Err(SummarySanitizeError::NulByte);
    }
    let norm = normalize_line_endings(raw);
    let (cleaned, removed) = scan_text_removals(norm, "summary", Some(1), 0);
    let chars = cleaned.chars().count();
    if !cleaned.contains('\n') && chars > KNOWLEDGE_SUMMARY_MAX_CHARACTERS {
        return Err(SummarySanitizeError::TooLong { removed });
    }
    if cleaned.trim().is_empty() {
        return Err(SummarySanitizeError::Blank { removed });
    }
    if cleaned.contains('\n') {
        return Err(SummarySanitizeError::MultiLine { removed });
    }
    Ok((cleaned, removed))
}

pub(crate) fn summary_removal_warnings(items: &[RemovedTextItem]) -> Vec<String> {
    items.iter().map(RemovedTextItem::warning).collect()
}

fn scan_text_removals(
    norm: String,
    field: &'static str,
    fixed_line: Option<usize>,
    line_offset: usize,
) -> (String, Vec<RemovedTextItem>) {
    let line_starts: Vec<usize> = once(0)
        .chain(norm.match_indices('\n').map(|(index, _)| index + 1))
        .collect();
    let mut cleaned = norm;
    let mut orig: Vec<usize> = (0..cleaned.len()).collect();
    let mut counts: BTreeMap<(usize, RemovedTextKind), usize> = BTreeMap::new();
    let mut record = |orig_at: usize, kind: RemovedTextKind| {
        let line = fixed_line.unwrap_or_else(|| {
            line_starts.partition_point(|&start| start <= orig_at) + line_offset
        });
        *counts.entry((line, kind)).or_default() += 1;
    };
    loop {
        let mut removed_any = false;
        strip_hidden_chars_with(&mut cleaned, Some(&mut orig), |at, _| {
            removed_any = true;
            record(at, RemovedTextKind::Hidden);
        });
        strip_html_comments_with(&mut cleaned, Some(&mut orig), &mut |at, kind| {
            removed_any = true;
            record(at, kind);
        });
        if !removed_any {
            break;
        }
    }
    let replaced = replace_secrets_with(&mut cleaned, Some(&mut orig), |at| {
        record(at, RemovedTextKind::Secret);
    });
    if replaced > 0 {
        strip_hidden_chars_with(&mut cleaned, Some(&mut orig), |at, _| {
            record(at, RemovedTextKind::Hidden);
        });
    }
    let removed = counts
        .into_iter()
        .map(|((line, kind), count)| RemovedTextItem {
            count,
            field,
            kind,
            line,
        })
        .collect();
    (cleaned, removed)
}

/// Stops at the first secret; never returns the secret's text.
pub fn find_first_secret(text: &str) -> Option<SecretMatch> {
    let (range, _) = rules()
        .filter_map(|(matcher, span)| secret_ranges(matcher, text, span).next())
        .min_by_key(|(range, origin)| (range.start, *origin, Reverse(range.end)))?;
    let line = text[..range.start]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
        + 1;
    Some(SecretMatch { range, line })
}

pub(crate) fn capped_removed(removed: &[RemovedTextItem], limit: usize) -> Vec<RemovedTextItem> {
    removed.iter().take(limit).cloned().collect()
}

pub(crate) fn append_warnings(base: Message, removed: &[RemovedTextItem], limit: usize) -> Message {
    append_capped_messages(base, removed, limit, RemovedTextItem::warning_message)
}

pub(crate) fn append_detection_warnings(
    base: Message,
    items: &[RemovedTextItem],
    limit: usize,
) -> Message {
    append_capped_messages(
        base,
        items,
        limit,
        RemovedTextItem::detection_warning_message,
    )
}

fn scan_byte_limit(char_limit: usize, bytes_per_char: usize) -> usize {
    char_limit.saturating_mul(bytes_per_char)
}

fn append_capped_messages(
    base: Message,
    items: &[RemovedTextItem],
    limit: usize,
    render: fn(&RemovedTextItem) -> Message,
) -> Message {
    let more = items.len().saturating_sub(limit);
    let shown = items.iter().take(limit).map(render);
    let tail = (more > 0).then(|| {
        message!(
            messages,
            "knowledge-removed-more",
            count = Value::Count(i64::try_from(more).unwrap_or(i64::MAX)),
        )
    });
    append_messages(base, shown.chain(tail))
}

fn append_messages(base: Message, items: impl Iterator<Item = Message>) -> Message {
    // Pair up messages so the nesting stays shallow.
    let mut parts: Vec<Message> = once(base).chain(items).collect();
    while parts.len() > 1 {
        let mut rest = parts.into_iter();
        parts = from_fn(|| {
            let first = rest.next()?;
            Some(match rest.next() {
                Some(second) => message!(
                    messages,
                    "knowledge-sentences",
                    first = Value::Message(first),
                    rest = Value::Message(second),
                ),
                None => first,
            })
        })
        .collect();
    }
    parts.pop().unwrap_or_default()
}

pub(crate) fn normalize_line_endings(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Another's words as one JSON string literal, so that an agent reads them as information.
pub(crate) fn quote_for_agent(text: &str) -> String {
    let spaced = text.chars().map(|character| match character {
        '\t'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => ' ',
        character => character,
    });
    encode_personal_context_json_string(&shown_characters(spaced))
}

/// The characters without what shows as nothing: unseen ones, variation selectors other than one
/// that picks how a visible character is drawn, and joiners that join no letters or emoji.
pub(crate) fn shown_characters(characters: impl Iterator<Item = char>) -> String {
    let mut kept = String::new();
    let mut selectable = false;
    for character in characters.filter(|&character| !is_unseen(character)) {
        match character {
            '\u{FE0E}' | '\u{FE0F}' if selectable => kept.push(character),
            '\u{180B}'..='\u{180D}'
            | '\u{180F}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0100}'..='\u{E01EF}' => {}
            _ => kept.push(character),
        }
        selectable = is_visible(character);
    }
    // Judged after the removals, which can leave a joiner with nothing to join.
    let hidden: Vec<_> = hidden_chars(&kept).map(|(range, _)| range).collect();
    for range in hidden.into_iter().rev() {
        kept.replace_range(range, "");
    }
    kept
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RemovalCounts {
    secrets: usize,
    bidi: usize,
    zero_width: usize,
    html_comments: usize,
}

impl RemovalCounts {
    fn has_hidden(&self) -> bool {
        self.bidi + self.zero_width + self.html_comments > 0
    }

    fn hidden_sentence(&self) -> String {
        [
            (self.bidi, "bidirectional control"),
            (self.zero_width, "zero-width character"),
            (self.html_comments, "HTML comment"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| format!("{count} {noun}{}", if count == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

fn replace_secrets(text: &mut String) -> usize {
    replace_secrets_with(text, None, |_| {})
}

fn replace_secrets_with(
    text: &mut String,
    orig: Option<&mut Vec<usize>>,
    mut on_secret: impl FnMut(usize),
) -> usize {
    let ranges = merged_secret_ranges(text);
    if ranges.is_empty() {
        return 0;
    }
    let count = ranges.len();
    let mut cleaned = String::with_capacity(text.len());
    let mut cleaned_orig = orig.as_ref().map(|_| Vec::with_capacity(text.len()));
    let mut start = 0;
    for (range, _) in ranges {
        cleaned.push_str(&text[start..range.start]);
        if let (Some(dst), Some(src)) = (&mut cleaned_orig, orig.as_deref()) {
            dst.extend_from_slice(&src[start..range.start]);
        }
        let orig_at = orig.as_deref().map_or(range.start, |map| map[range.start]);
        on_secret(orig_at);
        cleaned.push_str(PLACEHOLDER);
        if let Some(dst) = &mut cleaned_orig {
            dst.extend(repeat_n(orig_at, PLACEHOLDER.len()));
        }
        start = range.end;
    }
    cleaned.push_str(&text[start..]);
    if let (Some(mut dst), Some(src)) = (cleaned_orig, orig) {
        dst.extend_from_slice(&src[start..]);
        *src = dst;
    }
    *text = cleaned;
    count
}

fn merged_secret_ranges(text: &str) -> Vec<(Range<usize>, usize)> {
    if find_first_secret(text).is_none() {
        return Vec::new();
    }
    let mut ranges: Vec<_> = rules()
        .flat_map(|(matcher, span)| secret_ranges(matcher, text, span))
        .collect();
    ranges.sort_unstable_by_key(|(range, origin)| (range.start, *origin, Reverse(range.end)));
    ranges.dedup_by(|(next, _), (previous, _)| {
        if next.start < previous.end {
            previous.end = previous.end.max(next.end);
            true
        } else {
            false
        }
    });
    ranges
}

pub(crate) fn strip_hidden_text(text: &mut String) {
    strip_hidden_chars(text, &mut RemovalCounts::default());
}

fn strip_hidden_chars(text: &mut String, counts: &mut RemovalCounts) {
    strip_hidden_chars_with(text, None, |_, kind| match kind {
        HiddenTextKind::BidiControl => counts.bidi += 1,
        HiddenTextKind::ZeroWidth => counts.zero_width += 1,
    });
}

fn strip_hidden_chars_with(
    text: &mut String,
    orig: Option<&mut Vec<usize>>,
    mut on_remove: impl FnMut(usize, HiddenTextKind),
) {
    let mut ranges = hidden_chars(text).peekable();
    if ranges.peek().is_none() {
        return;
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut cleaned_orig = orig.as_ref().map(|_| Vec::with_capacity(text.len()));
    let mut start = 0;
    for (range, kind) in ranges {
        cleaned.push_str(&text[start..range.start]);
        if let (Some(dst), Some(src)) = (&mut cleaned_orig, orig.as_deref()) {
            dst.extend_from_slice(&src[start..range.start]);
        }
        let orig_at = orig.as_deref().map_or(range.start, |map| map[range.start]);
        on_remove(orig_at, kind);
        start = range.end;
    }
    cleaned.push_str(&text[start..]);
    if let (Some(mut dst), Some(src)) = (cleaned_orig, orig) {
        dst.extend_from_slice(&src[start..]);
        *src = dst;
    }
    *text = cleaned;
}

fn strip_html_comments(text: &mut String, counts: &mut RemovalCounts) {
    strip_html_comments_with(text, None, &mut |_, kind| match kind {
        RemovedTextKind::Hidden => counts.html_comments += 1,
        RemovedTextKind::Secret => counts.secrets += 1,
    });
}

fn strip_html_comments_with(
    text: &mut String,
    orig: Option<&mut Vec<usize>>,
    on_remove: &mut impl FnMut(usize, RemovedTextKind),
) {
    if !text.contains(COMMENT_OPEN) {
        return;
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut cleaned_orig = orig.as_ref().map(|_| Vec::with_capacity(text.len()));
    let mut pos = 0;
    while pos < text.len() {
        let remaining = &text[pos..];
        let comment_orig = if let Some((left, right)) = COMMENT_SPLIT_OPENERS
            .iter()
            .find(|(left, right)| cleaned.ends_with(left) && remaining.starts_with(right))
        {
            let keep = cleaned.len() - left.len();
            let orig_at = cleaned_orig.as_ref().map_or(keep, |map| map[keep]);
            cleaned.truncate(keep);
            if let Some(map) = &mut cleaned_orig {
                map.truncate(keep);
            }
            pos += right.len();
            orig_at
        } else if let Some(open) = remaining.find(COMMENT_OPEN) {
            cleaned.push_str(&remaining[..open]);
            if let (Some(dst), Some(src)) = (&mut cleaned_orig, orig.as_deref()) {
                dst.extend_from_slice(&src[pos..pos + open]);
            }
            let opener_pos = pos + open;
            pos = opener_pos + COMMENT_OPEN.len();
            orig.as_deref().map_or(opener_pos, |map| map[opener_pos])
        } else {
            cleaned.push_str(remaining);
            if let (Some(dst), Some(src)) = (&mut cleaned_orig, orig.as_deref()) {
                dst.extend_from_slice(&src[pos..]);
            }
            break;
        };
        let body_all = &text[pos..];
        let length = html_comment_length(body_all);
        let body = body_all[..length].trim_end_matches(['-', '!', '>']);
        for (secret_range, _) in merged_secret_ranges(body) {
            let secret_pos = pos + secret_range.start;
            let secret_orig = orig.as_deref().map_or(secret_pos, |map| map[secret_pos]);
            on_remove(secret_orig, RemovedTextKind::Secret);
        }
        pos += length;
        on_remove(comment_orig, RemovedTextKind::Hidden);
    }
    *text = cleaned;
    if let (Some(dst), Some(src)) = (cleaned_orig, orig) {
        *src = dst;
    }
}

const COMMENT_OPEN: &str = "<!--";
const COMMENT_SPLIT_OPENERS: [(&str, &str); 3] = [("<!-", "-"), ("<!", "--"), ("<", "!--")];
const PLACEHOLDER: &str = "[secret removed by Lorebay]";
const RULES: &[(&str, &str, Span)] = &[
    ("aws", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", Span::Whole),
    ("sk", r"\bsk-[A-Za-z0-9_-]{16,}", Span::Whole),
    (
        "stripe",
        r"\b(?:(?:sk|rk)_(?:live|test)_|whsec_)[A-Za-z0-9]{16,}\b",
        Span::Whole,
    ),
    ("github", r"\bgh[pousr]_[A-Za-z0-9_]{20,}\b", Span::Whole),
    (
        "github_pat",
        r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
        Span::Whole,
    ),
    ("gitlab", r"\bglpat-[A-Za-z0-9_-]{20,}", Span::Whole),
    ("slack", r"\bxox[baprs]-[A-Za-z0-9-]{10,}", Span::Whole),
    ("google", r"\bAIza[0-9A-Za-z_-]{35}", Span::Whole),
    ("npm", r"\bnpm_[A-Za-z0-9]{36}\b", Span::Whole),
    ("pypi", r"\bpypi-[A-Za-z0-9_-]{16,}", Span::Whole),
    ("hugging_face", r"\bhf_[A-Za-z0-9]{30,}\b", Span::Whole),
    (
        "sendgrid",
        r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}",
        Span::Whole,
    ),
    (
        "bearer",
        r"(?i:\bBearer)[ \t]+(?P<value>[A-Za-z0-9._~+/=-]{16,})",
        Span::Value,
    ),
    (
        "jwt",
        r"\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+",
        Span::Whole,
    ),
    (
        "pem",
        r"-----BEGIN (?P<label>[A-Z0-9 ]*PRIVATE KEY)-----",
        Span::Block,
    ),
    (
        "pgp",
        r"-----BEGIN (?P<label>PGP PRIVATE KEY BLOCK)-----",
        Span::Block,
    ),
    (
        "password",
        r#"(?i:\b(?:[a-z_][a-z0-9_]*(?:password|passwd|passphrase|pwd)|password|passwd|passphrase|pwd))['"]?\s*[=:]\s*(?P<value>"(?:[^"\\\r\n]|\\[^\r\n])*"|'(?:[^'\\\r\n]|\\[^\r\n])*'|\[secret removed by Lorebay\]|<[^>\r\n]*>|[^\s,;'"}]+)"#,
        Span::Password,
    ),
    (
        "userinfo",
        r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s/:@?#]+:(?P<value>[^\s/@?#]+)@",
        Span::Value,
    ),
];
static MATCHERS: LazyLock<Result<Vec<Regex>, regex::Error>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|(_, pattern, _)| Regex::new(pattern))
        .collect()
});

#[derive(Clone, Copy)]
enum Span {
    Block,
    Password,
    Value,
    Whole,
}

fn rules() -> impl Iterator<Item = (&'static Regex, Span)> {
    MATCHERS
        .as_ref()
        .ok()
        .into_iter()
        .flatten()
        .zip(RULES)
        .map(|(matcher, (_, _, span))| (matcher, *span))
}

fn secret_ranges<'a>(
    matcher: &'a Regex,
    text: &'a str,
    span: Span,
) -> impl Iterator<Item = (Range<usize>, usize)> + 'a {
    let mut cursor = 0;
    from_fn(move || {
        loop {
            let found = matcher.captures_at(text, cursor)?;
            let range = secret_range(text, &found, span);
            cursor = range
                .as_ref()
                .map_or(found.get(0)?.end(), |range| range.end);
            if let Some(range) = range {
                return Some((range, found.get(0)?.start()));
            }
        }
    })
}

fn secret_range(text: &str, found: &Captures<'_>, span: Span) -> Option<Range<usize>> {
    let matched = found.get(0)?;
    if matches!(span, Span::Block) {
        let closing = format!("-----END {}-----", found.name("label")?.as_str());
        let tail = &text[matched.end()..];
        let window = tail.find("-----BEGIN ").map_or(tail, |pos| &tail[..pos]);
        let end = window.find(&closing).map_or_else(
            || {
                let lf = window.find("\n\n").unwrap_or(window.len());
                window[..lf].find("\r\n\r\n").unwrap_or(lf)
            },
            |start| start + closing.len(),
        );
        return Some(matched.start()..matched.end() + end);
    }
    let value = if matches!(span, Span::Whole) {
        matched
    } else {
        found.name("value")?
    };
    let mut range = value.range();
    let value = value.as_str();
    if matches!(span, Span::Password) && (value.starts_with('"') || value.starts_with('\'')) {
        range.start += 1;
        range.end -= 1;
    }
    let value = &text[range.clone()];
    if value == PLACEHOLDER
        || placeholder(value)
        || (matches!(span, Span::Password) && value.chars().count() < 6)
    {
        return None;
    }
    Some(range)
}

fn placeholder(value: &str) -> bool {
    value.starts_with('$')
        || (value.starts_with('<') && value.ends_with('>'))
        || ["redacted", "true", "false", "null"]
            .iter()
            .any(|word| value.eq_ignore_ascii_case(word))
        || (!value.is_empty()
            && (value.bytes().all(|b| b == b'*')
                || value.bytes().all(|b| b.eq_ignore_ascii_case(&b'x'))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVERLAPPING_CREDENTIALS: &[&str] = &[
        "\u{754c}\nBearer sk-",
        "1234567890abcdefghijkl postgres://db_password:secret12@db/test",
    ];

    const BLOCK_CASES: &[(&[&str], usize)] = &[
        (&["-----BEGIN ", "PRIVATE KEY-----\nmaterial"], 1),
        (&["-----BEGIN ", "PGP PRIVATE KEY BLOCK-----\nmaterial"], 1),
        (
            &["-----BEGIN ", "PRIVATE KEY-----\nmaterial\n\npublic tail"],
            1,
        ),
        (
            &[
                "-----BEGIN ",
                "PRIVATE KEY-----\r\nmaterial\r\n\r\npublic tail",
            ],
            1,
        ),
        (
            &[
                "-----BEGIN ",
                "PRIVATE KEY-----\ntruncated-body\n\n",
                "Public documentation that must stay.\n\n",
                "-----BEGIN ",
                "PRIVATE KEY-----\nsecond-body\n",
                "-----END PRIVATE KEY-----",
            ],
            2,
        ),
    ];

    #[test]
    fn quote_for_agent_keeps_one_line_of_what_shows() {
        for (text, quoted) in [
            (
                r#"say "ship" \ <now> `x`"#,
                r#""say \"ship\" \\ \u003cnow\u003e \u0060x\u0060""#,
            ),
            ("one\r\ntwo\tthree\u{2028}four", r#""one  two three four""#),
            ("ev\u{202e}il\u{200f}", r#""evil""#),
            ("hi\u{e0041}\u{e007f}", r#""hi""#),
            ("a\u{fe00}\u{fe0f}\u{e0100}b a\u{200d} b", r#""ab a b""#),
            ("\u{2764}\u{fe0f}\u{fe0f}", "\"\u{2764}\u{fe0f}\""),
            ("می\u{200c}روم", "\"می\u{200c}روم\""),
            ("क्\u{200d}ष", "\"क्\u{200d}ष\""),
            ("👨\u{200d}👩\u{200d}👧", "\"👨\u{200d}👩\u{200d}👧\""),
        ] {
            assert_eq!(quote_for_agent(text), quoted, "{text:?}");
        }
    }

    const CASES: &[(&str, &[&str], &str, &str)] = &[
        (
            "aws",
            &["AKIA", "0123456789ABCDEF"],
            PLACEHOLDER,
            "AKIA0123456789ABCDE",
        ),
        (
            "sk",
            &["sk-", "proj-0123456789abcdefgh"],
            PLACEHOLDER,
            "sk-short",
        ),
        (
            "stripe",
            &["sk_live_", "0123456789abcdef"],
            PLACEHOLDER,
            "sk_live_short",
        ),
        (
            "github",
            &["ghp_", "0123456789abcdefghij"],
            PLACEHOLDER,
            "ghp_short",
        ),
        (
            "github_pat",
            &["github_pat_", "0123456789abcdefghijkl"],
            PLACEHOLDER,
            "github_pat_short",
        ),
        (
            "gitlab",
            &["glpat-", "0123456789abcdefghij"],
            PLACEHOLDER,
            "glpat-short",
        ),
        ("slack", &["xoxb-", "0123456789"], PLACEHOLDER, "xoxb-short"),
        (
            "google",
            &["AIza", "0123456789abcdefghijklmnopqrstuvwx-"],
            PLACEHOLDER,
            "AIza0123456789",
        ),
        (
            "npm",
            &["npm_", "0123456789abcdefghijklmnopqrstuvwxyz"],
            PLACEHOLDER,
            "npm_short",
        ),
        (
            "pypi",
            &["pypi-", "0123456789abcdef"],
            PLACEHOLDER,
            "pypi-short",
        ),
        (
            "hugging_face",
            &["hf_", "0123456789abcdefghijklmnopqrst"],
            PLACEHOLDER,
            "hf_short",
        ),
        (
            "sendgrid",
            &[
                "SG.",
                "0123456789abcdefghijkl.0123456789abcdefghijklmnopqrstuvwxyzABCDEF-",
            ],
            PLACEHOLDER,
            "SG.short.short",
        ),
        (
            "bearer",
            &["bEaReR ", "abcdefghijklmnop"],
            "bEaReR [secret removed by Lorebay]",
            "Bearer short",
        ),
        (
            "jwt",
            &["eyJ", "hbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.signature"],
            PLACEHOLDER,
            "eyJhbGciOiJIUzI1NiJ9.payload",
        ),
        (
            "pem",
            &[
                "-----BEGIN ",
                "RSA PRIVATE KEY-----\nmaterial\n-----END RSA PRIVATE KEY-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PUBLIC KEY-----\npublic\n-----END PUBLIC KEY-----",
        ),
        (
            "pgp",
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nVersion: example\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PGP PUBLIC KEY BLOCK-----",
        ),
        (
            "password",
            &["\"db_password\":\n  \"secret12\""],
            "\"db_password\":\n  \"[secret removed by Lorebay]\"",
            "password=short",
        ),
        (
            "password",
            &[
                "password=-----BEGIN ",
                "PRIVATE KEY-----\nmaterial\n-----END PRIVATE KEY-----\npublic tail",
            ],
            "password=[secret removed by Lorebay]\npublic tail",
            "password=short",
        ),
        (
            "password escaped double quote, short prefix",
            &[r#""password": "ab\"cdefgh""#],
            r#""password": "[secret removed by Lorebay]""#,
            r#""password": "ab\"c""#,
        ),
        (
            "password escaped double quote, long prefix",
            &[r#""password": "abcdef\"gh""#],
            r#""password": "[secret removed by Lorebay]""#,
            r#""password": "ab\"c""#,
        ),
        (
            "password escaped single quote",
            &[r"password='ab\'cdefgh'"],
            "password='[secret removed by Lorebay]'",
            r"password='ab\'c'",
        ),
        (
            "password escaped backslash",
            &[r#"password="abcdef\\" public tail"#],
            r#"password="[secret removed by Lorebay]" public tail"#,
            r#"password="ab\\" public tail"#,
        ),
        (
            "userinfo",
            &["postgres://alice:secret12@db/test?sslmode=require"],
            "postgres://alice:[secret removed by Lorebay]@db/test?sslmode=require",
            "postgres://alice@db/test",
        ),
        (
            "password containing comment closer",
            &["password=secret12-->tail99"],
            "password=[secret removed by Lorebay]",
            "password=short",
        ),
        (
            "password with short prefix before comment closer",
            &["password=ab-->secret123456"],
            "password=[secret removed by Lorebay]",
            "password=short",
        ),
        (
            "pgp header containing comment closer",
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nComment: team --> prod\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PGP PUBLIC KEY BLOCK-----",
        ),
    ];

    const CLEAN_CASES: &[&str] = &[
        "password=[secret removed by Lorebay]",
        "password=\"[secret removed by Lorebay]\"",
        "password=$PASSWORD",
        "password=${PASSWORD}",
        "password=<your password>",
        "password=REDACTED",
        "password=true",
        "password=false",
        "password=null",
        "password=********",
        "password=xxxxxxxx",
        "password=XXXXXXXX",
        "https://api.example.com:8443?email=alice@example.com",
        "http://localhost:3000#user@host",
    ];

    const HIDDEN_CASES: &[(&[&str], &str, &[&str])] = &[
        (
            &["sk-proj-1234567890abcdefghijkl\u{200D}mn"],
            "[secret removed by Lorebay]mn",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 zero-width character.",
            ],
        ),
        (
            &["<!-- Bearer 12345678901234-->"],
            "",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-- password=abc-->"],
            "",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-- password=example123-->public"],
            "public",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- password=example123--!>public"],
            "public",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- Bearer 12345678901234567890 -->"],
            "",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- password=example123; Bearer 12345678901234567890 -->"],
            "",
            &[
                "2 secrets removed from record; rotate them.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["password=secret12<!--x-->tail99"],
            "password=[secret removed by Lorebay]",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["postgres://alice:secret12<!--x-->tail99@db/test"],
            "postgres://alice:[secret removed by Lorebay]@db/test",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nComment: a <!-- b --> c\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["sk-proj-123456<!--x-->7890abcdefghijkl"],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["a<!-- x -->b"],
            "ab",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-<!--x-->- y -->"],
            "",
            &["Hidden text removed from record: 2 HTML comments."],
        ),
        (
            &["<!\u{200B}-- x -->"],
            "",
            &["Hidden text removed from record: 1 zero-width character, 1 HTML comment."],
        ),
        (
            &["Note <!-- sk-", "proj-1234567890abcdefghijkl -->"],
            "Note ",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["sk-\u{200B}", "proj-1234567890abcdefghijkl"],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 zero-width character.",
            ],
        ),
        (
            &["<!-- \u{200B} -->"],
            "",
            &["Hidden text removed from record: 1 zero-width character, 1 HTML comment."],
        ),
        (
            &["a\u{202E}b"],
            "ab",
            &["Hidden text removed from record: 1 bidirectional control."],
        ),
        (
            &["a\u{202E}\u{202C}\u{200B}\u{2060}<!-- x --><!-- y -->b"],
            "ab",
            &[
                "Hidden text removed from record: 2 bidirectional controls, 2 zero-width characters, 2 HTML comments.",
            ],
        ),
        (
            &["Ship<!-->\u{FE00}<!-->\u{FE01}<!-->\u{FE02}"],
            "Ship",
            &["Hidden text removed from record: 3 zero-width characters, 3 HTML comments."],
        ),
        (
            &["<!<!-->\u{FE00}-- text -->"],
            "",
            &["Hidden text removed from record: 1 zero-width character, 2 HTML comments."],
        ),
        (
            &["sk-proj-123456<!-->\u{FE00}7890abcdefghijkl"],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 zero-width character, 1 HTML comment.",
            ],
        ),
    ];

    #[test]
    fn clean_replaces_known_secrets_and_keeps_placeholders() {
        assert_eq!(MATCHERS.as_ref().unwrap().len(), RULES.len());
        for (rule, ..) in RULES {
            assert!(CASES.iter().any(|(case, ..)| case == rule), "{rule}");
        }
        for (name, input, expected, clean) in CASES {
            let mut sanitizer = TextSanitizer::new();
            let mut text = input.join("");
            sanitizer.clean(&mut text, "T-1's checkpoint");
            assert_eq!(text, *expected, "{name}");
            assert_eq!(
                sanitizer.into_removals(),
                ["1 secret removed from T-1's checkpoint; rotate it."]
            );
            assert!(find_first_secret(clean).is_none(), "{name}");
            assert!(find_first_secret(&text).is_none(), "{name}");
        }
        for &(input, count) in BLOCK_CASES {
            let input = input.join("");
            let mut text = input.clone();
            let mut sanitizer = TextSanitizer::new();
            sanitizer.clean(&mut text, "key");
            assert!(text.starts_with(PLACEHOLDER));
            assert_eq!(text.contains("public tail"), input.contains("public tail"));
            assert_eq!(
                text.contains("Public documentation that must stay."),
                count == 2
            );
            assert_eq!(
                sanitizer.into_removals(),
                [if count == 1 {
                    "1 secret removed from key; rotate it."
                } else {
                    "2 secrets removed from key; rotate them."
                }]
            );
            assert!(find_first_secret(&text).is_none());
        }
        for input in CLEAN_CASES {
            assert!(find_first_secret(input).is_none(), "{input}");
        }
        assert!(find_first_secret("password=\"[secret removed by Lorebay] secret12\"").is_some());
        let mut text = OVERLAPPING_CREDENTIALS.join("");
        let first = find_first_secret(&text).unwrap();
        assert_eq!(first.range, 11..36);
        assert_eq!(first.line, 2);
        let mut sanitizer = TextSanitizer::new();
        sanitizer.clean(&mut text, "record");
        let mut second = Some("password=secret34".to_owned());
        sanitizer.clean_optional(&mut second, "record");
        assert_eq!(
            text,
            "\u{754c}\nBearer [secret removed by Lorebay] postgres://db_password:[secret removed by Lorebay]"
        );
        assert_eq!(
            sanitizer.into_removals(),
            ["3 secrets removed from record; rotate them."]
        );
        assert!(find_first_secret(&text).is_none());
        assert!(find_first_secret(second.as_ref().unwrap()).is_none());
    }

    #[test]
    fn clean_strips_hidden_text_and_reports_counts() {
        let actual: Vec<_> = HIDDEN_CASES
            .iter()
            .map(|(input, _, _)| {
                let mut text = input.join("");
                let mut sanitizer = TextSanitizer::new();
                sanitizer.clean(&mut text, "record");
                let mut second = TextSanitizer::new();
                let mut repeated = text.clone();
                second.clean(&mut repeated, "record");
                assert!(second.into_removals().is_empty());
                assert_eq!(repeated, text);
                (text, sanitizer.into_removals())
            })
            .collect();
        let expected: Vec<_> = HIDDEN_CASES
            .iter()
            .map(|(_, text, notices)| {
                (
                    text.to_string(),
                    notices.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn clean_strips_repeated_comments_and_reports_counts() {
        let cases = [
            ("password=123456<!--", 2, 1),
            ("<!---->password=123456", 1, 50_000),
        ];
        let actual: Vec<_> = cases
            .iter()
            .map(|(input, _, _)| {
                let mut text = input.repeat(50_000);
                let mut sanitizer = TextSanitizer::new();
                sanitizer.clean(&mut text, "record");
                (text, sanitizer.into_removals())
            })
            .collect();
        let expected: Vec<_> = cases
            .iter()
            .map(|(_, secrets, comments)| {
                (
                    format!("password={PLACEHOLDER}"),
                    vec![
                        if *secrets == 1 {
                            "1 secret removed from record; rotate it.".to_owned()
                        } else {
                            "2 secrets removed from record; rotate them.".to_owned()
                        },
                        format!(
                            "Hidden text removed from record: {comments} HTML comment{}.",
                            if *comments == 1 { "" } else { "s" }
                        ),
                    ],
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn sanitize_personal_context_refuses_overlong_and_caps_warnings() {
        let cap = DEFAULT_REMOVED_ITEMS_NAMED.get();
        let capped_expected = once("Enter some text.".to_owned())
            .chain((1..=cap).map(|line| format!("1 hidden character removed on line {line}.")))
            .chain(once("And 5 more.".to_owned()))
            .collect::<Vec<_>>()
            .join(" ");
        for (input, expected_err, expected_msg) in [
            (
                "\u{200b}\n".repeat(4_000),
                PersonalContextTextError::TooManyCharacters {
                    actual: 8_000,
                    removed: Vec::new(),
                },
                "Personal context is 8,000 characters. The limit is 2,000.".to_owned(),
            ),
            (
                "\u{200b}\n".repeat(cap + 5),
                PersonalContextTextError::Blank {
                    removed: (1..=cap + 5)
                        .map(|line| RemovedTextItem {
                            count: 1,
                            field: "text",
                            kind: RemovedTextKind::Hidden,
                            line,
                        })
                        .collect(),
                },
                capped_expected,
            ),
        ] {
            let err = sanitize_personal_context(&input).unwrap_err();
            assert_eq!(err, expected_err);
            assert_eq!(err.message().english(), expected_msg);
        }
        let cleaned =
            sanitize_personal_context("Ship<!-->\u{FE00}<!-->\u{FE01}<!-->\u{FE02}").unwrap();
        assert_eq!(cleaned.text, "Ship");
    }
}
