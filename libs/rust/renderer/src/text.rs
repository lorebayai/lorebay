use crate::HiddenRun;
use crate::convert::{ConvertError, failed};
use crate::cut::count;
use crate::lines::{Breaks, LineLimits, PreviewText, hidden_parts, lines, merged_runs, runs_over};
use crate::odf::{OdfText, SheetCells, ShownCell};
use crate::table::{TableSheet, table};

/// A document's or deck's text as `lines` JSON, with Core's `runs` marked; each LF separates two paragraphs.
pub(crate) fn lines_text(
    odf: &OdfText,
    runs: &[HiddenRun],
    limits: LineLimits,
) -> Result<Vec<u8>, ConvertError> {
    let text = &odf.text;
    let totals = (text.lines, text.len);
    let lines = lines(&text.kept, totals, runs, Breaks::Separator, limits)
        .ok_or_else(|| failed("the text passes its rendition's bound"))?;
    serde_json::to_vec(&PreviewText::Lines(lines)).map_err(failed)
}

/// A spreadsheet's text as `table` JSON: the rows the reader kept, with Core's `runs` cut out of each cell and each cut
/// part counted; the cut sums every sheet.
pub(crate) fn table_text(odf: &OdfText, runs: &[HiddenRun]) -> Result<Vec<u8>, ConvertError> {
    let merged = merged_runs(runs);
    let mut hidden_runs = 0;
    let sheets: Vec<TableSheet> = odf
        .sheets
        .iter()
        .map(|sheet| shown_sheet(sheet, &merged, &mut hidden_runs))
        .collect();
    serde_json::to_vec(&table(sheets, hidden_runs)).map_err(failed)
}

/// A sheet's shown rows with `runs` cut out of their cells, adding each cut part to `hidden_runs`.
fn shown_sheet(sheet: &SheetCells, runs: &[HiddenRun], hidden_runs: &mut usize) -> TableSheet {
    let rows: Vec<Vec<String>> = sheet
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| {
                    let (text, hidden) = visible_text(cell, runs);
                    *hidden_runs = hidden_runs.saturating_add(hidden);
                    text
                })
                .collect()
        })
        .collect();
    TableSheet::builder()
        .name(Some(sheet.name.clone()))
        .rows_total(sheet.rows_total)
        .columns_total(sheet.columns_total)
        .rows(rows)
        .build()
}

/// A cell's text with the parts `runs` hide cut out, and how many parts were cut.
fn visible_text(cell: &ShownCell, runs: &[HiddenRun]) -> (String, usize) {
    let end = cell.start.saturating_add(count(cell.text.len()));
    let mut shown = String::new();
    let mut cut = 0;
    for (part, hidden) in hidden_parts(&cell.text, cell.start, runs_over(runs, cell.start, end)) {
        if hidden {
            cut += 1;
        } else {
            shown.push_str(part);
        }
    }
    (shown, cut)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, io};

    use lorebay_config::Checks;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::config::{
        OutputSettings, TABLE_ROWS_RANGE, TABLE_SIZE_RANGE, TEXT_LINES_RANGE, TEXT_SIZE_RANGE,
    };
    use crate::job::ConvertLimits;
    use crate::lines::MAX_LINES;
    use crate::odf::TextSink;
    use crate::pack::{Pack, write_pack};
    use crate::wire::JSON;
    use crate::{FileKind, RenditionKind, SidecarConfig, odf};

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

    #[test]
    fn lines_text_marks_runs_on_each_line_they_touch() {
        for (why, text, runs, lines, hidden, cut) in mark_cases() {
            let runs: Vec<HiddenRun> = runs.iter().map(|&(start, end)| run(start, end)).collect();
            let json = lines_text(&odf_text(&text), &runs, LineLimits::default())
                .expect("lines always serialize");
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

    #[test]
    fn lines_text_stays_within_bound_at_top_of_ranges() {
        let max_bytes = usize::try_from(*TEXT_SIZE_RANGE.end()).expect("the top fits");
        let max_lines = *TEXT_LINES_RANGE.end();
        // Every byte is one JSON doubles, and as many runs as a request can give each split a line in three.
        let line = format!("{}\n", "\"".repeat(max_bytes / max_lines - 1));
        let runs: Vec<HiddenRun> = (0..10_000)
            .map(|number| number * count(line.len()) + 1)
            .map(|start| run(start, start + 1))
            .collect();
        let limits = LineLimits::builder()
            .max_bytes(max_bytes)
            .max_lines(max_lines)
            .build();

        let json = lines_text(&odf_text(&line.repeat(max_lines)), &runs, limits)
            .expect("the spans stay within the bound");

        assert!(packed_length(json) <= RenditionKind::Text.bound_limit());
    }

    #[test]
    fn table_text_stays_within_bound_at_top_of_ranges() -> io::Result<()> {
        let rows = *TABLE_ROWS_RANGE.end();
        let columns = usize::try_from(*TABLE_SIZE_RANGE.end()).expect("the top fits") / rows;

        let odf = read_quote_sheet(rows, columns)?;
        let json = table_text(&odf, &[]).expect("a table serializes");

        let shown = &odf.sheets[0].rows;
        assert_eq!((shown.len(), shown[rows - 1].len()), (rows, columns));
        assert!(packed_length(json) <= RenditionKind::Text.bound_limit());
        Ok(())
    }

    /// Reads, under the top `output.table_size` and `table_rows`, a sheet whose every cell is one `"`.
    fn read_quote_sheet(rows: usize, columns: usize) -> io::Result<OdfText> {
        let mut checks = Checks::new(Vec::new());
        let mut settings = SidecarConfig::default().check(&mut checks.root());
        settings.output = OutputSettings::builder()
            .table_size(*TABLE_SIZE_RANGE.end())
            .table_rows(*TABLE_ROWS_RANGE.end())
            .build();
        let sheet = format!(
            "<office:document><office:body><office:spreadsheet><table:table>\
             <table:table-row table:number-rows-repeated=\"{rows}\">\
             <table:table-cell table:number-columns-repeated=\"{columns}\"><text:p>&quot;</text:p>\
             </table:table-cell></table:table-row>\
             </table:table></office:spreadsheet></office:body></office:document>"
        );
        let path = env::temp_dir().join(format!("{}.fods", Uuid::now_v7()));
        fs::write(&path, sheet)?;
        let limits = ConvertLimits::new(&settings);
        let read = odf::read_flat(&path, FileKind::Spreadsheet, 0, &limits);
        fs::remove_file(&path)?;
        Ok(read.expect("the sheet is flat ODF"))
    }

    fn packed_length(json: Vec<u8>) -> u64 {
        let mut pack = Pack::default();
        pack.part("text", JSON, json);
        count(write_pack(pack).expect("a pack writes").len())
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

    fn run(start: u64, end: u64) -> HiddenRun {
        HiddenRun::builder().start(start).end(end).build()
    }
}
