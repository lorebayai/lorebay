use icu_segmenter::GraphemeClusterSegmenter;
use typed_builder::TypedBuilder;

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OverLimit {
    pub actual: usize,
    pub limit: usize,
}

/// Returns the longest grapheme-aligned prefix within a Unicode scalar limit.
pub fn grapheme_prefix(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let end = grapheme_ends(text)
        .scan((0, limit), |(start, remaining), end| {
            let length = text[*start..end].chars().count();
            *remaining = remaining.checked_sub(length)?;
            *start = end;
            Some(end)
        })
        .last()
        .unwrap_or(0);
    &text[..end]
}

/// Measures Unicode scalar values, including whitespace.
pub fn check_length(text: &str, limit: usize) -> Result<(), OverLimit> {
    check_measured(text.chars().count(), limit)
}

/// Accepts text equal to the stored value regardless of its length.
pub fn check_changed(text: &str, stored: Option<&str>, limit: usize) -> Result<(), OverLimit> {
    check_changed_with(text, stored, limit, |value| value.chars().count())
}

/// Measures UTF-8 bytes.
pub fn check_bytes(text: &str, limit: usize) -> Result<(), OverLimit> {
    check_measured(text.len(), limit)
}

/// Accepts text equal to the stored value regardless of its byte length.
pub fn check_bytes_changed(
    text: &str,
    stored: Option<&str>,
    limit: usize,
) -> Result<(), OverLimit> {
    check_changed_with(text, stored, limit, str::len)
}

pub(crate) fn grapheme_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    GraphemeClusterSegmenter::new().segment_str(text).skip(1)
}

fn check_measured(actual: usize, limit: usize) -> Result<(), OverLimit> {
    if actual > limit {
        return Err(OverLimit { actual, limit });
    }
    Ok(())
}

fn check_changed_with(
    text: &str,
    stored: Option<&str>,
    limit: usize,
    measure: impl FnOnce(&str) -> usize,
) -> Result<(), OverLimit> {
    if stored == Some(text) {
        return Ok(());
    }
    check_measured(measure(text), limit)
}
