//! Syntax classes for the `lines` of a code or JSON file.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use lorebay_renderer::{Line, LinesText, Span, Token};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use two_face::syntax::extra_newlines;

// The design drops every class of a file with a longer line.
const MAX_LINE_BYTES: usize = 4_096;
// Each piece costs about 45 bytes of JSON and 110 of memory, so this holds both within the rendition's bound.
const MAX_PIECES: usize = 100_000;
// The attempt's cut does not stop a blocking thread, so highlighting stops itself.
const TIME_LIMIT: Duration = Duration::from_secs(20);

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(extra_newlines);

static CLASSES: LazyLock<Vec<(Scope, Token)>> = LazyLock::new(|| {
    [
        ("comment", Token::Comment),
        ("constant", Token::Constant),
        ("entity", Token::Entity),
        ("invalid", Token::Invalid),
        ("keyword", Token::Keyword),
        ("markup", Token::Markup),
        ("punctuation", Token::Punctuation),
        ("storage", Token::Storage),
        ("string", Token::String),
        ("support", Token::Support),
        ("variable", Token::Variable),
    ]
    .into_iter()
    .filter_map(|(name, token)| Scope::new(name).ok().map(|scope| (scope, token)))
    .collect()
});

/// Names the language of the file `name` and gives its lines their classes, where they fit.
pub(super) fn highlight(text: &mut LinesText, name: &str) {
    let Some(syntax) = syntax_of(name) else {
        return;
    };
    text.language = Some(syntax.name.clone());
    let long =
        |line: &Line| line.spans.iter().map(|span| span.text.len()).sum::<usize>() > MAX_LINE_BYTES;
    if text.lines.iter().any(long) {
        return;
    }
    if let Some(lines) = colored(syntax, &text.lines) {
        text.lines = lines;
    }
}

fn syntax_of(name: &str) -> Option<&'static SyntaxReference> {
    let base = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    let by = |extension| SYNTAXES.find_syntax_by_extension(extension);
    // `.env.py` is an environment file, so the family never goes by its last part.
    if base == ".env" || base.starts_with(".env.") {
        return by(&base).or_else(|| by(".env"));
    }
    by(&base).or_else(|| {
        base.rsplit_once('.')
            .and_then(|(_, extension)| by(extension))
    })
}

/// `lines` with their classes, or `None` when the grammar fails or the classes pass their limits.
fn colored(syntax: &SyntaxReference, lines: &[Line]) -> Option<Vec<Line>> {
    let started = Instant::now();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut pieces = 0;
    let mut colored = Vec::with_capacity(lines.len());
    for line in lines {
        if started.elapsed() > TIME_LIMIT {
            return None;
        }
        let classes = classes(&mut state, &mut stack, line)?;
        let spans = split(&line.spans, &classes, MAX_PIECES - pieces)?;
        pieces += spans.len();
        colored.push(Line {
            number: line.number,
            spans,
        });
    }
    Some(colored)
}

/// Where each class of `line` ends, in order, moving `state` and `stack` past the line.
fn classes(
    state: &mut ParseState,
    stack: &mut ScopeStack,
    line: &Line,
) -> Option<Vec<(usize, Option<Token>)>> {
    let mut text: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    let len = text.len();
    text.push('\n');
    let mut classes = Vec::new();
    let mut from = 0;
    for (offset, op) in state.parse_line(&text, &SYNTAXES).ok()? {
        let offset = offset.min(len);
        if offset > from {
            classes.push((offset, class(stack)));
            from = offset;
        }
        stack.apply(&op).ok()?;
    }
    if len > from {
        classes.push((len, class(stack)));
    }
    Some(classes)
}

/// The class of the innermost scope that has one.
fn class(stack: &ScopeStack) -> Option<Token> {
    stack.as_slice().iter().rev().find_map(|&scope| {
        CLASSES
            .iter()
            .find(|(prefix, _)| prefix.is_prefix_of(scope))
            .map(|&(_, token)| token)
    })
}

/// A line's `spans` split where its class changes, a hidden span kept whole under its first character's class, or
/// `None` past `room` pieces.
fn split(spans: &[Span], classes: &[(usize, Option<Token>)], room: usize) -> Option<Vec<Span>> {
    let mut split: Vec<Span> = Vec::new();
    let mut classes = classes.iter().copied().peekable();
    let mut start = 0;
    for span in spans {
        let end = start + span.text.len();
        let mut from = start;
        while from < end {
            while classes.next_if(|&(until, _)| until <= from).is_some() {}
            let (until, token) = classes.peek().copied()?;
            let to = if span.marks.is_empty() {
                until.min(end)
            } else {
                end
            };
            let part = span.text.get(from - start..to - start)?;
            let full = split.len() == room;
            match split.last_mut() {
                Some(last) if last.token == token && last.marks == span.marks => {
                    last.text.push_str(part);
                }
                _ if full => return None,
                _ => split.push(Span {
                    text: part.to_owned(),
                    marks: span.marks.clone(),
                    token,
                    href: None,
                }),
            }
            from = to;
        }
        start = end;
    }
    Some(split)
}

#[cfg(test)]
mod tests {
    use two_face::acknowledgement::listing;

    use super::SYNTAXES;

    #[test]
    fn syntax_notices_match_embedded_definitions() {
        // two-face lists these licenses too, but its `fancy-regex` build leaves their definitions out.
        let left_out = [
            ("JavaScript (Babel)", "JavaScript_(Babel)"),
            ("PowerShell", "PowerShell"),
            ("Salt State (SLS)", "SLS"),
            ("Hosts File", "hosts"),
        ]
        .map(|(syntax, folder)| {
            assert!(SYNTAXES.find_syntax_by_name(syntax).is_none(), "{syntax}");
            format!("syntaxes/02_Extra/{folder}/LICENSE")
        });

        let notices: String = listing()
            .for_syntaxes()
            .iter()
            .map(|license| (license.rel_path.display().to_string(), &license.text))
            .filter(|(path, _)| !left_out.contains(path))
            .map(|(path, text)| format!("\n## Syntax definitions: {path}\n\n{}\n", text.trim_end()))
            .collect();

        assert!(
            notices == include_str!("SYNTAX-NOTICES.txt"),
            "SYNTAX-NOTICES.txt differs from the licenses two-face gives"
        );
    }
}
