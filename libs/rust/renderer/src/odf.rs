use std::borrow::Cow;
use std::fs::File;
use std::io::BufReader;
use std::iter;
use std::ops::Range;
use std::path::Path;

use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use typed_builder::TypedBuilder;

use crate::convert::{ConvertError, failed};
use crate::cut::count;
use crate::hidden::{character_runs, push_merged};
use crate::job::ConvertLimits;
use crate::odf_shape::{Geometry, off_page};
use crate::odf_style::{
    Family, MasterPage, PageLayout, PropertiesOf, Props, Rgb, SCRIPTS, Script, Styles, WHITE,
    family, hidden_kind, script,
};
use crate::{ExtractedRun, FileKind, HiddenKind};

pub(crate) const HEADING: &str = "text:h";
pub(crate) const PARAGRAPH: &str = "text:p";
pub(crate) const TRACKED_CHANGES: [&str; 2] = ["table:tracked-changes", "text:tracked-changes"];

/// An office file's text as its flat ODF gives it, with the runs a reader would not see and where its parts start.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OdfText {
    pub(crate) text: TextSink,
    /// Runs over the kept text only, sorted by start, then end.
    pub(crate) runs: Vec<ExtractedRun>,
    /// Where each slide or sheet starts, for those starting within the first `keep` bytes.
    pub(crate) places: Vec<u64>,
    /// Where each body paragraph of a document starts, in document order, for those starting within the first
    /// `keep` bytes.
    pub(crate) paragraph_starts: Vec<u64>,
    pub(crate) sheets: Vec<SheetCells>,
}

/// A sheet's name, its used extent and the cells of its first rows.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SheetCells {
    pub(crate) name: String,
    pub(crate) rows_total: u64,
    pub(crate) columns_total: u64,
    /// Each row's cells up to its last with text, for the first `output.table_rows` rows; rows stop for good, in this
    /// sheet and every later one, at the row that would take the shown cells past `output.table_size` bytes or as many
    /// cells.
    pub(crate) rows: Vec<Vec<ShownCell>>,
}

/// A shown cell's own text and the offset of its first byte in the whole text.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ShownCell {
    pub(crate) text: String,
    pub(crate) start: u64,
}

/// Text pushed in parts: its start kept, its whole length and lines counted.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TextSink {
    /// The text's first bytes, in whole parts, each pushed while fewer than `keep` bytes were kept.
    pub(crate) kept: String,
    pub(crate) len: u64,
    /// The whole text's line breaks plus one, or 0 when it is empty.
    pub(crate) lines: u64,
    pub(crate) keep: usize,
}

impl TextSink {
    /// Adds `times` copies of `s`, counting every copy and keeping them while fewer than `keep` bytes are kept.
    pub(crate) fn push(&mut self, s: &str, times: u64) {
        self.add(s, Part::of(s), times);
    }

    fn new(keep: usize) -> Self {
        Self {
            kept: String::new(),
            len: 0,
            lines: 0,
            keep,
        }
    }

    /// Adds `times` copies of `part`, keeping whole copies of `kept`, the part's kept start, while fewer than `keep`
    /// bytes are kept; returns how many copies it kept.
    fn add(&mut self, kept: &str, part: Part, times: u64) -> u64 {
        if part.len == 0 || times == 0 {
            return 0;
        }
        if self.len == 0 {
            self.lines = 1;
        }
        self.len = self.len.saturating_add(part.len.saturating_mul(times));
        self.lines = self.lines.saturating_add(part.breaks.saturating_mul(times));
        let room = self.keep.saturating_sub(self.kept.len());
        if room == 0 || kept.is_empty() {
            return 0;
        }
        let copies = usize::try_from(times)
            .unwrap_or(usize::MAX)
            .min(room.div_ceil(kept.len()));
        self.kept.extend(iter::repeat_n(kept, copies));
        count(copies)
    }

    fn breaks(&self) -> u64 {
        self.lines.saturating_sub(u64::from(self.len > 0))
    }

    pub(crate) fn whole(&self) -> bool {
        count(self.kept.len()) == self.len
    }
}

/// Reads a flat ODF file LibreOffice wrote: its body's text by `file_kind`, keeping the first `keep` bytes, with the
/// runs its styles hide; fails on a document type declaration, an unknown entity, malformed XML, styles past
/// `limits.styles`, elements nested over 10,000 deep, or no body.
pub(crate) fn read_flat(
    path: &Path,
    file_kind: FileKind,
    keep: usize,
    limits: &ConvertLimits,
) -> Result<OdfText, ConvertError> {
    let mut reader = Reader::from_reader(BufReader::new(File::open(path).map_err(failed)?));
    let mut flat = Flat::new(file_kind, keep, limits);
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).map_err(failed)? {
            Event::Start(element) => flat.open(&element)?,
            Event::Empty(element) => {
                flat.open(&element)?;
                flat.close();
            }
            Event::End(_) => flat.close(),
            Event::Text(text) => flat.characters(&text.xml10_content()),
            Event::CData(data) => flat.characters(&data.xml10_content()),
            Event::GeneralRef(reference) => flat.characters(&resolve(&reference)?),
            Event::DocType(_) => return Err(failed("the flat file declares a document type")),
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
        buffer.clear();
    }
    flat.finish()
}

/// The value of `element`'s attribute `name`, with its entities resolved and its whitespace normalized.
pub(crate) fn attribute(element: &BytesStart, name: &str) -> Result<Option<String>, ConvertError> {
    element
        .try_get_attribute(name)
        .map_err(failed)?
        .map(|attribute| {
            attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map(Cow::into_owned)
                .map_err(failed)
        })
        .transpose()
}

const ANCHOR_PAGE: &str = "page";
const ANCHOR_TYPE: &str = "text:anchor-type";
const ANNOTATION: &str = "office:annotation";
// Stands in for each character of a string or quoted name, where no function name or call can start.
const BLANK: char = ' ';
// Elements whose own character data is layout whitespace, not text, even inside a paragraph.
const BLOCK_PREFIXES: [&str; 8] = [
    "chart:", "dr3d:", "draw:", "form:", "math:", "office:", "svg:", "table:",
];
const BODY: &str = "office:body";
const COLUMN: &str = "table:table-column";
const COLUMN_GROUPS: [&str; 3] = [
    "table:table-column-group",
    "table:table-columns",
    "table:table-header-columns",
];
const COLUMNS_REPEATED: &str = "table:number-columns-repeated";
// Spreadsheet functions that read the clock, which LibreOffice recalculates at each conversion.
const CLOCK_FUNCTIONS: [&str; 2] = ["NOW", "TODAY"];
const DATE: &str = "text:date";
// What a date field that updates itself shows, since LibreOffice rewrites its stored value at each conversion.
const DATE_STAND_IN: &str = "[date]";
const DEFAULT_CELL_STYLE: &str = "table:default-cell-style-name";
const DEFAULT_STYLE: &str = "style:default-style";
const DISPLAY: &str = "text:display";
const DISPLAY_NONE: &str = "none";
const DRAW_PAGE: &str = "draw:page";
const DRAW_STYLE: &str = "draw:style-name";
const FIXED: &str = "text:fixed";
const FIXED_TRUE: &str = "true";
const FORMULA: &str = "table:formula";
const GROUP: &str = "draw:g";
// A row or column a person collapsed, or one a filter leaves out, shows none of its cells.
const HIDDEN_VISIBILITIES: [&str; 2] = ["collapse", "filter"];
const LINE_BREAK: &str = "text:line-break";
const LINK: &str = "text:a";
const MASTER_PAGE: &str = "style:master-page";
const MASTER_PAGE_NAME: &str = "draw:master-page-name";
// The input is untrusted and read without recursion; LibreOffice nests elements far less deeply.
const MAX_DEPTH: usize = 10_000;
const NOTE_BODY: &str = "text:note-body";
const NOTES: &str = "presentation:notes";
const PAGE_LAYOUT: &str = "style:page-layout";
const PAGE_LAYOUT_NAME: &str = "style:page-layout-name";
const PAGE_LAYOUT_PROPERTIES: &str = "style:page-layout-properties";
const PARENT_STYLE: &str = "style:parent-style-name";
const PRESENTATION_STYLE: &str = "presentation:style-name";
const PROPERTIES: [(&str, PropertiesOf); 7] = [
    ("loext:graphic-properties", PropertiesOf::Area),
    ("style:drawing-page-properties", PropertiesOf::Area),
    ("style:graphic-properties", PropertiesOf::Area),
    ("style:paragraph-properties", PropertiesOf::Area),
    ("style:table-cell-properties", PropertiesOf::Area),
    ("style:table-properties", PropertiesOf::Area),
    ("style:text-properties", PropertiesOf::Text),
];
const ROW: &str = "table:table-row";
const ROW_GROUPS: [&str; 3] = [
    "table:table-header-rows",
    "table:table-row-group",
    "table:table-rows",
];
const ROWS_REPEATED: &str = "table:number-rows-repeated";
// The draw shapes that can hold text, each placed by its own box or ends.
const SHAPES: [&str; 13] = [
    "draw:caption",
    "draw:circle",
    "draw:connector",
    "draw:custom-shape",
    "draw:ellipse",
    "draw:frame",
    "draw:line",
    "draw:measure",
    "draw:path",
    "draw:polygon",
    "draw:polyline",
    "draw:rect",
    "draw:regular-polygon",
];
const SHEET: &str = "table:table";
const SHEET_NAME: &str = "table:name";
const SPACE: &str = "text:s";
const SPACE_COUNT: &str = "text:c";
const SPAN: &str = "text:span";
const SPREADSHEET: &str = "office:spreadsheet";
const STYLE: &str = "style:style";
const STYLE_FAMILY: &str = "style:family";
const STYLE_NAME: &str = "style:name";
const STYLE_SECTIONS: [&str; 3] = [
    "office:automatic-styles",
    "office:master-styles",
    "office:styles",
];
const TAB: &str = "text:tab";
const TABLE_CELLS: [&str; 2] = ["table:covered-table-cell", "table:table-cell"];
const TABLE_STYLE: &str = "table:style-name";
const TEXT_BLOCKS: [&str; 4] = [
    "text:list",
    "text:list-header",
    "text:list-item",
    "text:section",
];
const TEXT_STYLE: &str = "text:style-name";
const TIME: &str = "text:time";
// What a time field that updates itself shows, since LibreOffice rewrites its stored value at each conversion.
const TIME_STAND_IN: &str = "[time]";
const VISIBILITY: &str = "table:visibility";

/// Each script class with the hidden kind of its text, if it is hidden.
type ScriptKinds = [(Script, Option<HiddenKind>); SCRIPTS.len()];

/// What a pending style element becomes when it ends.
#[derive(Clone, Debug)]
enum Draft {
    Layout(String, PageLayout),
    Style(StyleDraft),
}

/// Where the current line stands: none begun, ended by a paragraph, begun with nothing on it, or being written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LineState {
    Absent,
    Ended,
    Fresh,
    Open,
}

/// What an open element is to the reader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Block,
    Body,
    Cell,
    Group,
    Inline,
    PageLayout,
    Paragraph,
    Root,
    Row,
    Rows,
    Sheet,
    Style,
    StyleSection,
}

/// The shown cells' bounds, how much of them the rows shown so far use, and whether a row has passed them.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Budget {
    most_rows: usize,
    // Empty repeated cells cost no text, so shown cells stop at as many as the shown text's bytes.
    most_bytes: u64,
    bytes: u64,
    cells: u64,
    exhausted: bool,
}

/// The cell being read: its first column, how many columns it repeats over and its text.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CellText {
    column: u64,
    repeat: u64,
    lines: Lines,
}

/// Columns `start..end` of a sheet, whose cells without a style take `style`.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ColumnStyle {
    start: u64,
    end: u64,
    style: String,
}

/// The reader's state between events.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Flat {
    file_kind: FileKind,
    keep: usize,
    styles: Styles,
    styles_read: usize,
    max_styles: usize,
    draft: Option<Draft>,
    stack: Vec<Frame>,
    skipping: usize,
    text: Lines,
    places: Vec<u64>,
    paragraph_starts: Vec<u64>,
    sheet: Option<Sheet>,
    sheets: Vec<SheetCells>,
    budget: Budget,
    /// What lies beneath the current page or slide where nothing on it is filled.
    page_ground: Option<Rgb>,
    body_opened: bool,
}

/// An open element: its role, the properties its text and new paragraphs take, what lies beneath it, the page the
/// shapes in it are measured against, whether it lies off that page and whether a hidden section, slide, sheet or row
/// holds it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Frame {
    role: Role,
    props: Props,
    base: Props,
    ground: Option<Rgb>,
    page: Option<(f64, f64)>,
    off_page: bool,
    hidden: bool,
}

/// Text, written line by line, with its hidden runs.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Lines {
    piece: Piece,
    state: LineState,
}

/// One part's length in bytes and its line breaks.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Part {
    len: u64,
    breaks: u64,
}

/// Text with its hidden runs, their offsets counted from the text's start.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Piece {
    sink: TextSink,
    runs: Vec<ExtractedRun>,
}

/// The row being read: where it starts, how often it repeats, its default cell style and its text so far, with
/// its shown cells' offsets counted from the row's start (None when the row is not shown).
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Row {
    index: u64,
    repeat: u64,
    style: Option<String>,
    piece: Piece,
    next_column: u64,
    last_column: Option<u64>,
    shown: Option<Vec<ShownCell>>,
    shown_bytes: u64,
    cell: Option<CellText>,
}

/// The sheet being read.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Sheet {
    cells: SheetCells,
    columns: Vec<ColumnStyle>,
    /// The hidden columns, as disjoint ranges in order.
    hidden_columns: Vec<Range<u64>>,
    next_column: u64,
    next_row: u64,
    last_row: Option<u64>,
    row: Option<Row>,
}

/// A `style:style` or `style:default-style` (no name) being read.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StyleDraft {
    family: Family,
    name: Option<String>,
    parent: Option<String>,
    props: Props,
}

impl Budget {
    /// Whether `bytes` more of shown text and `cells` more shown cells stay within the bounds.
    fn fits(&self, bytes: u64, cells: u64) -> bool {
        self.bytes.saturating_add(bytes) <= self.most_bytes
            && self.cells.saturating_add(cells) <= self.most_bytes
    }

    fn spend(&mut self, bytes: u64, cells: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.cells = self.cells.saturating_add(cells);
    }
}

impl Flat {
    fn new(file_kind: FileKind, keep: usize, limits: &ConvertLimits) -> Self {
        Self {
            file_kind,
            keep,
            styles: Styles::default(),
            styles_read: 0,
            max_styles: limits.styles,
            draft: None,
            stack: Vec::new(),
            skipping: 0,
            text: Lines::new(keep),
            places: Vec::new(),
            paragraph_starts: Vec::new(),
            sheet: None,
            sheets: Vec::new(),
            budget: Budget {
                most_rows: limits.output.table_rows,
                most_bytes: limits.output.table_size,
                ..Budget::default()
            },
            page_ground: Some(WHITE),
            body_opened: false,
        }
    }

    fn open(&mut self, element: &BytesStart) -> Result<(), ConvertError> {
        if self.stack.len().saturating_add(self.skipping) >= MAX_DEPTH {
            return Err(failed(format!(
                "the flat file nests elements over {MAX_DEPTH} deep"
            )));
        }
        if self.skipping > 0 {
            self.skipping = self.skipping.saturating_add(1);
            return Ok(());
        }
        let name = element.name().into_inner();
        let opened = match self.stack.last().map(|frame| frame.role) {
            None => Some(Frame::root()),
            Some(Role::Root) => self.open_section(name),
            Some(Role::StyleSection) => self.open_style(name, element)?,
            Some(Role::Style) => self.read_properties(name, element)?,
            Some(Role::PageLayout) => self.read_layout(name, element)?,
            Some(Role::Body) if self.file_kind == FileKind::Spreadsheet => {
                self.open_workbook_part(name, element)?
            }
            Some(Role::Sheet | Role::Rows) => self.open_sheet_part(name, element)?,
            Some(Role::Row) => self.open_cell(name, element)?,
            Some(role) if self.file_kind == FileKind::Spreadsheet => {
                self.open_cell_content(role, name, element)?
            }
            Some(role) => self.open_body(role, name, element)?,
        };
        match opened {
            Some(frame) => self.stack.push(frame),
            None => self.skipping = 1,
        }
        Ok(())
    }

    fn close(&mut self) {
        if self.skipping > 0 {
            self.skipping = self.skipping.saturating_sub(1);
            return;
        }
        let Some(frame) = self.stack.pop() else {
            return;
        };
        match frame.role {
            Role::Cell => self.finish_cell(),
            Role::Paragraph => {
                if let Some(lines) = self.lines() {
                    lines.end_paragraph();
                }
            }
            Role::PageLayout | Role::Style => self.finish_style(),
            Role::Row => self.finish_row(),
            Role::Sheet => self.finish_sheet(),
            Role::Block
            | Role::Body
            | Role::Group
            | Role::Inline
            | Role::Root
            | Role::Rows
            | Role::StyleSection => {}
        }
    }

    fn characters(&mut self, text: &str) {
        if self.skipping > 0 {
            return;
        }
        let Some(frame) = self.stack.last() else {
            return;
        };
        if !matches!(frame.role, Role::Inline | Role::Paragraph) {
            return;
        }
        let kinds = frame.script_kinds();
        self.write_text(text, kinds);
    }

    /// Writes `text` where body text goes, each part of one script class hidden by that class's kind.
    fn write_text(&mut self, text: &str, kinds: ScriptKinds) {
        let Some(lines) = self.lines() else {
            return;
        };
        let [(_, first), ..] = kinds;
        if kinds.iter().all(|&(_, kind)| kind == first) {
            lines.write(text, 1, first);
            return;
        }
        for (segment, script) in script_segments(text) {
            let kind = kinds
                .iter()
                .find(|&&(of, _)| of == script)
                .and_then(|&(_, kind)| kind);
            lines.write(segment, 1, kind);
        }
    }

    fn finish(self) -> Result<OdfText, ConvertError> {
        if !self.stack.is_empty() || self.skipping > 0 {
            return Err(failed("the flat file ends inside an element"));
        }
        if !self.body_opened {
            return Err(failed("the flat file has no body"));
        }
        let Piece { sink, mut runs } = self.text.piece;
        runs.extend(character_runs(&sink.kept));
        runs.sort_by_key(|run| (run.start, run.end));
        Ok(OdfText {
            text: sink,
            runs,
            places: self.places,
            paragraph_starts: self.paragraph_starts,
            sheets: self.sheets,
        })
    }

    /// Where body text goes: the whole text, or for a spreadsheet the cell being read.
    fn lines(&mut self) -> Option<&mut Lines> {
        if self.file_kind != FileKind::Spreadsheet {
            return Some(&mut self.text);
        }
        let cell = self.sheet.as_mut()?.row.as_mut()?.cell.as_mut()?;
        Some(&mut cell.lines)
    }

    fn top(&self) -> Frame {
        self.stack.last().cloned().unwrap_or_else(Frame::root)
    }

    fn open_section(&mut self, name: &str) -> Option<Frame> {
        if STYLE_SECTIONS.contains(&name) {
            return Some(Frame::plain(Role::StyleSection));
        }
        if name != BODY {
            return None;
        }
        self.body_opened = true;
        let base = self.styles.with_default(Family::Paragraph, None);
        let page = match self.file_kind {
            FileKind::Document => Some(self.styles.page(None, None)),
            _ => None,
        };
        self.page_ground = page.map_or(Some(WHITE), |page| page.ground);
        Some(Frame {
            role: Role::Body,
            props: base.clone(),
            base,
            ground: self.page_ground,
            page: page.and_then(|page| page.size),
            off_page: false,
            hidden: false,
        })
    }

    fn open_style(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        if [DEFAULT_STYLE, MASTER_PAGE, PAGE_LAYOUT, STYLE].contains(&name) {
            self.count_style()?;
        }
        if name == MASTER_PAGE {
            let master = MasterPage::builder()
                .layout(attribute(element, PAGE_LAYOUT_NAME)?)
                .drawing_page(attribute(element, DRAW_STYLE)?)
                .build();
            self.styles
                .add_master(attribute(element, STYLE_NAME)?.unwrap_or_default(), master);
            return Ok(None);
        }
        if name == PAGE_LAYOUT {
            let layout_name = attribute(element, STYLE_NAME)?.unwrap_or_default();
            self.draft = Some(Draft::Layout(layout_name, PageLayout::default()));
            return Ok(Some(Frame::plain(Role::PageLayout)));
        }
        if name != STYLE && name != DEFAULT_STYLE {
            return Ok(None);
        }
        let Some(family) = attribute(element, STYLE_FAMILY)?
            .as_deref()
            .and_then(family)
        else {
            return Ok(None);
        };
        let style_name = match name {
            STYLE => Some(attribute(element, STYLE_NAME)?.unwrap_or_default()),
            _ => None,
        };
        self.draft = Some(Draft::Style(StyleDraft {
            family,
            name: style_name,
            parent: attribute(element, PARENT_STYLE)?,
            props: Props::default(),
        }));
        Ok(Some(Frame::plain(Role::Style)))
    }

    /// Reads a style's properties element into its draft; a properties element's own children are not read.
    fn read_properties(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        let Some(&(_, of)) = PROPERTIES
            .iter()
            .find(|(properties, _)| *properties == name)
        else {
            return Ok(None);
        };
        if let Some(Draft::Style(draft)) = &mut self.draft {
            for_each_attribute(element, |key, value| draft.props.set(of, key, value))?;
        }
        Ok(None)
    }

    fn read_layout(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        if name != PAGE_LAYOUT_PROPERTIES {
            return Ok(None);
        }
        if let Some(Draft::Layout(_, layout)) = &mut self.draft {
            for_each_attribute(element, |key, value| layout.set(key, value))?;
        }
        Ok(None)
    }

    fn finish_style(&mut self) {
        match self.draft.take() {
            Some(Draft::Layout(name, layout)) => self.styles.add_layout(name, layout),
            Some(Draft::Style(StyleDraft {
                family,
                name: Some(name),
                parent,
                props,
            })) => self.styles.add_style(family, name, parent, props),
            Some(Draft::Style(StyleDraft {
                family,
                name: None,
                props,
                ..
            })) => self.styles.add_default(family, props),
            None => {}
        }
    }

    fn count_style(&mut self) -> Result<(), ConvertError> {
        self.styles_read = self.styles_read.saturating_add(1);
        if self.styles_read > self.max_styles {
            return Err(failed(format!(
                "the flat file has over {} styles",
                self.max_styles
            )));
        }
        Ok(())
    }

    fn open_body(
        &mut self,
        parent: Role,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        let inline = matches!(parent, Role::Inline | Role::Paragraph);
        let top = self.top();
        let frame = match name {
            _ if TRACKED_CHANGES.contains(&name) => None,
            PARAGRAPH | HEADING => Some(self.open_paragraph(element)?),
            SPACE | TAB | LINE_BREAK if inline => {
                self.write_special(name, element)?;
                None
            }
            DATE | TIME if inline => self.open_field(name, element)?,
            SPAN | LINK if inline => Some(self.open_span(element)?),
            DRAW_PAGE if self.file_kind == FileKind::Slides => Some(self.open_slide(element)?),
            NOTES => Some(Frame {
                page: None,
                ..top.block()
            }),
            // A note or comment shows apart from the text that cites it, on the page itself.
            NOTE_BODY | ANNOTATION => Some(Frame {
                ground: self.page_ground,
                ..top.block()
            }),
            GROUP => Some(Frame {
                role: Role::Group,
                page: self.measured_page(&top, element)?,
                ..top.block()
            }),
            _ if SHAPES.contains(&name) => Some(self.open_shape(element)?),
            _ if TABLE_CELLS.contains(&name) => Some(self.open_table_cell(element)?),
            _ if TEXT_BLOCKS.contains(&name) => Some(open_text_block(&top, element)?),
            _ if inline && !is_block(name) => Some(top.inline()),
            _ => Some(top.block()),
        };
        Ok(frame)
    }

    fn open_paragraph(&mut self, element: &BytesStart) -> Result<Frame, ConvertError> {
        let top = self.top();
        let chain = self.styles.chain(
            Family::Paragraph,
            attribute(element, TEXT_STYLE)?.as_deref(),
        );
        let start = self.lines().map(Lines::begin_paragraph);
        if self.file_kind == FileKind::Document
            && let Some(start) = start.filter(|&start| start <= count(self.keep))
        {
            self.paragraph_starts.push(start);
        }
        Ok(Frame {
            role: Role::Paragraph,
            props: top.base.merged(&chain),
            ground: chain.highlight().over(chain.area().over(top.ground)),
            ..top
        })
    }

    fn open_span(&mut self, element: &BytesStart) -> Result<Frame, ConvertError> {
        let top = self.top();
        let chain = self
            .styles
            .chain(Family::Text, attribute(element, TEXT_STYLE)?.as_deref());
        Ok(Frame {
            role: Role::Inline,
            props: top.props.merged(&chain),
            ground: chain.highlight().over(top.ground),
            ..top
        })
    }

    /// Writes a `text:s` run of spaces, a tab or a line break.
    fn write_special(&mut self, name: &str, element: &BytesStart) -> Result<(), ConvertError> {
        let (text, times) = match name {
            SPACE => (" ", repeat(element, SPACE_COUNT)?),
            TAB => ("\t", 1),
            _ => ("\n", 1),
        };
        let kind = self.top().hidden_kind(Script::Western);
        if let Some(lines) = self.lines() {
            lines.write(text, times, kind);
        }
        Ok(())
    }

    /// A date or time field: a fixed one reads as its own text, and one that updates itself as its stand-in.
    fn open_field(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        if attribute(element, FIXED)?.as_deref() == Some(FIXED_TRUE) {
            return Ok(Some(self.top().inline()));
        }
        let stand_in = if name == DATE {
            DATE_STAND_IN
        } else {
            TIME_STAND_IN
        };
        self.characters(stand_in);
        Ok(None)
    }

    fn open_slide(&mut self, element: &BytesStart) -> Result<Frame, ConvertError> {
        let page = self.styles.page(
            attribute(element, MASTER_PAGE_NAME)?.as_deref(),
            attribute(element, DRAW_STYLE)?.as_deref(),
        );
        if page.hidden {
            // LibreOffice leaves a hidden slide out of the PDF, so it has no page to place.
            self.text.begin_place();
        } else {
            self.begin_place();
        }
        self.page_ground = page.ground;
        Ok(Frame {
            ground: page.ground,
            page: page.size,
            off_page: false,
            hidden: page.hidden,
            ..self.top().block()
        })
    }

    fn open_shape(&mut self, element: &BytesStart) -> Result<Frame, ConvertError> {
        let top = self.top();
        let graphic = self
            .styles
            .with_default(Family::Graphic, attribute(element, DRAW_STYLE)?.as_deref());
        let shape = graphic.merged(&self.styles.chain(
            Family::Presentation,
            attribute(element, PRESENTATION_STYLE)?.as_deref(),
        ));
        let mut geometry = Geometry::default();
        for_each_attribute(element, |key, value| geometry.set(key, value))?;
        let outside = self
            .measured_page(&top, element)?
            .is_some_and(|page| off_page(&geometry, page));
        let base = top.base.merged(&shape);
        Ok(Frame {
            role: Role::Block,
            props: base.clone(),
            base,
            ground: shape.area().over(top.ground),
            off_page: top.off_page || outside,
            ..top
        })
    }

    /// The page a shape or group is measured against: a document measures only those anchored to the page, and
    /// the shapes of a group anchored there, since others are placed from their anchor.
    fn measured_page(
        &self,
        top: &Frame,
        element: &BytesStart,
    ) -> Result<Option<(f64, f64)>, ConvertError> {
        let measured = self.file_kind != FileKind::Document
            || top.role == Role::Group
            || attribute(element, ANCHOR_TYPE)?.as_deref() == Some(ANCHOR_PAGE);
        Ok(top.page.filter(|_| measured))
    }

    fn open_table_cell(&mut self, element: &BytesStart) -> Result<Frame, ConvertError> {
        let top = self.top();
        let cell = self.styles.with_default(
            Family::TableCell,
            attribute(element, TABLE_STYLE)?.as_deref(),
        );
        let base = top.base.merged(&cell);
        Ok(Frame {
            role: Role::Block,
            props: base.clone(),
            base,
            ground: cell.area().over(top.ground),
            ..top
        })
    }

    /// Starts a new line for a slide or sheet, recording where it starts.
    fn begin_place(&mut self) {
        let start = self.text.begin_place();
        if start <= count(self.keep) {
            self.places.push(start);
        }
    }

    fn open_workbook_part(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        if name == SPREADSHEET {
            return Ok(Some(self.top()));
        }
        if name != SHEET {
            return Ok(None);
        }
        self.begin_place();
        let cells = SheetCells::builder()
            .name(attribute(element, SHEET_NAME)?.unwrap_or_default())
            .rows_total(0_u64)
            .columns_total(0_u64)
            .rows(Vec::new())
            .build();
        self.sheet = Some(Sheet::new(cells));
        let style = self
            .styles
            .with_default(Family::Table, attribute(element, TABLE_STYLE)?.as_deref());
        let top = self.top();
        Ok(Some(Frame {
            role: Role::Sheet,
            hidden: top.hidden || style.hides_place(),
            ..top
        }))
    }

    fn open_sheet_part(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        let Some(sheet) = self.sheet.as_mut() else {
            return Ok(None);
        };
        if name == COLUMN {
            let columns = repeat(element, COLUMNS_REPEATED)?;
            let style = attribute(element, DEFAULT_CELL_STYLE)?;
            sheet.add_columns(columns, style, hides_cells(element)?);
            return Ok(None);
        }
        if COLUMN_GROUPS.contains(&name) || ROW_GROUPS.contains(&name) {
            return Ok(Some(Frame {
                role: Role::Rows,
                ..self.top()
            }));
        }
        if name != ROW {
            return Ok(None);
        }
        let most_rows = self.budget.most_rows;
        let shown = sheet.cells.rows.len() < most_rows
            && usize::try_from(sheet.next_row).is_ok_and(|index| index < most_rows)
            && !self.budget.exhausted;
        // A row's text joins the whole text only up to its room, so keeping more would only cost time.
        let room = self.keep.saturating_sub(self.text.piece.sink.kept.len());
        sheet.row = Some(Row::new(
            sheet.next_row,
            repeat(element, ROWS_REPEATED)?,
            attribute(element, DEFAULT_CELL_STYLE)?,
            Piece::new(room),
            shown,
        ));
        let hidden = hides_cells(element)?;
        let top = self.top();
        Ok(Some(Frame {
            role: Role::Row,
            hidden: top.hidden || hidden,
            ..top
        }))
    }

    fn open_cell(
        &mut self,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        if !TABLE_CELLS.contains(&name) {
            return Ok(None);
        }
        let Some(sheet) = self.sheet.as_mut() else {
            return Ok(None);
        };
        let Some((column, row_style, shown_room)) = sheet.row.as_ref().map(|row| {
            (
                row.next_column,
                row.style.clone(),
                row.shown_room(&self.budget),
            )
        }) else {
            return Ok(None);
        };
        let style = attribute(element, TABLE_STYLE)?
            .or(row_style)
            .or_else(|| sheet.column_style(column));
        // A cell's text goes to the whole text, up to its room, and whole to the table form while the row is shown.
        let room = self.keep.saturating_sub(self.text.piece.sink.kept.len());
        let cell = CellText {
            column,
            repeat: repeat(element, COLUMNS_REPEATED)?,
            lines: Lines::new(room.max(shown_room)),
        };
        if let Some(row) = sheet.row.as_mut() {
            row.cell = Some(cell);
        }
        let top = self.top();
        let cell = self
            .styles
            .with_default(Family::TableCell, style.as_deref());
        let base = top.base.merged(&cell);
        let frame = Frame {
            role: Role::Cell,
            props: base.clone(),
            base,
            ground: cell.area().over(Some(WHITE)),
            ..top
        };
        let Some(formula) = attribute(element, FORMULA)? else {
            return Ok(Some(frame));
        };
        let Some(stand_in) = clock_stand_in(&formula) else {
            return Ok(Some(frame));
        };
        // LibreOffice recalculates a clock cell at each conversion, so its formula stands in for its value.
        self.write_text(stand_in, frame.script_kinds());
        self.finish_cell();
        Ok(None)
    }

    fn open_cell_content(
        &mut self,
        parent: Role,
        name: &str,
        element: &BytesStart,
    ) -> Result<Option<Frame>, ConvertError> {
        let inline = matches!(parent, Role::Inline | Role::Paragraph);
        let top = self.top();
        let frame = match name {
            PARAGRAPH | HEADING if !inline => Some(self.open_paragraph(element)?),
            _ if TEXT_BLOCKS.contains(&name) && !inline => Some(open_text_block(&top, element)?),
            SPACE | TAB | LINE_BREAK if inline => {
                self.write_special(name, element)?;
                None
            }
            DATE | TIME if inline => self.open_field(name, element)?,
            SPAN | LINK if inline => Some(self.open_span(element)?),
            _ if inline && !is_block(name) => Some(top.inline()),
            _ => None,
        };
        Ok(frame)
    }

    fn finish_cell(&mut self) {
        let Some(sheet) = self.sheet.as_mut() else {
            return;
        };
        let Some(row) = sheet.row.as_mut() else {
            return;
        };
        if let Some(cell) = row.cell.take() {
            row.add_cell(&cell, &sheet.hidden_columns, &mut self.budget);
        }
    }

    fn finish_row(&mut self) {
        let Some(sheet) = self.sheet.as_mut() else {
            return;
        };
        let Some(row) = sheet.row.take() else {
            return;
        };
        sheet.next_row = row.index.saturating_add(row.repeat);
        if row.piece.sink.len == 0 {
            return;
        }
        let newlines = sheet
            .last_row
            .map_or(row.index, |last| row.index.saturating_sub(last));
        let piece = &mut self.text.piece;
        piece.write("\n", newlines, None);
        let start = piece.sink.len;
        piece.append("", &row.piece, 1);
        piece.append("\n", &row.piece, row.repeat.saturating_sub(1));
        self.text.state = LineState::Ended;
        let last = row.index.saturating_add(row.repeat).saturating_sub(1);
        sheet.last_row = Some(last);
        sheet.cells.rows_total = last.saturating_add(1);
        if let Some(column) = row.last_column {
            sheet.cells.columns_total = sheet.cells.columns_total.max(column.saturating_add(1));
        }
        sheet.show_row(&row, start, &mut self.budget);
    }

    fn finish_sheet(&mut self) {
        if let Some(sheet) = self.sheet.take() {
            self.sheets.push(sheet.cells);
        }
    }
}

impl Frame {
    fn root() -> Self {
        Self::plain(Role::Root)
    }

    fn plain(role: Role) -> Self {
        Self {
            role,
            props: Props::default(),
            base: Props::default(),
            ground: Some(WHITE),
            page: None,
            off_page: false,
            hidden: false,
        }
    }

    fn block(&self) -> Self {
        Self {
            role: Role::Block,
            props: self.base.clone(),
            ..self.clone()
        }
    }

    fn inline(&self) -> Self {
        Self {
            role: Role::Inline,
            ..self.clone()
        }
    }

    fn script_kinds(&self) -> ScriptKinds {
        SCRIPTS.map(|script| (script, self.hidden_kind(script)))
    }

    /// Why this element's character data of `script` is hidden, if it is.
    fn hidden_kind(&self, script: Script) -> Option<HiddenKind> {
        let mut look = self.props.look();
        look.hidden = look.hidden || self.hidden;
        hidden_kind(&look, script, self.ground, self.off_page)
    }
}

impl Lines {
    fn new(keep: usize) -> Self {
        Self {
            piece: Piece::new(keep),
            state: LineState::Absent,
        }
    }

    /// Begins a line for a slide or sheet, after the text so far; returns where it starts.
    fn begin_place(&mut self) -> u64 {
        if self.state != LineState::Absent {
            self.piece.write("\n", 1, None);
        }
        self.state = LineState::Fresh;
        self.piece.sink.len
    }

    /// Begins a paragraph's line, unless a slide or sheet just began one; returns where it starts.
    fn begin_paragraph(&mut self) -> u64 {
        if matches!(self.state, LineState::Ended | LineState::Open) {
            self.piece.write("\n", 1, None);
        }
        self.state = LineState::Open;
        self.piece.sink.len
    }

    fn end_paragraph(&mut self) {
        self.state = LineState::Ended;
    }

    /// Writes text on the current line, or on a new one when a nested paragraph ended the last.
    fn write(&mut self, text: &str, times: u64, kind: Option<HiddenKind>) {
        if text.is_empty() || times == 0 {
            return;
        }
        if self.state == LineState::Ended {
            self.piece.write("\n", 1, None);
        }
        self.state = LineState::Open;
        self.piece.write(text, times, kind);
    }
}

impl Part {
    fn of(text: &str) -> Self {
        Self {
            len: count(text.len()),
            breaks: count(text.bytes().filter(|&byte| byte == b'\n').count()),
        }
    }
}

impl Piece {
    fn new(keep: usize) -> Self {
        Self {
            sink: TextSink::new(keep),
            runs: Vec::new(),
        }
    }

    /// Writes `times` copies of `text`, marking the kept copies as hidden when `kind` is set.
    fn write(&mut self, text: &str, times: u64, kind: Option<HiddenKind>) {
        let Some(kind) = kind else {
            self.sink.push(text, times);
            return;
        };
        let start = self.sink.len;
        let part = Part::of(text);
        let copies = self.sink.add(text, part, times);
        if copies > 0 {
            let end = start.saturating_add(part.len.saturating_mul(copies));
            push_merged(&mut self.runs, start, end, kind);
        }
    }

    /// Writes `times` copies of `separator` followed by `piece`, with the piece's runs in each kept copy.
    fn append(&mut self, separator: &str, piece: &Self, times: u64) {
        self.append_marked(separator, &piece.sink, &piece.runs, times);
    }

    /// Writes `times` copies of `separator` followed by `text`, with `runs`, counted from the text's start, in each
    /// kept copy.
    fn append_marked(
        &mut self,
        separator: &str,
        text: &TextSink,
        runs: &[ExtractedRun],
        times: u64,
    ) {
        let lead = Part::of(separator);
        let part = Part {
            len: lead.len.saturating_add(text.len),
            breaks: lead.breaks.saturating_add(text.breaks()),
        };
        let start = self.sink.len;
        let copies = if separator.is_empty() {
            self.sink.add(&text.kept, part, times)
        } else {
            self.sink
                .add(&[separator, &text.kept].concat(), part, times)
        };
        for copy in 0..copies {
            let offset = start
                .saturating_add(part.len.saturating_mul(copy))
                .saturating_add(lead.len);
            for run in runs {
                let (start, end) = (
                    run.start.saturating_add(offset),
                    run.end.saturating_add(offset),
                );
                push_merged(&mut self.runs, start, end, run.kind);
            }
        }
    }
}

impl Row {
    fn new(index: u64, repeat: u64, style: Option<String>, piece: Piece, shown: bool) -> Self {
        Self {
            index,
            repeat,
            style,
            piece,
            next_column: 0,
            last_column: None,
            shown: shown.then(Vec::new),
            shown_bytes: 0,
            cell: None,
        }
    }

    /// Adds a finished cell after the row's last cell with text, the empty cells between written as tabs and each copy
    /// in a `hidden` column marked hidden.
    fn add_cell(&mut self, cell: &CellText, hidden: &[Range<u64>], budget: &mut Budget) {
        self.next_column = cell.column.saturating_add(cell.repeat);
        let text = &cell.lines.piece;
        if text.sink.len == 0 {
            return;
        }
        let first = self.last_column.map_or(0, |last| last.saturating_add(1));
        let lead = u64::from(self.last_column.is_some());
        let empty_start = self.piece.sink.len.saturating_add(lead);
        let tabs = lead.saturating_add(cell.column.saturating_sub(first));
        self.piece.write("\t", tabs, None);
        let start = self.piece.sink.len;
        self.append_copies(cell, hidden);
        self.last_column = Some(cell.column.saturating_add(cell.repeat).saturating_sub(1));
        self.show_empty(first..cell.column, empty_start, budget);
        self.show_copies(text, start, cell.repeat, budget);
    }

    /// Writes a cell's copies, each after a tab but the first; a copy in a `hidden` column is hidden whole, and any
    /// other keeps the cell's own runs.
    fn append_copies(&mut self, cell: &CellText, hidden: &[Range<u64>]) {
        let text = &cell.lines.piece;
        let whole = [ExtractedRun {
            start: 0,
            end: count(text.sink.kept.len()),
            kind: HiddenKind::HiddenStyle,
        }];
        let columns = cell.column..cell.column.saturating_add(cell.repeat);
        for (span, span_hidden) in column_spans(&columns, hidden) {
            let runs: &[ExtractedRun] = if span_hidden { &whole } else { &text.runs };
            let mut copies = span.end.saturating_sub(span.start);
            if span.start == columns.start {
                self.piece.append_marked("", &text.sink, runs, 1);
                copies = copies.saturating_sub(1);
            }
            self.piece.append_marked("\t", &text.sink, runs, copies);
        }
    }

    /// Shows the empty cells of `columns`, the first starting at `start`.
    fn show_empty(&mut self, columns: Range<u64>, start: u64, budget: &mut Budget) {
        let first = columns.start;
        for column in columns {
            let empty = ShownCell {
                text: String::new(),
                start: start.saturating_add(column.saturating_sub(first)),
            };
            if !self.show(empty, budget) {
                return;
            }
        }
    }

    /// Shows `times` copies of a cell's text, the first starting at `start` and each later one after a tab.
    fn show_copies(&mut self, text: &Piece, start: u64, times: u64, budget: &mut Budget) {
        if !text.sink.whole() {
            self.drop_shown(budget);
            return;
        }
        let step = text.sink.len.saturating_add(1);
        for copy in 0..times {
            let shown = ShownCell {
                text: text.sink.kept.clone(),
                start: start.saturating_add(step.saturating_mul(copy)),
            };
            if !self.show(shown, budget) {
                return;
            }
        }
    }

    /// Adds a shown cell while the row stays within the shown cells' bounds; returns whether the row is still shown.
    fn show(&mut self, cell: ShownCell, budget: &mut Budget) -> bool {
        let Some(shown) = self.shown.as_mut() else {
            return false;
        };
        let bytes = self.shown_bytes.saturating_add(count(cell.text.len()));
        if !budget.fits(bytes, count(shown.len()).saturating_add(1)) {
            self.drop_shown(budget);
            return false;
        }
        self.shown_bytes = bytes;
        shown.push(cell);
        true
    }

    fn drop_shown(&mut self, budget: &mut Budget) {
        if self.shown.take().is_some() {
            budget.exhausted = true;
        }
    }

    /// How many more bytes of cell text the table form could show in this row, 0 when the row is not shown.
    fn shown_room(&self, budget: &Budget) -> usize {
        if self.shown.is_none() {
            return 0;
        }
        let used = budget.bytes.saturating_add(self.shown_bytes);
        usize::try_from(budget.most_bytes.saturating_sub(used)).unwrap_or(usize::MAX)
    }
}

impl Sheet {
    fn new(cells: SheetCells) -> Self {
        Self {
            cells,
            columns: Vec::new(),
            hidden_columns: Vec::new(),
            next_column: 0,
            next_row: 0,
            last_row: None,
            row: None,
        }
    }

    fn add_columns(&mut self, columns: u64, style: Option<String>, hidden: bool) {
        let start = self.next_column;
        self.next_column = start.saturating_add(columns);
        if hidden {
            match self.hidden_columns.last_mut() {
                Some(last) if last.end == start => last.end = self.next_column,
                _ => self.hidden_columns.push(start..self.next_column),
            }
        }
        if let Some(style) = style {
            self.columns.push(ColumnStyle {
                start,
                end: self.next_column,
                style,
            });
        }
    }

    fn column_style(&self, column: u64) -> Option<String> {
        let at = self
            .columns
            .partition_point(|columns| columns.end <= column);
        self.columns
            .get(at)
            .filter(|columns| columns.start <= column)
            .map(|columns| columns.style.clone())
    }

    /// Adds a finished row's shown cells, and its repeats' up to the last shown row, at the row's offset `start`.
    fn show_row(&mut self, row: &Row, start: u64, budget: &mut Budget) {
        let Some(cells) = &row.shown else {
            return;
        };
        let (bytes, count) = (row.shown_bytes, count(cells.len()));
        let step = row.piece.sink.len.saturating_add(1);
        let index = usize::try_from(row.index).unwrap_or(usize::MAX);
        let rows = &mut self.cells.rows;
        rows.resize_with(rows.len().max(index.min(budget.most_rows)), Vec::new);
        let mut copy = 0;
        while copy < row.repeat && rows.len() < budget.most_rows {
            if copy > 0 && !budget.fits(bytes, count) {
                budget.exhausted = true;
                return;
            }
            budget.spend(bytes, count);
            let offset = start.saturating_add(step.saturating_mul(copy));
            rows.push(shifted(cells, offset));
            copy = copy.saturating_add(1);
        }
    }
}

/// The formula that stands in for a cell's value when it calls `NOW` or `TODAY`, without the namespace prefix before
/// its `=`: either name in any case, outside strings and quoted names, not right after a letter, digit, `_` or `.`,
/// then optional spaces and `(`.
fn clock_stand_in(formula: &str) -> Option<&str> {
    let upper = unquoted_upper(formula);
    let calls = CLOCK_FUNCTIONS.iter().any(|name| {
        upper
            .match_indices(name)
            .any(|(at, _)| calls_at(&upper, at, name))
    });
    if !calls {
        return None;
    }
    match formula.split_once(':') {
        Some((prefix, rest)) if !prefix.contains('=') && rest.starts_with('=') => Some(rest),
        _ => Some(formula),
    }
}

/// `formula` in upper case with each `"` string and `'` quoted name, its quotes included, blanked; a doubled quote
/// inside one closes and reopens it, so it stays blanked.
fn unquoted_upper(formula: &str) -> String {
    let mut quote = None;
    formula
        .chars()
        .map(|character| {
            let quoted = quote.is_some();
            quote = match quote {
                Some(open) if character == open => None,
                None if matches!(character, '"' | '\'') => Some(character),
                current => current,
            };
            if quoted || quote.is_some() {
                BLANK
            } else {
                character.to_ascii_uppercase()
            }
        })
        .collect()
}

/// Whether `name`, found at byte `at` of `formula`, is a function call: no name character before it and `(` after
/// any spaces.
fn calls_at(formula: &str, at: usize, name: &str) -> bool {
    let joined = formula
        .get(..at)
        .and_then(|before| before.chars().next_back())
        .is_some_and(|character| character.is_alphanumeric() || matches!(character, '_' | '.'));
    let called = formula
        .get(at.saturating_add(name.len())..)
        .is_some_and(|after| after.trim_start().starts_with('('));
    !joined && called
}

/// `columns` in order, split into spans each wholly inside or wholly outside the disjoint, ordered `hidden` ranges,
/// with whether each is hidden.
fn column_spans(columns: &Range<u64>, hidden: &[Range<u64>]) -> Vec<(Range<u64>, bool)> {
    let first = hidden.partition_point(|range| range.end <= columns.start);
    let mut spans = Vec::new();
    let mut next = columns.start;
    for range in hidden
        .iter()
        .skip(first)
        .take_while(|range| range.start < columns.end)
    {
        let start = range.start.max(next);
        if next < start {
            spans.push((next..start, false));
        }
        next = range.end.min(columns.end);
        spans.push((start..next, true));
    }
    if next < columns.end {
        spans.push((next..columns.end, false));
    }
    spans
}

fn for_each_attribute(
    element: &BytesStart,
    mut apply: impl FnMut(&str, &str),
) -> Result<(), ConvertError> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(failed)?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(failed)?;
        apply(attribute.key.into_inner(), &value);
    }
    Ok(())
}

/// Whether a row's or column's `table:visibility` hides its cells.
fn hides_cells(element: &BytesStart) -> Result<bool, ConvertError> {
    Ok(attribute(element, VISIBILITY)?
        .is_some_and(|visibility| HIDDEN_VISIBILITIES.contains(&visibility.as_str())))
}

fn is_block(name: &str) -> bool {
    name == NOTE_BODY || BLOCK_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// A list or section, which hides what it holds, whatever its styles say, when its `text:display` is `none`.
fn open_text_block(top: &Frame, element: &BytesStart) -> Result<Frame, ConvertError> {
    let hidden = attribute(element, DISPLAY)?.as_deref() == Some(DISPLAY_NONE);
    Ok(Frame {
        hidden: top.hidden || hidden,
        ..top.block()
    })
}

/// A repeat count or `text:c`, 1 when absent or 0.
fn repeat(element: &BytesStart, name: &str) -> Result<u64, ConvertError> {
    let Some(value) = attribute(element, name)? else {
        return Ok(1);
    };
    let times: u64 = value.trim().parse().map_err(failed)?;
    Ok(times.max(1))
}

/// A predefined entity or a character reference; any other entity fails, since no DTD is read.
fn resolve(reference: &BytesRef) -> Result<Cow<'static, str>, ConvertError> {
    if let Some(character) = reference.resolve_char_ref().map_err(failed)? {
        return Ok(Cow::Owned(character.to_string()));
    }
    resolve_xml_entity(reference)
        .map(Cow::Borrowed)
        .ok_or_else(|| {
            failed(format!(
                "the flat file uses an unknown entity &{};",
                &**reference
            ))
        })
}

/// `text` in parts of one script class each, in order.
fn script_segments(text: &str) -> impl Iterator<Item = (&str, Script)> {
    let mut rest = text;
    iter::from_fn(move || {
        let first = script(rest.chars().next()?);
        let end = rest
            .char_indices()
            .find(|&(_, character)| script(character) != first)
            .map_or(rest.len(), |(at, _)| at);
        let (segment, after) = rest.split_at_checked(end)?;
        rest = after;
        Some((segment, first))
    })
}

fn shifted(cells: &[ShownCell], offset: u64) -> Vec<ShownCell> {
    cells
        .iter()
        .map(|cell| ShownCell {
            text: cell.text.clone(),
            start: cell.start.saturating_add(offset),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rationale, the formula as the flat file gives it, and what stands in for its value.
    type Case = (&'static str, &'static str, Option<&'static str>);

    const CASES: [Case; 20] = [
        ("NOW reads the clock", "of:=NOW()", Some("=NOW()")),
        ("TODAY reads the clock", "of:=TODAY()", Some("=TODAY()")),
        (
            "function names ignore case",
            "of:=today()",
            Some("=today()"),
        ),
        (
            "spaces may part a function from its arguments",
            "of:=Now ( )",
            Some("=Now ( )"),
        ),
        (
            "a call inside another reads the clock too",
            "of:=YEAR(NOW())+1",
            Some("=YEAR(NOW())+1"),
        ),
        (
            "a later call counts as well as the first",
            "of:=[.A1]-TODAY()",
            Some("=[.A1]-TODAY()"),
        ),
        ("any namespace prefix goes", "msoxl:=NOW()", Some("=NOW()")),
        (
            "a formula with no prefix stays whole",
            "=NOW()",
            Some("=NOW()"),
        ),
        (
            "a colon inside the formula is no prefix",
            "=SUM([.A1:.A2])+NOW()",
            Some("=SUM([.A1:.A2])+NOW()"),
        ),
        ("a longer name is another function", "of:=NOWHERE()", None),
        (
            "a name ending in NOW is another function",
            "of:=MYNOW()",
            None,
        ),
        (
            "a name after an underscore is another function",
            "of:=X_TODAY()",
            None,
        ),
        ("a dotted name is another function", "of:=ORG.NOW()", None),
        (
            "a name after a digit is another function",
            "of:=F2NOW()",
            None,
        ),
        ("a name without a call is a named range", "of:=NOW+1", None),
        (
            "other volatile functions are left to the hash",
            "of:=RAND()",
            None,
        ),
        (
            "a name inside a string calls nothing",
            "of:=IF([.A1]=\"\";\"Due today (urgent)\";\"\")",
            None,
        ),
        (
            "a quoted sheet name calls nothing",
            "of:=['TODAY (1)'.A1]",
            None,
        ),
        ("a whole string calls nothing", "of:=\"NOW()\"", None),
        (
            "a doubled quote stays inside its string",
            "of:=\"say \"\"NOW()\"\"\"&TODAY()",
            Some("=\"say \"\"NOW()\"\"\"&TODAY()"),
        ),
    ];

    #[test]
    fn clock_stand_in_answers_formula_when_it_reads_clock() {
        for (case, formula, expected) in CASES {
            assert_eq!(clock_stand_in(formula), expected, "{case}");
        }
    }
}
