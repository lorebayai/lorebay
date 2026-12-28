//! Tells where a page's text moves to another line without an operator that ends one.

use lopdf::content::Operation;

/// Feed it every operation of a page, in order.
#[derive(Default)]
pub(super) struct LineMoves {
    font_size: f32,
    y: f32,
    scale: f32,
    shown: bool,
}

impl LineMoves {
    pub(super) fn starts_line(&mut self, op: &Operation) -> bool {
        let number = |index: usize| op.operands.get(index).and_then(|v| v.as_float().ok());
        let y = match op.operator.as_str() {
            "BT" => {
                (self.y, self.scale, self.shown) = (0.0, 1.0, false);
                None
            }
            "Tf" => {
                self.font_size = number(1).map_or(self.font_size, f32::abs);
                None
            }
            "Tj" | "TJ" | "'" | "\"" => {
                self.shown = true;
                None
            }
            "Td" | "TD" => number(1).map(|ty| self.y + ty * self.scale),
            "Tm" => {
                self.scale = number(3).unwrap_or(self.scale);
                number(5)
            }
            _ => None,
        };
        let Some(y) = y else {
            return false;
        };
        // A superscript or subscript moves by half the font size at most.
        let moved = (y - self.y).abs() > self.font_size * self.scale.abs() / 2.0;
        self.y = y;
        moved && self.shown
    }
}

/// Adds a `T*` at each such move, so text extraction ends the line there.
pub(super) fn end_moved_lines(operations: Vec<Operation>) -> Vec<Operation> {
    let mut lines = LineMoves::default();
    operations
        .into_iter()
        .flat_map(|op| {
            let line_end = lines
                .starts_line(&op)
                .then(|| Operation::new("T*", Vec::new()));
            line_end.into_iter().chain([op])
        })
        .collect()
}
