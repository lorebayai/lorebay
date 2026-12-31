use std::mem::replace;

/// Outline text as one reader sees it. Personal marks count as their longer form so they cannot move cuts.
#[derive(Clone, Default)]
pub(in crate::domain) struct Marked {
    pieces: Vec<Piece>,
}

#[derive(Clone)]
enum Piece {
    Mark { shown: String, chars: usize },
    Shared(String),
}

/// A piece and the byte in it before which the text is cut.
type Cut = (usize, usize);

impl Marked {
    /// Words that read `own` to the agent they are about and `plain` to everyone else.
    pub(in crate::domain) fn mark(plain: impl Into<String>, own: &str, mine: bool) -> Self {
        let plain = plain.into();
        let chars = plain.chars().count().max(own.chars().count());
        let shown = if mine { own.to_owned() } else { plain };
        Self {
            pieces: vec![Piece::Mark { shown, chars }],
        }
    }

    pub(in crate::domain) fn join(items: impl IntoIterator<Item = Self>, separator: &str) -> Self {
        let mut items = items.into_iter();
        let first = items.next().unwrap_or_default();
        items.fold(first, |all, item| all.then(separator).then(item))
    }

    pub(in crate::domain) fn then(mut self, more: impl Into<Self>) -> Self {
        self.pieces.extend(more.into().pieces);
        self
    }

    pub(in crate::domain) fn chars(&self) -> usize {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Mark { chars, .. } => *chars,
                Piece::Shared(text) => text.chars().count(),
            })
            .sum()
    }

    pub(in crate::domain) fn written(&self) -> String {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Mark { shown, .. } => shown.as_str(),
                Piece::Shared(text) => text.as_str(),
            })
            .collect()
    }

    pub(in crate::domain) fn truncated(self, max: usize) -> Self {
        let (end, _) = self.fit(max);
        self.cut(end).0
    }

    /// Splits off at most `max` characters, ending after their last line break if they have one.
    pub(in crate::domain) fn split_at_line_end(self, max: usize) -> (Self, Self) {
        let (end, line_end) = self.fit(max);
        self.cut(line_end.unwrap_or(end))
    }

    /// Where the longest head of at most `max` characters ends, and where its last line does.
    fn fit(&self, max: usize) -> (Cut, Option<Cut>) {
        let (mut used, mut end, mut line_end) = (0_usize, (0, 0), None);
        for (cut, chars, ends_line) in self.steps() {
            if used + chars > max {
                break;
            }
            used += chars;
            end = cut;
            if ends_line {
                line_end = Some(cut);
            }
        }
        (end, line_end)
    }

    /// Each mark or shared character: the cut after it, its count and whether it ends a line.
    fn steps(&self) -> impl Iterator<Item = (Cut, usize, bool)> {
        self.pieces.iter().enumerate().flat_map(|(index, piece)| {
            let (mark, shared) = match piece {
                Piece::Mark { chars, .. } => (Some(((index + 1, 0), *chars, false)), ""),
                Piece::Shared(text) => (None, text.as_str()),
            };
            let characters = shared
                .char_indices()
                .map(move |(at, ch)| ((index, at + ch.len_utf8()), 1, ch == '\n'));
            mark.into_iter().chain(characters)
        })
    }

    fn cut(mut self, (index, byte): Cut) -> (Self, Self) {
        let mut tail = self.pieces.split_off(index);
        if byte > 0
            && let Some(Piece::Shared(text)) = tail.first_mut()
        {
            let rest = text.split_off(byte);
            self.pieces.push(Piece::Shared(replace(text, rest)));
        }
        (self, Self { pieces: tail })
    }
}

impl From<String> for Marked {
    fn from(text: String) -> Self {
        Self {
            pieces: vec![Piece::Shared(text)],
        }
    }
}

impl From<&str> for Marked {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
