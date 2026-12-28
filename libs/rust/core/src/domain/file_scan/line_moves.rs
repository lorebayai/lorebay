//! Tells where a page's text moves to another line without an operator that ends one.

use lopdf::content::Operation;

/// Feed it every operation of a page, in order.
#[derive(Default)]
pub(super) struct LineMoves {
    font_size: f32,
    leading: f32,
    /// The text line matrix `[a b c d e f]`.
    line: [f32; 6],
    shown: bool,
    /// The font size and leading each open `q` restores.
    saved: Vec<(f32, f32)>,
}

impl LineMoves {
    pub(super) fn starts_line(&mut self, op: &Operation) -> bool {
        let number = |index: usize| op.operands.get(index).and_then(|v| v.as_float().ok());
        let across = match op.operator.as_str() {
            "q" => {
                self.saved.push((self.font_size, self.leading));
                None
            }
            "Q" => {
                if let Some(saved) = self.saved.pop() {
                    (self.font_size, self.leading) = saved;
                }
                None
            }
            "BT" => {
                (self.line, self.shown) = ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], false);
                None
            }
            "Tf" => {
                self.font_size = number(1).map_or(self.font_size, f32::abs);
                None
            }
            "TL" => {
                self.leading = number(0).unwrap_or(self.leading);
                None
            }
            "Tj" | "TJ" => {
                self.shown = true;
                None
            }
            // Text extraction ends the line at these itself.
            "T*" => {
                self.advance(0.0, -self.leading);
                None
            }
            "'" | "\"" => {
                self.advance(0.0, -self.leading);
                self.shown = true;
                None
            }
            "Td" | "TD" => number(0).zip(number(1)).map(|(x, y)| {
                if op.operator == "TD" {
                    self.leading = -y;
                }
                self.advance(x, y);
                y
            }),
            "Tm" => {
                let numbers: Vec<_> = op
                    .operands
                    .iter()
                    .filter_map(|v| v.as_float().ok())
                    .collect();
                numbers.try_into().ok().map(|line| self.place(line))
            }
            _ => None,
        };
        // A superscript or subscript moves by half the font size at most.
        self.shown && across.is_some_and(|across| across.abs() > self.font_size / 2.0)
    }

    fn advance(&mut self, x: f32, y: f32) {
        let [a, b, c, d, e, f] = self.line;
        self.line = [a, b, c, d, e + x * a + y * c, f + x * b + y * d];
    }

    /// Sets the line matrix and returns how far across its baseline the line moved, in text space.
    fn place(&mut self, line: [f32; 6]) -> f32 {
        let [a, b, c, d, e, f] = line;
        let [.., old_e, old_f] = self.line;
        self.line = line;
        (a * (f - old_f) - b * (e - old_e)) / (a * d - b * c)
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
