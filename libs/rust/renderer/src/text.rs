use std::ops::Range;

use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::HiddenRun;
use crate::convert::{ConvertError, failed};
use crate::cut::{Cut, CutUnit, count};
use crate::odf::OdfText;

// Even escaped and split into spans, 1,000,000 bytes of text stay within the text rendition's 8,000,000-byte bound.
pub(crate) const MAX_BYTES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mark {
    Hidden,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Span {
    pub(crate) text: String,
    pub(crate) marks: Vec<Mark>,
}

impl Span {
    pub(crate) fn is_hidden(&self) -> bool {
        self.marks.contains(&Mark::Hidden)
    }
}

/// A document's or deck's text as `lines` JSON: its first 5,000 lines within its first 1,000,000 bytes, or, when the
/// first line passes that, the whole characters of its first 1,000,000 bytes with a `bytes` cut; spans split where
/// Core's `runs` begin and end, each run counted once on each line it shows on.
pub(crate) fn lines_text(odf: &OdfText, runs: &[HiddenRun]) -> Result<Vec<u8>, ConvertError> {
    let text = &odf.text;
    let shown = shown_lines(&text.kept, text.lines, text.len);
    let merged = merged_runs(runs);
    let lines: Vec<Line> = shown
        .lines
        .iter()
        .zip(1_u64..)
        .map(|(line, number)| {
            let start = count(line.start);
            let end = start.saturating_add(count(line.text.len()));
            Line {
                number,
                spans: marked_spans(line.text, start, runs_over(&merged, start, end)),
            }
        })
        .collect();
    let hidden_runs = lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_hidden())
        .count();
    let text = LinesText::builder()
        .form(LINES_FORM)
        .language(None)
        .lines(lines)
        .cut(shown.cut)
        .hidden_runs(hidden_runs)
        .build();
    serde_json::to_vec(&text).map_err(failed)
}

/// `text`, which starts at offset `start` of the whole text, as spans split where `runs` begin and end, in whole
/// characters, those inside a run marked hidden; overlapping or touching runs make one span.
pub(crate) fn marked_spans(text: &str, start: u64, runs: &[HiddenRun]) -> Vec<Span> {
    let mut spans = Vec::new();
    for (range, hidden) in hidden_parts(text, start, runs) {
        if let Some(part) = text.get(range) {
            push_merged(&mut spans, part, hidden);
        }
    }
    spans
}

/// Core's runs, which may come in any order and overlap, merged where they overlap or touch, sorted by start.
pub(crate) fn merged_runs(runs: &[HiddenRun]) -> Vec<HiddenRun> {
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
pub(crate) fn runs_over(merged: &[HiddenRun], start: u64, end: u64) -> &[HiddenRun] {
    let rest = merged
        .get(merged.partition_point(|run| run.end <= start)..)
        .unwrap_or_default();
    rest.get(..rest.partition_point(|run| run.start < end))
        .unwrap_or_default()
}

const LINE_BREAK: char = '\n';
const LINES_FORM: &str = "lines";
// Each line costs JSON of its own, so lines are capped as well as bytes.
const MAX_LINES: usize = 5_000;

#[derive(Clone, Copy, Debug)]
enum Edge {
    Close,
    Open,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Line {
    number: u64,
    spans: Vec<Span>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LinesText {
    form: &'static str,
    /// The language whose syntax colors the text, which office text has none of.
    language: Option<String>,
    lines: Vec<Line>,
    cut: Option<Cut>,
    hidden_runs: usize,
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

/// The lines of `kept`, the start of a text of `total_bytes` bytes and `total_lines` lines, among its first 5,000 that
/// end within its first 1,000,000 bytes; a first line past those is cut by bytes, before a character it would split.
fn shown_lines(kept: &str, total_lines: u64, total_bytes: u64) -> Shown<'_> {
    let whole = count(kept.len()) >= total_bytes;
    if whole && kept.is_empty() {
        return Shown::builder().lines(Vec::new()).cut(None).build();
    }
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let rest = kept.get(start..).unwrap_or_default();
        let next = rest.find(LINE_BREAK).map(|at| start + at);
        let end = next.unwrap_or(kept.len());
        // A line that runs to the end of a kept start may go on past it.
        let complete = next.is_some() || whole;
        if lines.len() == MAX_LINES || end > MAX_BYTES || !complete {
            if lines.is_empty() {
                return byte_cut(kept, total_bytes);
            }
            break;
        }
        let text = kept.get(start..end).unwrap_or_default();
        lines.push(ShownLine { start, text });
        let Some(next) = next else {
            break;
        };
        start = next + LINE_BREAK.len_utf8();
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

/// `kept`'s first 1,000,000 bytes, back to a character boundary, as one line cut by bytes of the whole text.
fn byte_cut(kept: &str, total_bytes: u64) -> Shown<'_> {
    let end = kept.floor_char_boundary(MAX_BYTES);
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

/// `text`'s parts, from offset `start` of the whole text, split at each edge of the `runs` over it, each with whether a
/// run covers it; an edge inside a character moves out to the character's edge, so the run hides it whole.
fn hidden_parts(text: &str, start: u64, runs: &[HiddenRun]) -> Vec<(Range<usize>, bool)> {
    let end = start.saturating_add(count(text.len()));
    let mut edges = Vec::new();
    for run in runs.iter().filter(|run| run.overlaps(start, end)) {
        edges.push((
            text.floor_char_boundary(local(run.start, start)),
            Edge::Open,
        ));
        edges.push((text.ceil_char_boundary(local(run.end, start)), Edge::Close));
    }
    edges.sort_unstable_by_key(|&(at, _)| at);
    let mut parts = Vec::new();
    let (mut from, mut depth) = (0, 0_i64);
    for (at, edge) in edges {
        if at > from {
            parts.push((from..at, depth > 0));
            from = at;
        }
        depth += match edge {
            Edge::Close => -1,
            Edge::Open => 1,
        };
    }
    if from < text.len() {
        parts.push((from..text.len(), depth > 0));
    }
    parts
}

/// `offset` of the whole text as an offset in a part of it starting at `start`, 0 before the part.
fn local(offset: u64, start: u64) -> usize {
    usize::try_from(offset.saturating_sub(start)).unwrap_or(usize::MAX)
}

fn push_merged(spans: &mut Vec<Span>, text: &str, hidden: bool) {
    if let Some(last) = spans.last_mut()
        && last.is_hidden() == hidden
    {
        last.text.push_str(text);
        return;
    }
    let marks = if hidden {
        vec![Mark::Hidden]
    } else {
        Vec::new()
    };
    spans.push(Span {
        text: text.to_owned(),
        marks,
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::odf::TextSink;

    /// A kept text as a prefix, a fill repeated a number of times and a suffix.
    type Kept = (&'static str, &'static str, usize, &'static str);

    /// Rationale, the kept text, the whole text's lines and bytes, then the shown lines' count, the last's start and
    /// length, and the cut.
    type LinesCase = (&'static str, Kept, u64, u64, ShownSummary);

    /// Rationale, the whole text, Core's runs, each line's spans as text and whether hidden, the hidden spans counted
    /// and the JSON's cut.
    type MarkCase = (
        &'static str,
        String,
        Vec<(u64, u64)>,
        Vec<Vec<(String, bool)>>,
        usize,
        Value,
    );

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
            let shown = shown_lines(&kept, total_lines, total_bytes);
            let last = shown.lines.last().map(|line| (line.start, line.text.len()));
            assert_eq!((shown.lines.len(), last, shown.cut), expected, "{why}");
        }
    }

    #[test]
    fn marked_spans_joins_parts_alike_in_hiding() {
        for (why, text, start, runs, expected) in SPAN_CASES {
            let runs: Vec<HiddenRun> = runs.iter().map(|&(start, end)| run(start, end)).collect();
            let spans = marked_spans(text, start, &runs);
            let spans: Vec<(&str, bool)> = spans
                .iter()
                .map(|span| (span.text.as_str(), span.is_hidden()))
                .collect();
            assert_eq!(spans, expected, "{why}");
        }
    }

    #[test]
    fn lines_text_marks_runs_on_each_line_they_touch() {
        for (why, text, runs, lines, hidden, cut) in mark_cases() {
            let runs: Vec<HiddenRun> = runs.iter().map(|&(start, end)| run(start, end)).collect();
            let json = lines_text(&odf_text(&text), &runs).expect("lines always serialize");
            let expected = json!({
                "form": "lines",
                "language": null,
                "lines": numbered(&lines),
                "cut": cut,
                "hidden_runs": hidden,
            });
            let answered: Value = serde_json::from_slice(&json).expect("lines text is JSON");
            assert_eq!(answered, expected, "{why}");
        }
    }

    fn mark_cases() -> Vec<MarkCase> {
        vec![
            (
                "a run crossing a line break hides each side, counted on each line",
                "ab\ncd".to_owned(),
                vec![(1, 4)],
                spans(&[&[("a", false), ("b", true)], &[("c", true), ("d", false)]]),
                2,
                Value::Null,
            ),
            (
                "a run over a line break alone hides nothing shown and counts nowhere",
                "ab\ncd".to_owned(),
                vec![(2, 3)],
                spans(&[&[("ab", false)], &[("cd", false)]]),
                0,
                Value::Null,
            ),
            (
                "overlapping runs in any order count once",
                "abcdef".to_owned(),
                vec![(3, 5), (1, 4)],
                spans(&[&[("a", false), ("bcde", true), ("f", false)]]),
                1,
                Value::Null,
            ),
            (
                "a trailing empty paragraph, which the reader counts as a line, shows as an empty last line, not a cut",
                "a\n".to_owned(),
                Vec::new(),
                spans(&[&[("a", false)], &[]]),
                0,
                Value::Null,
            ),
            (
                "a run holding a shorter one still hides the line after it",
                "abcd\nefgh".to_owned(),
                vec![(1, 2), (0, 8)],
                spans(&[&[("abcd", true)], &[("efg", true), ("h", false)]]),
                2,
                Value::Null,
            ),
            (
                "an empty line inside a run has no spans",
                "a\n\nb".to_owned(),
                vec![(0, 4)],
                spans(&[&[("a", true)], &[], &[("b", true)]]),
                2,
                Value::Null,
            ),
            (
                "lines past the 5,000th leave the text and are cut",
                ["x"; MAX_LINES + 1].join("\n"),
                Vec::new(),
                vec![vec![("x".to_owned(), false)]; MAX_LINES],
                0,
                json!({"shown": 5_000, "total": 5_001, "unit": "lines"}),
            ),
        ]
    }

    fn odf_text(text: &str) -> OdfText {
        let mut sink = TextSink::builder()
            .kept(String::new())
            .len(0_u64)
            .lines(0_u64)
            .keep(usize::MAX)
            .build();
        sink.push(text, 1);
        OdfText::builder()
            .text(sink)
            .runs(Vec::new())
            .places(Vec::new())
            .paragraph_starts(Vec::new())
            .sheets(Vec::new())
            .build()
    }

    fn numbered(lines: &[Vec<(String, bool)>]) -> Value {
        lines
            .iter()
            .zip(1_u64..)
            .map(|(spans, number)| {
                let spans: Vec<Value> = spans
                    .iter()
                    .map(|(text, hidden)| {
                        let marks: &[&str] = if *hidden { &["hidden"] } else { &[] };
                        json!({"text": text, "marks": marks})
                    })
                    .collect();
                json!({"number": number, "spans": spans})
            })
            .collect()
    }

    fn spans(lines: &[&[(&str, bool)]]) -> Vec<Vec<(String, bool)>> {
        lines
            .iter()
            .map(|spans| {
                spans
                    .iter()
                    .map(|&(text, hidden)| (text.to_owned(), hidden))
                    .collect()
            })
            .collect()
    }

    const fn cut(shown: u64, total: u64, unit: CutUnit) -> Cut {
        Cut { shown, total, unit }
    }

    fn run(start: u64, end: u64) -> HiddenRun {
        HiddenRun::builder().start(start).end(end).build()
    }
}
