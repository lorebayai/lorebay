//! The block tree of a Markdown file.

use std::mem::take;
use std::ops::Range;

use lorebay_renderer::{
    Block, BlockKind, Breaks, HiddenRun, Mark, MarkdownText, RenditionKind, Span, marked_spans,
    merged_runs, runs_over, shown_text,
};
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};

use super::dispatch::AttemptFailure;
use super::plain_text::StoredText;

// Each block takes two levels of JSON and readers stop at 128; deeper content joins the block at this depth.
const MAX_DEPTH: usize = 32;

// The JSON a block, a span, and a table's row or cell takes besides its own text, counted before it is built.
const BLOCK_COST: usize = 40;
const SPAN_COST: usize = 23;
const CELL_COST: usize = 3;

pub(super) fn blocks(text: &StoredText) -> Result<MarkdownText, AttemptFailure> {
    let (shown, cut) = shown_text(&text.kept, (text.lines, text.bytes), Breaks::Terminator);
    let left = usize::try_from(RenditionKind::Text.bound_limit()).unwrap_or(usize::MAX);
    let mut builder = Builder::new(shown, merged_runs(&text.runs), left);
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    for (event, range) in Parser::new_ext(shown, options).into_offset_iter() {
        builder.event(event, range)?;
    }
    let mut blocks = builder.done;
    blocks.shrink_to_fit();
    Ok(MarkdownText {
        hidden_runs: hidden_spans(&blocks),
        blocks,
        cut,
    })
}

/// A block that still takes text or blocks.
struct Open {
    block: Block,
    /// A piece the source does not mark off, dropped when it holds only spaces and line breaks.
    piece: bool,
    /// What was left before it opened, given back when it is dropped.
    left: usize,
}

struct Builder<'a> {
    source: &'a str,
    runs: Vec<HiddenRun>,
    /// What is left of the rendition's bound.
    left: usize,
    done: Vec<Block>,
    open: Vec<Open>,
    /// The quotes, lists and items past the depth limit, which no block stands for.
    skipped: usize,
    emphasis: usize,
    strike: usize,
    strong: usize,
    links: Vec<CowStr<'a>>,
    images: usize,
    cell_link: bool,
    /// The paragraph or heading an image ended, which the next text starts again.
    resume: Option<(BlockKind, Option<u32>)>,
}

impl<'a> Builder<'a> {
    fn new(source: &'a str, runs: Vec<HiddenRun>, left: usize) -> Self {
        Self {
            source,
            runs,
            left,
            done: Vec::new(),
            open: Vec::new(),
            skipped: 0,
            emphasis: 0,
            strike: 0,
            strong: 0,
            links: Vec::new(),
            images: 0,
            cell_link: false,
            resume: None,
        }
    }

    fn event(&mut self, event: Event<'a>, range: Range<usize>) -> Result<(), AttemptFailure> {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => {
                self.end(tag);
                Ok(())
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                let verbatim = self.source.get(range.clone()) == Some(&*text);
                let at = verbatim.then_some(range.start);
                self.text(&text, range, at, None)
            }
            Event::Code(text) => {
                let at = self.code_start(&text, &range);
                self.text(&text, range, at, Some(Mark::Code))
            }
            Event::SoftBreak => self.line_break(" ", &range),
            Event::HardBreak => self.line_break("\n", &range),
            Event::Rule => {
                self.start_block(empty(BlockKind::Rule))?;
                self.close();
                Ok(())
            }
            // The parser's options leave every other event off.
            _ => Ok(()),
        }
    }

    fn start(&mut self, tag: Tag<'a>) -> Result<(), AttemptFailure> {
        match tag {
            Tag::Paragraph => self.start_block(empty(BlockKind::Paragraph)),
            Tag::Heading { level, .. } => self.start_block(Block {
                level: Some(level as u32),
                ..empty(BlockKind::Heading)
            }),
            Tag::CodeBlock(_) => self.start_block(empty(BlockKind::Code)),
            Tag::HtmlBlock => self.start_block(empty(BlockKind::HtmlAsText)),
            Tag::BlockQuote(_) => self.nest(empty(BlockKind::Quote)),
            Tag::List(start) => self.nest(self.list(start)),
            Tag::Item => self.nest(empty(BlockKind::Item)),
            Tag::Table(_) => self.start_block(Block {
                rows: Some(Vec::new()),
                ..empty(BlockKind::Table)
            }),
            Tag::TableHead | Tag::TableRow => self.row(),
            Tag::TableCell => self.cell(),
            Tag::Emphasis => {
                self.emphasis += 1;
                Ok(())
            }
            Tag::Strikethrough => {
                self.strike += 1;
                Ok(())
            }
            Tag::Strong => {
                self.strong += 1;
                Ok(())
            }
            Tag::Link {
                link_type: LinkType::Email,
                dest_url,
                ..
            } => {
                self.links.push(format!("mailto:{dest_url}").into());
                Ok(())
            }
            Tag::Link { dest_url, .. } => {
                self.links.push(dest_url);
                Ok(())
            }
            Tag::Image { dest_url, .. } => self.start_image(dest_url),
            _ => Ok(()),
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            // An image may have ended the block already.
            TagEnd::Paragraph | TagEnd::Heading(_) => {
                if self.resume.take().is_none() {
                    self.close();
                }
            }
            TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Table => self.close(),
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => self.unnest(),
            TagEnd::TableHead | TagEnd::TableRow => {
                if let Some(row) = self.last_row() {
                    row.shrink_to_fit();
                }
            }
            TagEnd::TableCell => {
                if let Some(cell) = self.last_row().and_then(|row| row.last_mut()) {
                    cell.shrink_to_fit();
                }
            }
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => self.end_image(),
            _ => {}
        }
    }

    fn push(&mut self, block: Block, piece: bool) -> Result<(), AttemptFailure> {
        let left = self.left;
        charge(&mut self.left, BLOCK_COST)?;
        self.open.push(Open { block, piece, left });
        Ok(())
    }

    fn close(&mut self) {
        let Some(Open {
            mut block,
            piece,
            left,
        }) = self.open.pop()
        else {
            return;
        };
        if piece && blank(&block) {
            self.left = left;
            return;
        }
        block.spans.shrink_to_fit();
        block.children.shrink_to_fit();
        if let Some(rows) = &mut block.rows {
            rows.shrink_to_fit();
        }
        match self.open.last_mut() {
            Some(parent) => parent.block.children.push(block),
            None => self.done.push(block),
        }
    }

    /// Ends a paragraph the source did not mark off, before what follows it.
    fn end_piece(&mut self) {
        if self.open.last().is_some_and(|open| open.piece) {
            self.close();
        }
        self.resume = None;
    }

    fn start_block(&mut self, block: Block) -> Result<(), AttemptFailure> {
        self.end_piece();
        self.push(block, false)
    }

    fn nest(&mut self, block: Block) -> Result<(), AttemptFailure> {
        self.end_piece();
        if self.open.len() >= MAX_DEPTH {
            self.skipped += 1;
            return Ok(());
        }
        self.push(block, false)
    }

    fn unnest(&mut self) {
        self.end_piece();
        match self.skipped.checked_sub(1) {
            Some(skipped) => self.skipped = skipped,
            None => self.close(),
        }
    }

    fn list(&self, start: Option<u64>) -> Block {
        let lists = self
            .open
            .iter()
            .filter(|open| open.block.kind == BlockKind::List)
            .count();
        Block {
            level: u32::try_from(lists + 1).ok(),
            start,
            ..empty(BlockKind::List)
        }
    }

    fn last_row(&mut self) -> Option<&mut Vec<Vec<Span>>> {
        self.open.last_mut()?.block.rows.as_mut()?.last_mut()
    }

    fn row(&mut self) -> Result<(), AttemptFailure> {
        charge(&mut self.left, CELL_COST)?;
        if let Some(rows) = self
            .open
            .last_mut()
            .and_then(|open| open.block.rows.as_mut())
        {
            rows.push(Vec::new());
        }
        Ok(())
    }

    fn cell(&mut self) -> Result<(), AttemptFailure> {
        charge(&mut self.left, CELL_COST)?;
        if let Some(row) = self.last_row() {
            row.push(Vec::new());
        }
        Ok(())
    }

    /// Opens a paragraph, or starts again the block an image ended, where the open block takes no text of its own.
    fn ready_text(&mut self) -> Result<(), AttemptFailure> {
        let takes_text = self.open.last().is_some_and(|open| match open.block.kind {
            BlockKind::Code
            | BlockKind::Heading
            | BlockKind::HtmlAsText
            | BlockKind::Image
            | BlockKind::Paragraph
            | BlockKind::Table => true,
            // Text after a child goes into a paragraph, so the order holds.
            BlockKind::Item => open.block.children.is_empty() && self.skipped == 0,
            BlockKind::List | BlockKind::Quote | BlockKind::Rule => false,
        });
        if takes_text {
            return Ok(());
        }
        let (kind, level) = self.resume.take().unwrap_or((BlockKind::Paragraph, None));
        self.push(
            Block {
                level,
                ..empty(kind)
            },
            true,
        )
    }

    /// Where the source holds `text` of a code span as it stands: within its backticks, or also within one space.
    fn code_start(&self, text: &str, range: &Range<usize>) -> Option<usize> {
        let whole = self.source.get(range.clone())?;
        let ticks = whole.len() - whole.trim_start_matches('`').len();
        let (start, end) = (range.start + ticks, range.end.saturating_sub(ticks));
        [start..end, start + 1..end.saturating_sub(1)]
            .into_iter()
            .find(|inner| self.source.get(inner.clone()) == Some(text))
            .map(|inner| inner.start)
    }

    /// Adds `text`, read from `source` and standing there unchanged `at` an offset, with its hidden runs.
    fn text(
        &mut self,
        text: &str,
        source: Range<usize>,
        at: Option<usize>,
        code: Option<Mark>,
    ) -> Result<(), AttemptFailure> {
        charge(&mut self.left, text.len())?;
        // Text the parser rewrote no longer lines up with a run's bytes, so a run over it hides all of it.
        let Some(at) = at else {
            let hidden =
                !runs_over(&self.runs, offset(source.start), offset(source.end)).is_empty();
            return self.span(text, code, hidden);
        };
        let (start, end) = (offset(at), offset(at + text.len()));
        for part in marked_spans(text, start, runs_over(&self.runs, start, end)) {
            self.span(&part.text, code, part.marks.contains(&Mark::Hidden))?;
        }
        Ok(())
    }

    fn line_break(&mut self, text: &str, source: &Range<usize>) -> Result<(), AttemptFailure> {
        charge(&mut self.left, text.len())?;
        let (start, end) = (offset(source.start), offset(source.end));
        let hidden = runs_over(&self.runs, start, end)
            .iter()
            .any(|run| run.start <= start && run.end >= end);
        self.span(text, None, hidden)
    }

    /// Adds `text` to the last span when both are marked alike, else as a span of its own.
    fn span(&mut self, text: &str, code: Option<Mark>, hidden: bool) -> Result<(), AttemptFailure> {
        self.ready_text()?;
        let marks: Vec<Mark> = [
            code,
            (self.emphasis > 0).then_some(Mark::Emphasis),
            hidden.then_some(Mark::Hidden),
            (!self.links.is_empty()).then_some(Mark::Link),
            (self.strike > 0).then_some(Mark::Strike),
            (self.strong > 0).then_some(Mark::Strong),
        ]
        .into_iter()
        .flatten()
        .collect();
        let href = self.links.last().map(|link| &**link);
        let Some(open) = self.open.last_mut() else {
            return Ok(());
        };
        let spans = match open.block.rows.as_mut() {
            Some(rows) => rows.last_mut().and_then(|row| row.last_mut()),
            None => Some(&mut open.block.spans),
        };
        let Some(spans) = spans else {
            return Ok(());
        };
        if let Some(last) = spans.last_mut()
            && last.marks == marks
            && last.href.as_deref() == href
        {
            last.text.push_str(text);
            return Ok(());
        }
        charge(&mut self.left, SPAN_COST + href.map_or(0, str::len))?;
        spans.push(Span {
            text: text.to_owned(),
            marks,
            token: None,
            href: href.map(str::to_owned),
        });
        Ok(())
    }

    /// Splits a paragraph or heading at an image; a table's cell, which holds spans alone, links to it instead.
    fn start_image(&mut self, address: CowStr<'a>) -> Result<(), AttemptFailure> {
        self.images += 1;
        // An image in another's alternative text adds its own to the outer one's.
        if self.images > 1 {
            return Ok(());
        }
        match self.open.last_mut() {
            Some(open) if open.block.kind == BlockKind::Table => {
                if self.links.is_empty() {
                    self.links.push(address);
                    self.cell_link = true;
                }
                return Ok(());
            }
            Some(open) if matches!(open.block.kind, BlockKind::Heading | BlockKind::Paragraph) => {
                self.resume = Some((open.block.kind, open.block.level));
                open.piece = true;
                self.close();
            }
            _ => {}
        }
        charge(&mut self.left, address.len())?;
        self.push(
            Block {
                src: Some(address.to_string()),
                ..empty(BlockKind::Image)
            },
            false,
        )
    }

    fn end_image(&mut self) {
        self.images = self.images.saturating_sub(1);
        if self.images > 0 {
            return;
        }
        if self
            .open
            .last()
            .is_some_and(|open| open.block.kind == BlockKind::Image)
        {
            self.close();
        } else if take(&mut self.cell_link) {
            self.links.pop();
        }
    }
}

/// Takes `cost` from what is left of the bound, before the memory it stands for is taken.
fn charge(left: &mut usize, cost: usize) -> Result<(), AttemptFailure> {
    *left = left.checked_sub(cost).ok_or(AttemptFailure::OverBound)?;
    Ok(())
}

fn empty(kind: BlockKind) -> Block {
    Block::builder()
        .kind(kind)
        .children(Vec::new())
        .spans(Vec::new())
        .build()
}

fn blank(block: &Block) -> bool {
    block.children.is_empty()
        && block
            .spans
            .iter()
            .all(|span| span.text.bytes().all(|byte| byte.is_ascii_whitespace()))
}

fn offset(at: usize) -> u64 {
    u64::try_from(at).unwrap_or(u64::MAX)
}

fn hidden_spans(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| {
            let cells = block.rows.iter().flatten().flatten().flatten();
            let hidden = block
                .spans
                .iter()
                .chain(cells)
                .filter(|span| span.marks.contains(&Mark::Hidden))
                .count();
            hidden + hidden_spans(&block.children)
        })
        .sum()
}
