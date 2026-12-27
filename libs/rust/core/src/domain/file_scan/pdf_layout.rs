use std::collections::BTreeSet;

use lopdf::{Document, Object, ObjectId};
use lorebay_types::TextHiddenKind;
use resvg::tiny_skia::{Rect, Transform};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Graphics {
    pub(super) matrix: Transform,
    pub(super) font_size: f32,
    pub(super) leading: f32,
    pub(super) rise: f32,
    pub(super) invisible: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PageBounds {
    area: Option<Rect>,
    unit: f32,
    min_font_pt: f32,
}

impl PageBounds {
    pub(super) fn new(document: &Document, page: ObjectId, min_font_pt: usize) -> Self {
        let area =
            page_box(document, page, b"CropBox").or_else(|| page_box(document, page, b"MediaBox"));
        let unit = document
            .get_dictionary(page)
            .ok()
            .and_then(|dict| dict.get_deref(b"UserUnit", document).ok())
            .and_then(|unit| unit.as_float().ok())
            .filter(|unit| unit.is_finite() && *unit > 0.0)
            .unwrap_or(1.0);
        Self {
            area,
            unit,
            min_font_pt: min_font_pt as f32,
        }
    }

    pub(super) fn hidden_kind(self, state: Graphics, line: Transform) -> Option<TextHiddenKind> {
        let matrix = state.matrix.pre_concat(line);
        if state.invisible || !matrix.is_finite() {
            return Some(TextHiddenKind::HiddenStyle);
        }
        let font = state.font_size.abs();
        if self.unit * font * matrix.kx.hypot(matrix.sy) < self.min_font_pt {
            return Some(TextHiddenKind::TinyFont);
        }
        let area = self.area?;
        let x = matrix.tx + state.rise * matrix.kx;
        let y = matrix.ty + state.rise * matrix.sy;
        // A glyph can extend around its origin; keep runs on the edge of the crop box.
        let x_margin = font * matrix.sx.hypot(matrix.kx);
        let y_margin = font * matrix.ky.hypot(matrix.sy);
        (x + x_margin < area.left()
            || x - x_margin > area.right()
            || y + y_margin < area.top()
            || y - y_margin > area.bottom())
        .then_some(TextHiddenKind::OffPage)
    }
}

pub(super) fn numbers<const N: usize>(items: &[Object]) -> Option<[f32; N]> {
    let mut values = [0.0; N];
    if items.len() != N {
        return None;
    }
    for (value, item) in values.iter_mut().zip(items) {
        let number = item.as_float().ok()?;
        *value = number.is_finite().then_some(number)?;
    }
    Some(values)
}

pub(super) fn matrix(items: &[Object]) -> Option<Transform> {
    let [a, b, c, d, e, f] = numbers(items)?;
    Some(Transform::from_row(a, b, c, d, e, f))
}

pub(super) fn changes_line(previous: Transform, next: Transform, vertical: bool) -> bool {
    let dx = next.tx - previous.tx;
    let dy = next.ty - previous.ty;
    let (a, b) = if vertical {
        (previous.kx, previous.sy)
    } else {
        (previous.sx, previous.ky)
    };
    // A move along the current baseline may be a continuation of the same word.
    let cross = a * dy - b * dx;
    cross.abs() > f32::EPSILON * (a.abs() * dy.abs() + b.abs() * dx.abs())
}

fn page_box(document: &Document, mut id: ObjectId, name: &[u8]) -> Option<Rect> {
    let mut visited = BTreeSet::new();
    while visited.insert(id) {
        let dict = document.get_dictionary(id).ok()?;
        if let Ok(bounds) = dict.get_deref(name, document) {
            let [x1, y1, x2, y2] = numbers(bounds.as_array().ok()?)?;
            return Rect::from_ltrb(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2));
        }
        id = dict.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}
