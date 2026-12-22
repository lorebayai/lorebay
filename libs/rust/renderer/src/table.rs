use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::HiddenRun;
use crate::convert::{ConvertError, failed};
use crate::cut::{Cut, CutUnit, count};
use crate::lines::{Span, marked_spans, merged_runs, runs_over};
use crate::odf::{OdfText, SheetCells, ShownCell};

/// A spreadsheet's text as `table` JSON: each sheet's first 200 rows, none from the row that would pass 1,000,000 bytes
/// of cell text or 1,000,000 cells on, with Core's `runs` cut out of each cell and each cut part counted; the cut sums
/// every sheet.
pub(crate) fn table_text(odf: &OdfText, runs: &[HiddenRun]) -> Result<Vec<u8>, ConvertError> {
    let merged = merged_runs(runs);
    let mut hidden_runs = 0;
    let sheets: Vec<Sheet> = odf
        .sheets
        .iter()
        .map(|sheet| shown_sheet(sheet, &merged, &mut hidden_runs))
        .collect();
    let (shown, total) = odf
        .sheets
        .iter()
        .fold((0_u64, 0_u64), |(shown, total), sheet| {
            (
                shown.saturating_add(count(sheet.rows.len())),
                total.saturating_add(sheet.rows_total),
            )
        });
    let cut = (shown < total).then(|| {
        Cut::builder()
            .shown(shown)
            .total(total)
            .unit(CutUnit::Rows)
            .build()
    });
    let text = TableText::builder()
        .form(TABLE_FORM)
        .sheets(sheets)
        .cut(cut)
        .hidden_runs(hidden_runs)
        .build();
    serde_json::to_vec(&text).map_err(failed)
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Sheet {
    name: String,
    rows_total: u64,
    columns_total: u64,
    rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TableText {
    form: &'static str,
    sheets: Vec<Sheet>,
    cut: Option<Cut>,
    hidden_runs: usize,
}

const TABLE_FORM: &str = "table";

/// A sheet's shown rows with `runs` cut out of their cells, adding each cut part to `hidden_runs`.
fn shown_sheet(sheet: &SheetCells, runs: &[HiddenRun], hidden_runs: &mut usize) -> Sheet {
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
    Sheet::builder()
        .name(sheet.name.clone())
        .rows_total(sheet.rows_total)
        .columns_total(sheet.columns_total)
        .rows(rows)
        .build()
}

/// A cell's text with the parts `runs` hide cut out, and how many parts were cut.
fn visible_text(cell: &ShownCell, runs: &[HiddenRun]) -> (String, usize) {
    let end = cell.start.saturating_add(count(cell.text.len()));
    let (hidden, shown): (Vec<Span>, Vec<Span>) =
        marked_spans(&cell.text, cell.start, runs_over(runs, cell.start, end))
            .into_iter()
            .partition(Span::is_hidden);
    (
        shown.into_iter().map(|span| span.text).collect(),
        hidden.len(),
    )
}
