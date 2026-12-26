use std::iter;

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::HiddenRun;
use crate::cut::{Cut, CutUnit, count};
use crate::markdown::MarkdownText;
use crate::rendition::RenditionKind;
use crate::table::TableText;

// The design's cut; text split into many short spans can still pass the rendition's bound, so that is checked too.
pub const LINES_MAX_BYTES: usize = 1_000_000;

// The least JSON a span takes besides its text, so a count of it never refuses a text that fits.
pub const SPAN_COST: usize = 23;

/// Where a text's lines end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Breaks {
    /// Each LF separates two lines, so a text ending in one ends in an empty line.
    Separator,
    /// Each LF ends a line, a CR before it belongs to the break, and a last line without one counts.
    Terminator,
}

/// The most lines and bytes of a text that show.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LineLimits {
    #[builder(default = LINES_MAX_BYTES)]
    pub max_bytes: usize,
    #[builder(default = MAX_LINES)]
    pub max_lines: usize,
}

/// A text rendition's content, tagged by its `form`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum PreviewText {
    Lines(LinesText),
    Markdown(MarkdownText),
    Table(TableText),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Code,
    Emphasis,
    Hidden,
    Link,
    Strike,
    Strong,
}

/// The highlighting class of a span of code.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Token {
    Comment,
    Constant,
    Entity,
    Invalid,
    Keyword,
    Markup,
    Punctuation,
    Storage,
    String,
    Support,
    Variable,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Span {
    pub text: String,
    pub marks: Vec<Mark>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<Token>,
    /// Where a span marked `link` leads, as written.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

/// The `lines` of a text of `total_lines` lines and `total_bytes` bytes that starts with `kept`: its first
/// `limits.max_lines` lines within its first `limits.max_bytes` bytes, or, when the first line passes that, the whole
/// characters of those bytes with a `bytes` cut; spans split where `runs` begin and end, each run counted once on each
/// line it shows on.
/// `None` once the spans pass the text rendition's bound, before more of them are built.
pub fn lines(
    kept: &str,
    (total_lines, total_bytes): (u64, u64),
    runs: &[HiddenRun],
    breaks: Breaks,
    limits: LineLimits,
) -> Option<LinesText> {
    let shown = shown_lines(kept, (total_lines, total_bytes), breaks, limits);
    let merged = merged_runs(runs);
    let mut left = usize::try_from(RenditionKind::Text.bound_limit()).unwrap_or(usize::MAX);
    let mut lines = Vec::with_capacity(shown.lines.len());
    let mut hidden_runs = 0_usize;
    for (line, number) in shown.lines.iter().zip(1_u64..) {
        let start = count(line.start);
        let end = start.saturating_add(count(line.text.len()));
        let mut spans = Vec::new();
        for (part, hidden) in hidden_parts(line.text, start, runs_over(&merged, start, end)) {
            left = left.checked_sub(SPAN_COST + part.len())?;
            hidden_runs += usize::from(hidden);
            spans.push(Span {
                text: part.to_owned(),
                marks: if hidden {
                    vec![Mark::Hidden]
                } else {
                    Vec::new()
                },
                token: None,
                href: None,
            });
        }
        lines.push(Line { number, spans });
    }
    let text = LinesText::builder()
        .language(None)
        .lines(lines)
        .cut(shown.cut)
        .hidden_runs(hidden_runs)
        .build();
    Some(text)
}

/// The start of `kept` whose lines `lines` shows under the default limits, without the last one's break, and its cut.
pub fn shown_text(
    kept: &str,
    (total_lines, total_bytes): (u64, u64),
    breaks: Breaks,
) -> (&str, Option<Cut>) {
    let limits = LineLimits::default();
    let shown = shown_lines(kept, (total_lines, total_bytes), breaks, limits);
    let end = shown
        .lines
        .last()
        .map_or(0, |line| line.start + line.text.len());
    (kept.get(..end).unwrap_or_default(), shown.cut)
}

/// `text`, which starts at offset `start` of the whole text, in whole characters split where `runs`, sorted by start,
/// begin and end, each part with whether a run covers it; a run's edge inside a character moves out to the character's
/// edge, so the run hides it whole, and runs that overlap or touch make one part.
pub fn hidden_parts<'a>(
    text: &'a str,
    start: u64,
    runs: &'a [HiddenRun],
) -> impl Iterator<Item = (&'a str, bool)> {
    let end = start.saturating_add(count(text.len()));
    let mut covered = runs
        .iter()
        .filter(move |run| run.overlaps(start, end))
        .map(move |run| {
            text.floor_char_boundary(local(run.start, start))
                ..text.ceil_char_boundary(local(run.end, start))
        })
        .filter(|range| !range.is_empty())
        .peekable();
    let mut from = 0;
    iter::from_fn(move || {
        let mut to = from;
        while let Some(range) = covered.next_if(|range| range.start <= to) {
            to = to.max(range.end);
        }
        let hidden = to > from;
        if !hidden {
            to = covered.peek().map_or(text.len(), |range| range.start);
        }
        let part = text.get(from..to).filter(|part| !part.is_empty())?;
        from = to;
        Some((part, hidden))
    })
}

/// Core's runs, which may come in any order and overlap, merged where they overlap or touch, sorted by start.
pub fn merged_runs(runs: &[HiddenRun]) -> Vec<HiddenRun> {
    let mut sorted = runs.to_vec();
    sorted.sort_unstable_by_key(|run| run.start);
    let mut merged: Vec<HiddenRun> = Vec::with_capacity(sorted.len());
    for run in sorted {
        match merged.last_mut() {
            Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
            _ => merged.push(run),
        }
    }
    merged
}

/// The runs of `merged`, as `merged_runs` gives them, that overlap `start..end`.
pub fn runs_over(merged: &[HiddenRun], start: u64, end: u64) -> &[HiddenRun] {
    let rest = merged
        .get(merged.partition_point(|run| run.end <= start)..)
        .unwrap_or_default();
    rest.get(..rest.partition_point(|run| run.start < end))
        .unwrap_or_default()
}

const LINE_BREAK: char = '\n';
// Each line costs JSON of its own, so lines are capped as well as bytes.
pub(crate) const MAX_LINES: usize = 5_000;

impl Default for LineLimits {
    fn default() -> Self {
        Self::builder().build()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Line {
    pub number: u64,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LinesText {
    /// The language whose syntax colors the text, which office and plain text have none of.
    pub language: Option<String>,
    pub lines: Vec<Line>,
    pub cut: Option<Cut>,
    /// The hidden spans among the shown lines.
    pub hidden_runs: usize,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Shown<'a> {
    lines: Vec<ShownLine<'a>>,
    cut: Option<Cut>,
}

/// A shown line's text, without its line break, and the offset of its first byte in the whole text.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ShownLine<'a> {
    start: usize,
    text: &'a str,
}

/// The lines of `kept`, the start of a text of `total_bytes` bytes and `total_lines` lines, among its first
/// `limits.max_lines` that end within its first `limits.max_bytes` bytes; a first line past those is cut by bytes,
/// before a character it would split.
fn shown_lines(
    kept: &str,
    (total_lines, total_bytes): (u64, u64),
    breaks: Breaks,
    limits: LineLimits,
) -> Shown<'_> {
    let whole = count(kept.len()) >= total_bytes;
    if whole && kept.is_empty() {
        return Shown::builder().lines(Vec::new()).cut(None).build();
    }
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let rest = kept.get(start..).unwrap_or_default();
        let next = rest.find(LINE_BREAK).map(|at| start + at);
        let mut end = next.unwrap_or(kept.len());
        let before = kept.get(start..end).unwrap_or_default();
        if breaks == Breaks::Terminator && next.is_some() && before.ends_with('\r') {
            end -= 1;
        }
        // A line that runs to the end of a kept start may go on past it.
        let complete = next.is_some() || whole;
        if lines.len() == limits.max_lines || end > limits.max_bytes || !complete {
            if lines.is_empty() {
                return byte_cut(kept, total_bytes, limits.max_bytes);
            }
            break;
        }
        let text = kept.get(start..end).unwrap_or_default();
        lines.push(ShownLine { start, text });
        let Some(next) = next else {
            break;
        };
        start = next + LINE_BREAK.len_utf8();
        if breaks == Breaks::Terminator && whole && start == kept.len() {
            break;
        }
    }
    let shown = count(lines.len());
    let cut = (shown < total_lines).then(|| {
        Cut::builder()
            .shown(shown)
            .total(total_lines)
            .unit(CutUnit::Lines)
            .build()
    });
    Shown::builder().lines(lines).cut(cut).build()
}

/// `kept`'s first `max_bytes` bytes, back to a character boundary, as one line cut by bytes of the whole text.
fn byte_cut(kept: &str, total_bytes: u64, max_bytes: usize) -> Shown<'_> {
    let end = kept.floor_char_boundary(max_bytes);
    let line = ShownLine {
        start: 0,
        text: kept.get(..end).unwrap_or_default(),
    };
    let cut = Cut::builder()
        .shown(count(end))
        .total(total_bytes)
        .unit(CutUnit::Bytes)
        .build();
    Shown::builder().lines(vec![line]).cut(Some(cut)).build()
}

/// `offset` of the whole text as an offset in a part of it starting at `start`, 0 before the part.
fn local(offset: u64, start: u64) -> usize {
    usize::try_from(offset.saturating_sub(start)).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kept text as a prefix, a fill repeated a number of times and a suffix.
    type Kept = (&'static str, &'static str, usize, &'static str);

    /// Rationale, the kept text, the whole text's lines and bytes, then the shown lines' count, the last's start and
    /// length, and the cut.
    type LinesCase = (&'static str, Kept, u64, u64, ShownSummary);

    type ShownSummary = (usize, Option<(usize, usize)>, Option<Cut>);

    /// Rationale, the text, its start in the whole text, Core's runs and the spans as text and whether hidden.
    type SpanCase = (
        &'static str,
        &'static str,
        u64,
        &'static [(u64, u64)],
        &'static [(&'static str, bool)],
    );

    const LINES_CASES: [LinesCase; 10] = [
        (
            "an empty text shows no lines",
            ("", "", 0, ""),
            0,
            0,
            (0, None, None),
        ),
        (
            "a text without a line break is one line",
            ("ab", "", 0, ""),
            1,
            2,
            (1, Some((0, 2)), None),
        ),
        (
            "a text ending in a line break ends in an empty line",
            ("a\n", "", 0, ""),
            2,
            2,
            (2, Some((2, 0)), None),
        ),
        (
            "5,000 lines all show",
            ("", "x\n", 4_999, "x"),
            5_000,
            9_999,
            (5_000, Some((9_998, 1)), None),
        ),
        (
            "the 5,001st line is cut",
            ("", "x\n", 5_000, "x"),
            5_001,
            10_001,
            (
                5_000,
                Some((9_998, 1)),
                Some(cut(5_000, 5_001, CutUnit::Lines)),
            ),
        ),
        (
            "a line ending at the 1,000,000th byte shows",
            ("a\n", "x", 999_998, ""),
            2,
            1_000_000,
            (2, Some((2, 999_998)), None),
        ),
        (
            "a line ending past the 1,000,000th byte is cut",
            ("a\n", "x", 999_999, ""),
            2,
            1_000_001,
            (1, Some((0, 1)), Some(cut(1, 2, CutUnit::Lines))),
        ),
        (
            "a first line past 1,000,000 bytes is cut by bytes of the whole text, not of its kept start",
            ("", "x", 1_100_000, ""),
            3,
            5_000_000,
            (
                1,
                Some((0, 1_000_000)),
                Some(cut(1_000_000, 5_000_000, CutUnit::Bytes)),
            ),
        ),
        (
            "a byte cut ends before the character it would split",
            ("", "x", 999_999, "\u{E9}xxxxxxxxxx"),
            1,
            1_000_011,
            (
                1,
                Some((0, 999_999)),
                Some(cut(999_999, 1_000_011, CutUnit::Bytes)),
            ),
        ),
        (
            "a line running to the end of a kept start may go on past it, so it is not shown",
            ("a\nbc", "", 0, ""),
            3,
            10,
            (1, Some((0, 1)), Some(cut(1, 3, CutUnit::Lines))),
        ),
    ];

    const SPAN_CASES: [SpanCase; 10] = [
        (
            "a run inside the text hides just its bytes",
            "Visible white.",
            0,
            &[(8, 13)],
            &[("Visible ", false), ("white", true), (".", false)],
        ),
        (
            "runs are offsets in the whole text, so a text starting later shifts them",
            "ab",
            10,
            &[(11, 12)],
            &[("a", false), ("b", true)],
        ),
        (
            "a run that began before the text hides its start",
            "abcd",
            10,
            &[(5, 12)],
            &[("ab", true), ("cd", false)],
        ),
        (
            "a run past the text's end hides its tail",
            "abcd",
            0,
            &[(2, 99)],
            &[("ab", false), ("cd", true)],
        ),
        (
            "overlapping runs hide one span",
            "abcdef",
            0,
            &[(1, 4), (2, 5)],
            &[("a", false), ("bcde", true), ("f", false)],
        ),
        (
            "touching runs hide one span",
            "abcdef",
            0,
            &[(1, 3), (3, 5)],
            &[("a", false), ("bcde", true), ("f", false)],
        ),
        (
            "runs in any order hide the same bytes",
            "abcdef",
            0,
            &[(4, 5), (1, 2)],
            &[
                ("a", false),
                ("b", true),
                ("cd", false),
                ("e", true),
                ("f", false),
            ],
        ),
        (
            "a run ending inside another leaves the rest of the other hidden",
            "abcdef",
            0,
            &[(1, 5), (2, 3)],
            &[("a", false), ("bcde", true), ("f", false)],
        ),
        (
            "a run starting inside a character hides the whole character",
            "a\u{E9}b",
            0,
            &[(2, 3)],
            &[("a", false), ("\u{E9}", true), ("b", false)],
        ),
        (
            "a run ending inside a character hides the whole character",
            "\u{E9}b",
            0,
            &[(0, 1)],
            &[("\u{E9}", true), ("b", false)],
        ),
    ];

    #[test]
    fn shown_lines_cuts_at_line_or_byte_limit() {
        for (why, (prefix, fill, times, suffix), total_lines, total_bytes, expected) in LINES_CASES
        {
            let kept = [prefix, &fill.repeat(times), suffix].concat();
            let totals = (total_lines, total_bytes);
            let limits = LineLimits::default();
            let shown = shown_lines(&kept, totals, Breaks::Separator, limits);
            let last = shown.lines.last().map(|line| (line.start, line.text.len()));
            assert_eq!((shown.lines.len(), last, shown.cut), expected, "{why}");
        }
    }

    #[test]
    fn hidden_parts_joins_parts_alike_in_hiding() {
        for (why, text, start, runs, expected) in SPAN_CASES {
            let runs: Vec<HiddenRun> = runs.iter().map(|&(start, end)| run(start, end)).collect();
            let merged = merged_runs(&runs);
            let parts: Vec<(&str, bool)> = hidden_parts(text, start, &merged).collect();
            assert_eq!(parts, expected, "{why}");
        }
    }

    #[test]
    fn lines_ends_each_line_at_its_terminator() {
        // A CR before an LF leaves the line but keeps its offset, so a later run still lands.
        let runs = [run(1, 2), run(4, 5)];
        let limits = LineLimits::default();
        let text =
            lines("a\r\nbc\n", (2, 6), &runs, Breaks::Terminator, limits).expect("lines fit");
        let shown: Vec<Vec<(&str, bool)>> = text
            .lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| (span.text.as_str(), span.marks.contains(&Mark::Hidden)))
                    .collect()
            })
            .collect();
        assert_eq!(shown, [vec![("a", false)], vec![("b", false), ("c", true)]]);
        assert_eq!(text.cut, None);
        for ending in ["\n", "\r\n"] {
            let kept = format!("{}{ending}b", "x".repeat(LINES_MAX_BYTES));
            let total = (2, count(kept.len()));
            let text = lines(&kept, total, &[], Breaks::Terminator, limits).expect("lines fit");
            let expected = Some(cut(1, 2, CutUnit::Lines));
            assert_eq!((text.lines.len(), text.cut), (1, expected), "{ending:?}");
        }
    }

    const fn cut(shown: u64, total: u64, unit: CutUnit) -> Cut {
        Cut { shown, total, unit }
    }

    fn run(start: u64, end: u64) -> HiddenRun {
        HiddenRun::builder().start(start).end(end).build()
    }
}
