use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::PreviewText;
use crate::cut::{Cut, CutUnit, count};

// Even escaped, 1,000,000 bytes of cell text stay within the text rendition's 8,000,000-byte bound.
pub const TABLE_MAX_BYTES: u64 = 1_000_000;
// The table form shows a sheet's or CSV's first 200 rows.
pub const TABLE_MAX_ROWS: usize = 200;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TableSheet {
    pub name: Option<String>,
    pub rows_total: u64,
    pub columns_total: u64,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TableText {
    pub sheets: Vec<TableSheet>,
    pub cut: Option<Cut>,
    pub hidden_runs: usize,
}

/// Builds a `table` text rendition from `sheets`, setting `cut` when any sheet omits rows.
pub fn table(sheets: Vec<TableSheet>, hidden_runs: usize) -> PreviewText {
    let (shown, total) = sheets.iter().fold((0_u64, 0_u64), |(shown, total), sheet| {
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
    PreviewText::Table(
        TableText::builder()
            .sheets(sheets)
            .cut(cut)
            .hidden_runs(hidden_runs)
            .build(),
    )
}
