//! The `still` of a Markdown, plain text, code or JSON file: a picture of its first lines, drawn with the built-in
//! fonts in the image child. Hidden text is left out.

use std::iter;

use anyhow::{Context, Result, anyhow};
use lorebay_renderer::{Block, BlockKind, Facts, LinesText, Mark, PreviewText, Span, encode_png};
use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use skrifa::font::glyph::outline::{DrawOptions, PathSink};
use skrifa::{DrawMemory, Font, GlyphId};

use super::dispatch::AttemptFailure;
use super::image::still_of;
use super::kinds::PreviewFileKind;
use super::plain_text::{preview_text, source_text};
use super::renditions::Rendition;
use super::svg::{FONTS, picture_of};
use crate::PreviewWork;

/// `None` when the text or its still passes its bound.
pub(super) fn still(
    source: &[u8],
    kind: PreviewFileKind,
    work: &PreviewWork,
) -> Result<Option<Rendition>> {
    let preview = match preview_text(&source_text(source)?, kind, work) {
        Ok(preview) => preview,
        Err(AttemptFailure::OverBound) => return Ok(None),
        Err(AttemptFailure::Failed(error) | AttemptFailure::Unreached(error)) => return Err(error),
        Err(
            AttemptFailure::Busy
            | AttemptFailure::Locked
            | AttemptFailure::Refused
            | AttemptFailure::SourceTooLarge,
        ) => return Err(anyhow!("the file's text was refused")),
    };
    let mut page = Page::new()?;
    match preview {
        PreviewText::Lines(text) => page.lines(&text, kind),
        PreviewText::Markdown(text) => page.children(&text.blocks, 0),
        PreviewText::Table(_) => return Err(anyhow!("a table has no text still")),
    }
    still_of(
        picture_of(page.canvas)?,
        &Facts::default(),
        encode_png,
        work,
    )
}

// A tile's frame is 4:3.
const WIDTH: u32 = 960;
const HEIGHT: u32 = 720;
// Margins and text sizes are the web's text thumbnail's, as shares of its width.
const MARGIN_X: f32 = 77.0;
const MARGIN_Y: f32 = 67.0;
const TEXT_SIZE: f32 = 35.0;
const TITLE_SIZE: f32 = 54.0;
const HEADING_SIZE: f32 = 44.0;
const RIGHT: f32 = WIDTH as f32 - MARGIN_X;
const BOTTOM: f32 = HEIGHT as f32 - MARGIN_Y;
// A line's height and its baseline, in text sizes; the descenders take what is left below.
const LINE_HEIGHT: f32 = 1.5;
const BASELINE: f32 = 1.15;
const BLOCK_GAP: f32 = 17.0;
const INDENT: f32 = 35.0;
const MAX_INDENTS: usize = 4;
// The monospaced font's width, in text sizes.
const CELL_WIDTH: f32 = 0.6;
const TAB_CELLS: f32 = 4.0;
// More than a page shows; it ends the work on characters without width, which never reach a margin.
const PAGE_CHARACTERS: usize = 4_000;
const INK: [u8; 3] = [0x10, 0x26, 0x2c];
const BULLET: &str = "\u{2022} ";
const CELL_SEPARATOR: &str = " | ";
// The place of Noto Sans SC in `FONTS`.
const CHINESE_FONT: usize = 3;

/// What happens to a line that passes the right margin.
#[derive(Clone, Copy)]
enum Overflow {
    Cut,
    Wrap,
}

/// Each value is the place of the style's own font in `FONTS`.
#[derive(Clone, Copy)]
enum Style {
    Bold = 1,
    Mono = 2,
    Regular = 0,
}

/// A character on the line being filled.
struct Placed {
    font: usize,
    glyph: GlyphId,
    size: f32,
    x: f32,
}

/// The picture, and the line being filled.
struct Page {
    canvas: Pixmap,
    fonts: [Font; 4],
    size: f32,
    overflow: Overflow,
    /// Where this line starts, and where the lines after it do.
    start: f32,
    indent: f32,
    top: f32,
    x: f32,
    line: Vec<Placed>,
    /// How many of `line`'s characters stand before the last place it may break.
    break_at: Option<usize>,
    breaks_after: bool,
    /// The rest of an unwrapped line is past the right margin.
    cut: bool,
    placed: usize,
}

impl Page {
    fn new() -> Result<Self> {
        let [Some(regular), Some(bold), Some(mono), Some(chinese)] =
            FONTS.map(|font| Font::new(font, 0))
        else {
            return Err(anyhow!("a built-in font can't be read"));
        };
        let mut canvas = Pixmap::new(WIDTH, HEIGHT).context("the drawing has no room")?;
        canvas.fill(Color::WHITE);
        Ok(Self {
            canvas,
            fonts: [regular, bold, mono, chinese],
            size: TEXT_SIZE,
            overflow: Overflow::Wrap,
            start: MARGIN_X,
            indent: MARGIN_X,
            top: MARGIN_Y,
            x: MARGIN_X,
            line: Vec::new(),
            break_at: None,
            breaks_after: false,
            cut: false,
            placed: 0,
        })
    }

    /// Code and JSON are monospaced, their long lines cut; plain text wraps.
    fn lines(&mut self, text: &LinesText, kind: PreviewFileKind) {
        let (style, overflow) = if matches!(kind, PreviewFileKind::Code | PreviewFileKind::Json) {
            (Style::Mono, Overflow::Cut)
        } else {
            (Style::Regular, Overflow::Wrap)
        };
        self.set(TEXT_SIZE, overflow, 0);
        for line in &text.lines {
            if self.full() {
                return;
            }
            self.spans(&line.spans, style);
            self.end_line();
        }
    }

    /// Draws a block `level` lists and quotes deep.
    fn block(&mut self, block: &Block, level: usize) {
        let body = (TEXT_SIZE, Style::Regular, Overflow::Wrap);
        match block.kind {
            BlockKind::Code => {
                self.paragraph(&block.spans, level, (TEXT_SIZE, Style::Mono, Overflow::Cut));
            }
            BlockKind::Heading => {
                let size = if block.level == Some(1) {
                    TITLE_SIZE
                } else {
                    HEADING_SIZE
                };
                self.paragraph(&block.spans, level, (size, Style::Bold, Overflow::Wrap));
            }
            BlockKind::HtmlAsText | BlockKind::Image | BlockKind::Paragraph => {
                self.paragraph(&block.spans, level, body);
            }
            BlockKind::Item | BlockKind::Quote => self.children(&block.children, level + 1),
            BlockKind::List => self.list(block, level),
            BlockKind::Rule => self.top += BLOCK_GAP,
            BlockKind::Table => self.table(block, level),
        }
    }

    fn children(&mut self, blocks: &[Block], level: usize) {
        for block in blocks.iter().filter(|block| shows(block)) {
            if self.full() {
                return;
            }
            self.block(block, level);
            if level == 0 {
                self.top += BLOCK_GAP;
            }
        }
    }

    fn paragraph(
        &mut self,
        spans: &[Span],
        level: usize,
        (size, style, overflow): (f32, Style, Overflow),
    ) {
        self.set(size, overflow, level);
        self.spans(spans, style);
        if !self.line.is_empty() {
            self.end_line();
        }
    }

    fn list(&mut self, list: &Block, level: usize) {
        if !self.line.is_empty() {
            self.end_line();
        }
        for (child, offset) in list.children.iter().zip(0_u64..) {
            if self.full() {
                return;
            }
            if !shows(child) {
                continue;
            }
            // Past the parser's depth limit a list also holds text of its own.
            if child.kind != BlockKind::Item {
                self.block(child, level + 1);
                continue;
            }
            let marker = list.start.map_or_else(
                || BULLET.to_owned(),
                |start| format!("{}. ", start.saturating_add(offset)),
            );
            self.item(child, level, &marker);
        }
    }

    /// The marker, then the item's text and blocks a level in; all but a list start on the marker's line.
    fn item(&mut self, item: &Block, level: usize, marker: &str) {
        self.set(TEXT_SIZE, Overflow::Wrap, level);
        self.write(marker, Style::Regular);
        self.indent = indent(level + 1);
        if item.spans.iter().any(visible) {
            self.spans(&item.spans, Style::Regular);
            self.end_line();
        }
        self.children(&item.children, level + 1);
        if !self.line.is_empty() {
            self.end_line();
        }
    }

    /// A line for each row, the header row bold.
    fn table(&mut self, table: &Block, level: usize) {
        self.set(TEXT_SIZE, Overflow::Wrap, level);
        let mut style = Style::Bold;
        for row in table.rows.iter().flatten() {
            if self.full() {
                return;
            }
            for (column, cell) in row.iter().enumerate() {
                if column > 0 {
                    self.write(CELL_SEPARATOR, style);
                }
                self.spans(cell, style);
            }
            self.end_line();
            style = Style::Regular;
        }
    }

    /// The spans that aren't hidden, those marked `code` or `strong` in their own font.
    fn spans(&mut self, spans: &[Span], style: Style) {
        for span in spans.iter().filter(|span| !hidden(span)) {
            if self.full() {
                return;
            }
            let style = if span.marks.contains(&Mark::Code) {
                Style::Mono
            } else if span.marks.contains(&Mark::Strong) {
                Style::Bold
            } else {
                style
            };
            self.write(&span.text, style);
        }
    }

    /// Sets how what follows is drawn; a line already started keeps its place.
    fn set(&mut self, size: f32, overflow: Overflow, level: usize) {
        self.size = size;
        self.overflow = overflow;
        self.indent = indent(level);
        if self.line.is_empty() {
            self.start = self.indent;
            self.x = self.indent;
        }
    }

    fn full(&self) -> bool {
        self.placed >= PAGE_CHARACTERS || self.top >= BOTTOM
    }

    fn write(&mut self, text: &str, style: Style) {
        for character in text.chars() {
            if self.full() {
                return;
            }
            match character {
                '\n' => self.end_line(),
                _ if self.cut => {}
                '\t' => self.tab(),
                // Soft hyphens and variation selectors draw nothing of their own.
                '\u{AD}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}' => {}
                _ if character.is_control() => {}
                _ => self.place(substitute(character), style),
            }
        }
    }

    fn place(&mut self, character: char, style: Style) {
        let (font, glyph) = self.glyph(character, style);
        let face = &self.fonts[font];
        let advance =
            face.glyph_metrics().h_advance(glyph) * self.size / f32::from(face.units_per_em());
        // A line may break after a space, and beside a character of the Chinese font.
        if (self.breaks_after || font == CHINESE_FONT) && !self.line.is_empty() {
            self.break_at = Some(self.line.len());
        }
        // A character at the line's start stays there whatever its width, so wrapping ends.
        while self.x + advance > RIGHT && self.x > self.start {
            match self.overflow {
                Overflow::Cut => {
                    self.cut = true;
                    return;
                }
                Overflow::Wrap if character == ' ' => {
                    self.end_line();
                    return;
                }
                Overflow::Wrap => self.wrap(),
            }
        }
        if !self.fits() {
            self.top = BOTTOM;
            return;
        }
        self.line.push(Placed {
            font,
            glyph,
            size: self.size,
            x: self.x,
        });
        self.x += advance;
        self.placed += 1;
        self.breaks_after = character == ' ' || font == CHINESE_FONT;
    }

    /// The style's own font's glyph, else the first font's that has one, else the style's empty box.
    fn glyph(&self, character: char, style: Style) -> (usize, GlyphId) {
        let own = style as usize;
        iter::once(own)
            .chain(0..self.fonts.len())
            .find_map(|font| Some((font, self.fonts[font].charmap().map_unicode(character)?)))
            .unwrap_or((own, GlyphId::NOTDEF))
    }

    /// Moves to the next multiple of 4 cells from the line's start.
    fn tab(&mut self) {
        let stop = TAB_CELLS * CELL_WIDTH * self.size;
        let x = self.start + (((self.x - self.start) / stop).floor() + 1.0) * stop;
        if x <= RIGHT {
            self.x = x;
            self.breaks_after = true;
            return;
        }
        match self.overflow {
            Overflow::Cut => self.cut = true,
            Overflow::Wrap => self.end_line(),
        }
    }

    /// Ends the line at its last break, if what follows it fits the next line, else where it stands.
    fn wrap(&mut self) {
        let at = self.break_at.filter(|&at| {
            self.line
                .get(at)
                .is_some_and(|first| self.x - first.x <= RIGHT - self.indent)
        });
        let rest = self.line.split_off(at.unwrap_or(self.line.len()));
        let (end, from) = (self.x, rest.first().map_or(self.x, |first| first.x));
        self.end_line();
        let shift = from - self.start;
        self.x = end - shift;
        self.line.extend(rest.into_iter().map(|placed| Placed {
            x: placed.x - shift,
            ..placed
        }));
    }

    fn fits(&self) -> bool {
        self.top + self.size * LINE_HEIGHT <= BOTTOM
    }

    /// Draws the line, when it fits above the bottom margin, and moves to the next.
    fn end_line(&mut self) {
        if self.fits() {
            let baseline = self.top + self.size * BASELINE;
            for placed in &self.line {
                fill(&mut self.canvas, &self.fonts[placed.font], placed, baseline);
            }
        }
        self.top += self.size * LINE_HEIGHT;
        self.line.clear();
        self.break_at = None;
        self.cut = false;
        self.start = self.indent;
        self.x = self.indent;
    }
}

/// A glyph's outline, as skrifa draws it, in the font's units.
#[derive(Default)]
struct Sink(PathBuilder);

impl PathSink for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to(cx, cy, x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }

    fn close(&mut self) {
        self.0.close();
    }
}

fn fill(canvas: &mut Pixmap, font: &Font, placed: &Placed, baseline: f32) {
    let mut sink = Sink::default();
    // A glyph without ink, such as a space's, or with an outline that can't be drawn is left out.
    if let Some(glyph) = font.outline_glyphs().get(placed.glyph)
        && glyph
            .draw(&DrawOptions::default(), DrawMemory::Scratch, &mut sink)
            .is_ok()
        && let Some(path) = sink.0.finish()
    {
        let scale = placed.size / f32::from(font.units_per_em());
        let [red, green, blue] = INK;
        let mut ink = Paint::default();
        ink.set_color_rgba8(red, green, blue, u8::MAX);
        // A font's `y` points up.
        let transform = Transform::from_row(scale, 0.0, 0.0, -scale, placed.x, baseline);
        canvas.fill_path(&path, &ink, FillRule::Winding, transform, None);
    }
}

/// The fonts lack these marks, so similar characters they have stand for them.
fn substitute(character: char) -> char {
    match character {
        // Check marks and the checked box become a check mark, crosses a multiplication sign.
        '\u{2611}' | '\u{2705}' | '\u{2714}' => '\u{2713}',
        '\u{2716}' | '\u{2717}' | '\u{2718}' | '\u{274C}' => '\u{D7}',
        // The empty box and the crossed box keep their shapes.
        '\u{2610}' => '\u{25A1}',
        '\u{2612}' => '\u{22A0}',
        _ => character,
    }
}

/// A block left with only hidden or blank text takes no space.
fn shows(block: &Block) -> bool {
    let cells = block.rows.iter().flatten().flatten().flatten();
    block.kind == BlockKind::Rule
        || block.spans.iter().chain(cells).any(visible)
        || block.children.iter().any(shows)
}

fn visible(span: &Span) -> bool {
    !hidden(span) && !span.text.trim().is_empty()
}

fn hidden(span: &Span) -> bool {
    span.marks.contains(&Mark::Hidden)
}

fn indent(level: usize) -> f32 {
    MARGIN_X + INDENT * level.min(MAX_INDENTS) as f32
}

#[cfg(test)]
mod tests {
    use lorebay_renderer::read_pack;

    use super::*;

    #[test]
    fn still_keeps_ink_left_of_right_margin() {
        let word = "W".repeat(35);
        let tabs = "\t".repeat(9);
        let markdown = PreviewFileKind::Markdown;
        let cases = [
            ("a long word in an item", markdown, format!("- {word}")),
            (
                "a long word quoted in an item",
                markdown,
                format!("- > > > > {word}"),
            ),
            ("a long heading in an item", markdown, format!("- # {word}")),
            (
                "a wide character after tabs",
                PreviewFileKind::PlainText,
                format!("{tabs}\u{2E3B}"),
            ),
            (
                "a wide character after tabs in code",
                PreviewFileKind::Code,
                format!("{tabs}\u{2E3B}\nx"),
            ),
            (
                "a long line of Chinese",
                PreviewFileKind::PlainText,
                "\u{4E2D}".repeat(40),
            ),
        ];
        let past: Vec<_> = cases
            .into_iter()
            .filter_map(|(case, kind, source)| {
                let work = PreviewWork::default();
                let rendition = still(source.as_bytes(), kind, &work).unwrap().unwrap();
                let parts = read_pack(&rendition.bytes).unwrap();
                let part = parts.iter().find(|part| part.name == "960").unwrap();
                let picture = image::load_from_memory(part.bytes).unwrap().into_luma8();
                let rightmost = picture
                    .enumerate_pixels()
                    .filter(|(.., pixel)| pixel.0[0] < 128)
                    .map(|(x, ..)| x)
                    .max();
                // A case that draws nothing proves nothing.
                let within = rightmost.is_some_and(|x| x < RIGHT as u32);
                (!within).then_some((case, rightmost))
            })
            .collect();
        assert!(past.is_empty(), "rightmost dark pixels: {past:?}");
    }
}
