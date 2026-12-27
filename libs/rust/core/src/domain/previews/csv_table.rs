use std::mem;
use std::ops::Range;

use csv_core::{ReadFieldResult, Reader};
use futures_util::StreamExt;
use lorebay_renderer::{
    Facts, PreviewText, RenditionKind, TABLE_MAX_BYTES, TABLE_MAX_ROWS, TableSheet, table,
};
use lorebay_storage::StorageError;
use tokio::task::spawn_blocking;

use super::super::agent_file_stores::{read_texts_stream, scanned_text_ref};
use super::super::file_scan::merged_hidden_spans;
use super::dispatch::AttemptFailure;
use super::renditions::{Rendition, pack_text};
use crate::entity::space_agent_file_version as version;
use crate::{FileStreams, PreviewWork};

/// The `text` rendition of a CSV version: its first 200 rows as a `table`, with hidden runs cut out and counted.
pub(super) async fn convert(
    streams: &FileStreams,
    row: &version::Model,
    work: PreviewWork,
) -> Result<Rendition, AttemptFailure> {
    let (location, size, chain) = scanned_text_ref(row)?.ok_or(StorageError::Corrupt)?;
    let key = streams.keys.for_read(&chain).await?;
    let mut texts = read_texts_stream(streams, &key, (&location, size), None).await?;
    let mut parser = CsvParser::new(work.table_cells);
    let mut runs = Vec::new();
    let mut received = 0_u64;
    while let Some(chunk) = texts.bytes.next().await {
        let chunk = chunk?;
        received = received.saturating_add(chunk.len() as u64);
        // Only shown rows need hidden runs, so a long file's later runs are never read or held.
        if parser.showing_row {
            texts.runs.read_through(&mut runs, received).await?;
            runs.retain(|run| run.end > parser.offset);
        } else {
            runs.clear();
        }
        parser.feed_chunk(&chunk, &merged_hidden_spans(&runs, texts.len)?)?;
    }
    if received != texts.asked {
        return Err(StorageError::Corrupt.into());
    }
    let (text, facts) = parser.finish(&merged_hidden_spans(&runs, texts.len)?)?;
    let bound = work.rendition_bound(RenditionKind::Text);
    spawn_blocking(move || pack_text(&text, facts, bound))
        .await
        .map_err(|error| AttemptFailure::Failed(error.into()))?
}

const BOM: &[u8] = b"\xEF\xBB\xBF";
const FIELD_BUF_LEN: usize = 8 * 1024;

struct CsvParser {
    reader: Reader,
    buf: [u8; FIELD_BUF_LEN],
    bom_buf: Option<Vec<u8>>,
    offset: u64,
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell_bytes: Vec<u8>,
    cell_counted: bool,
    in_hidden_run: bool,
    row_hidden_runs: usize,
    hidden_runs: usize,
    row_bytes: u64,
    shown_bytes: u64,
    shown_cells: u64,
    max_cells: u64,
    showing_row: bool,
    row_cells: u64,
    rows_total: u64,
    columns_total: u64,
}

impl CsvParser {
    fn new(max_cells: u64) -> Self {
        let mut reader = Reader::new();
        // Mark the reader as having read before any real data, so a second BOM right after a stripped leading one is not eaten too.
        let _ = reader.read_field(&[0], &mut []);
        Self {
            reader,
            buf: [0; FIELD_BUF_LEN],
            bom_buf: Some(Vec::with_capacity(BOM.len())),
            offset: 0,
            rows: Vec::new(),
            row: Vec::new(),
            cell_bytes: Vec::new(),
            cell_counted: false,
            in_hidden_run: false,
            row_hidden_runs: 0,
            hidden_runs: 0,
            row_bytes: 0,
            shown_bytes: 0,
            shown_cells: 0,
            max_cells,
            showing_row: true,
            row_cells: 0,
            rows_total: 0,
            columns_total: 0,
        }
    }

    fn feed_chunk(&mut self, chunk: &[u8], spans: &[Range<u64>]) -> Result<(), AttemptFailure> {
        let mut rest = chunk;
        if let Some(buf) = &mut self.bom_buf {
            let need = BOM.len().saturating_sub(buf.len());
            let take = rest.len().min(need);
            buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if buf.len() < BOM.len() {
                return Ok(());
            }
            self.flush_bom(spans)?;
        }
        self.feed_slice(self.offset, rest, spans)?;
        self.offset = self.offset.saturating_add(rest.len() as u64);
        Ok(())
    }

    fn flush_bom(&mut self, spans: &[Range<u64>]) -> Result<(), AttemptFailure> {
        let Some(buf) = self.bom_buf.take() else {
            return Ok(());
        };
        let skip = if buf.starts_with(BOM) { BOM.len() } else { 0 };
        self.feed_slice(skip as u64, &buf[skip..], spans)?;
        self.offset = buf.len() as u64;
        Ok(())
    }

    fn feed_slice(
        &mut self,
        mut offset: u64,
        mut bytes: &[u8],
        spans: &[Range<u64>],
    ) -> Result<(), AttemptFailure> {
        let mut next = spans.partition_point(|span| span.end <= offset);
        while !bytes.is_empty() {
            while spans.get(next).is_some_and(|span| span.end <= offset) {
                next += 1;
            }
            let end = offset.saturating_add(bytes.len() as u64);
            let (take, hidden) = match spans.get(next) {
                Some(span) if span.start <= offset => {
                    let len = span.end.saturating_sub(offset).min(bytes.len() as u64);
                    (usize::try_from(len).unwrap_or(usize::MAX), true)
                }
                Some(span) if span.start < end => {
                    let len = span.start.saturating_sub(offset);
                    (usize::try_from(len).unwrap_or(usize::MAX), false)
                }
                _ => (bytes.len(), false),
            };
            self.feed_piece(&bytes[..take], hidden)?;
            offset = offset.saturating_add(take as u64);
            bytes = &bytes[take..];
        }
        Ok(())
    }

    fn feed_piece(&mut self, mut piece: &[u8], hidden: bool) -> Result<(), AttemptFailure> {
        while !piece.is_empty() {
            let (res, nin, nout) = self.reader.read_field(piece, &mut self.buf);
            piece = &piece[nin..];
            self.handle_step(res, nout, hidden)?;
        }
        Ok(())
    }

    fn handle_step(
        &mut self,
        res: ReadFieldResult,
        nout: usize,
        hidden: bool,
    ) -> Result<(), AttemptFailure> {
        if self.showing_row && !self.cell_counted {
            let total_cells = self.shown_cells.saturating_add(self.row_cells);
            if total_cells >= self.max_cells {
                self.stop_showing();
            } else {
                self.cell_counted = true;
            }
        }
        if self.showing_row && nout > 0 {
            self.accept_bytes(nout, hidden);
        }
        if let ReadFieldResult::Field { record_end } = res {
            self.finish_cell(record_end)?;
        }
        Ok(())
    }

    fn accept_bytes(&mut self, nout: usize, hidden: bool) {
        if hidden {
            if !self.in_hidden_run {
                self.in_hidden_run = true;
                self.row_hidden_runs = self.row_hidden_runs.saturating_add(1);
            }
            return;
        }
        self.in_hidden_run = false;
        let used = self
            .shown_bytes
            .saturating_add(self.row_bytes)
            .saturating_add(self.cell_bytes.len() as u64)
            .saturating_add(nout as u64);
        if used > TABLE_MAX_BYTES {
            self.stop_showing();
            return;
        }
        self.cell_bytes.extend_from_slice(&self.buf[..nout]);
    }

    fn finish_cell(&mut self, record_end: bool) -> Result<(), AttemptFailure> {
        self.row_cells = self.row_cells.saturating_add(1);
        self.in_hidden_run = false;
        self.cell_counted = false;
        if self.showing_row {
            let cell = String::from_utf8(mem::take(&mut self.cell_bytes))
                .map_err(|_| StorageError::Corrupt)?;
            self.row_bytes = self.row_bytes.saturating_add(cell.len() as u64);
            self.row.push(cell);
        }
        if record_end {
            self.finish_row();
        }
        Ok(())
    }

    fn finish_row(&mut self) {
        self.rows_total = self.rows_total.saturating_add(1);
        self.columns_total = self.columns_total.max(self.row_cells);
        self.row_cells = 0;
        if self.showing_row {
            self.shown_bytes = self.shown_bytes.saturating_add(self.row_bytes);
            self.shown_cells = self.shown_cells.saturating_add(self.row.len() as u64);
            self.hidden_runs = self.hidden_runs.saturating_add(self.row_hidden_runs);
            self.rows.push(mem::take(&mut self.row));
            self.row_bytes = 0;
            self.row_hidden_runs = 0;
            if self.rows.len() >= TABLE_MAX_ROWS {
                self.stop_showing();
            }
        }
    }

    fn stop_showing(&mut self) {
        self.showing_row = false;
        self.row = Vec::new();
        self.cell_bytes = Vec::new();
        self.row_bytes = 0;
        self.row_hidden_runs = 0;
    }

    fn finish(mut self, spans: &[Range<u64>]) -> Result<(PreviewText, Facts), AttemptFailure> {
        self.flush_bom(spans)?;
        loop {
            let (res, _, nout) = self.reader.read_field(&[], &mut self.buf);
            self.handle_step(res.clone(), nout, false)?;
            if res == ReadFieldResult::End {
                break;
            }
        }
        let sheet = TableSheet::builder()
            .name(None)
            .rows_total(self.rows_total)
            .columns_total(self.columns_total)
            .rows(self.rows)
            .build();
        let facts = Facts::builder()
            .rows(self.rows_total)
            .columns(self.columns_total)
            .build();
        Ok((table(vec![sheet], self.hidden_runs), facts))
    }
}
