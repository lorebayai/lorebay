use std::collections::{BTreeMap, BTreeSet};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Message, Pattern, PatternElement};
use fluent_syntax::parser;

use crate::{Catalog, Catalogs, File, Locale};

/// Builds a [`Message`](crate::Message) from the caller's `messages` module, and fails the
/// compile unless its English files define the ID with exactly the named values.
///
/// `message!(messages, "task-title-too-long", limit = Value::Count(200))`
#[macro_export]
macro_rules! message {
    ($messages:ident, $id:literal $(, $name:ident = $value:expr)* $(,)?) => {{
        const _: () = $crate::assert_uses($messages::FILES, $id, &[$(stringify!($name)),*]);
        $messages::MESSAGES.__message($id)$(.__with(stringify!($name), $value))*
    }};
}

#[doc(hidden)]
#[expect(clippy::panic, reason = "a panic in a constant is the compile error")]
pub const fn assert_uses(files: &[File], id: &str, names: &[&str]) {
    let Some(value) = english_value(files, id.as_bytes()) else {
        panic!("message! names an ID that no English file defines");
    };
    assert!(
        !value.trim_ascii().is_empty(),
        "message! names an ID whose English message has no value"
    );
    let mut scan = Scan {
        rest: value,
        inside: false,
    };
    while let Some((name, after)) = next_name(scan) {
        assert!(
            holds(names, name),
            "message! lacks a value that the English message names"
        );
        scan = after;
    }
    let mut passed = names;
    while let [name, others @ ..] = passed {
        assert!(
            formats(value, name.as_bytes()),
            "message! passes a value that the English message doesn't name"
        );
        passed = others;
    }
}

impl Catalogs {
    /// The files that don't parse and the IDs one locale defines twice.
    pub fn conflicts(&self) -> Vec<String> {
        let mut faults = Vec::new();
        let mut defined = BTreeMap::new();
        for file in self.catalogs.iter().flat_map(|catalog| catalog.files) {
            let (messages, parsed) = read(file);
            if !parsed {
                faults.push(format!("{}: {}.ftl doesn't parse", file.locale, file.name));
            }
            for (id, _) in messages {
                if let Some(first) = defined.insert((file.locale, id), file.name) {
                    faults.push(format!(
                        "{}: {id} is defined in {first}.ftl and {}.ftl",
                        file.locale, file.name
                    ));
                }
            }
        }
        faults
    }

    /// `conflicts`, and for each offered language the messages, attributes and value names that
    /// differ from English.
    pub fn check(&self) -> Vec<String> {
        let mut faults = self.conflicts();
        let translated = self
            .offered
            .iter()
            .filter(|locale| **locale != Locale::ENGLISH && **locale != Locale::FIXTURE);
        for locale in translated {
            for catalog in &self.catalogs {
                compare(catalog, *locale, &mut faults);
            }
        }
        faults
    }
}

/// The value names of each pattern of a message: its value (`None`) and its attributes.
type Shape = BTreeMap<Option<&'static str>, BTreeSet<&'static str>>;

/// The text of a value left to scan, and whether it starts inside an expression.
#[derive(Clone, Copy)]
struct Scan<'a> {
    rest: &'a [u8],
    inside: bool,
}

fn compare(catalog: &Catalog, locale: Locale, faults: &mut Vec<String>) {
    let language = locale.as_str();
    let translated = shapes(catalog, language);
    for (id, english) in shapes(catalog, Locale::ENGLISH.as_str()) {
        for (attribute, names) in english {
            let at = attribute.map_or_else(|| id.to_owned(), |name| format!("{id}.{name}"));
            match translated.get(id).and_then(|shape| shape.get(&attribute)) {
                None => faults.push(format!("{language}: {at} is missing")),
                Some(other) if *other != names => faults.push(format!(
                    "{language}: {at} names {other:?} where English names {names:?}"
                )),
                Some(_) => {}
            }
        }
    }
}

fn shapes(catalog: &Catalog, locale: &str) -> BTreeMap<&'static str, Shape> {
    catalog
        .files
        .iter()
        .filter(|file| file.locale == locale)
        .flat_map(|file| read(file).0)
        .collect()
}

/// A file's messages, and whether all of it parsed.
fn read(file: &File) -> (Vec<(&'static str, Shape)>, bool) {
    let (resource, parsed) = match parser::parse(file.source) {
        Ok(resource) => (resource, true),
        Err((resource, _)) => (resource, false),
    };
    let messages = resource.body.iter().filter_map(|entry| match entry {
        Entry::Message(message) => Some((message.id.name, shape(message))),
        _ => None,
    });
    (messages.collect(), parsed)
}

fn shape(message: &Message<&'static str>) -> Shape {
    let value = message.value.iter().map(|value| (None, value));
    let attributes = message
        .attributes
        .iter()
        .map(|attribute| (Some(attribute.id.name), &attribute.value));
    value
        .chain(attributes)
        .map(|(attribute, pattern)| {
            let mut names = BTreeSet::new();
            pattern_names(pattern, &mut names);
            (attribute, names)
        })
        .collect()
}

fn pattern_names(pattern: &Pattern<&'static str>, names: &mut BTreeSet<&'static str>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_names(expression, names);
        }
    }
}

fn expression_names(expression: &Expression<&'static str>, names: &mut BTreeSet<&'static str>) {
    match expression {
        Expression::Inline(inline) => inline_names(inline, names),
        Expression::Select { selector, variants } => {
            inline_names(selector, names);
            for variant in variants {
                pattern_names(&variant.value, names);
            }
        }
    }
}

fn inline_names(inline: &InlineExpression<&'static str>, names: &mut BTreeSet<&'static str>) {
    match inline {
        InlineExpression::FunctionReference { arguments, .. } => {
            for argument in &arguments.positional {
                inline_names(argument, names);
            }
        }
        InlineExpression::Placeable { expression } => expression_names(expression, names),
        InlineExpression::VariableReference { id } => {
            names.insert(id.name);
        }
        _ => {}
    }
}

// The functions below read Fluent as bytes, since a constant can't run the parser.

/// The value of `id` in the English file that defines it, without its attributes.
const fn english_value<'a>(files: &'a [File], id: &[u8]) -> Option<&'a [u8]> {
    let mut files = files;
    while let [file, others @ ..] = files {
        if same(file.locale.as_bytes(), Locale::ENGLISH.as_str().as_bytes()) {
            let mut rest = file.source.as_bytes();
            let mut line_start = true;
            while let [byte, after @ ..] = rest {
                if line_start && let Some(value) = defined(rest, id) {
                    return Some(to_value_end(value));
                }
                line_start = *byte == b'\n';
                rest = after;
            }
        }
        files = others;
    }
    None
}

/// What follows `=` where this line defines `id`.
const fn defined<'a>(line: &'a [u8], id: &[u8]) -> Option<&'a [u8]> {
    let mut rest = line;
    let mut id = id;
    while let [expected, others @ ..] = id {
        match rest {
            [byte, after @ ..] if *byte == *expected => rest = after,
            _ => return None,
        }
        id = others;
    }
    while let [b' ', after @ ..] = rest {
        rest = after;
    }
    match rest {
        [b'=', after @ ..] => Some(after),
        _ => None,
    }
}

/// The text up to the next line that starts an attribute, an entry or a comment.
const fn to_value_end(text: &[u8]) -> &[u8] {
    let mut length = 0;
    let mut rest = text;
    while let [byte, after @ ..] = rest {
        length += 1;
        if *byte == b'\n'
            && (matches!(after, [b'a'..=b'z' | b'A'..=b'Z' | b'-' | b'#', ..]) || attribute(after))
        {
            break;
        }
        rest = after;
    }
    text.split_at(length).0
}

const fn attribute(line: &[u8]) -> bool {
    let mut rest = line;
    while let [b' ', after @ ..] = rest {
        rest = after;
    }
    matches!(rest, [b'.', ..])
}

/// The next `$name` an expression formats. A `$` outside one is prose.
const fn next_name(scan: Scan<'_>) -> Option<(&[u8], Scan<'_>)> {
    let Scan {
        mut rest,
        mut inside,
    } = scan;
    while let [byte, after @ ..] = rest {
        rest = after;
        match *byte {
            b'{' => inside = true,
            // `]` ends a variant's key, where its text starts.
            b'}' | b']' => inside = false,
            b'"' if inside => rest = after_string(rest),
            b'$' if inside => {
                let mut length = 0;
                let mut name = rest;
                while let [byte, others @ ..] = name {
                    if !(byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-') {
                        break;
                    }
                    length += 1;
                    name = others;
                }
                let (name, rest) = rest.split_at(length);
                return Some((name, Scan { rest, inside }));
            }
            _ => {}
        }
    }
    None
}

/// The text after a string literal's closing quote; the literal can hold a brace.
const fn after_string(text: &[u8]) -> &[u8] {
    let mut rest = text;
    while let [byte, after @ ..] = rest {
        rest = after;
        match *byte {
            b'\\' => {
                if let [_, further @ ..] = rest {
                    rest = further;
                }
            }
            b'"' => break,
            _ => {}
        }
    }
    rest
}

const fn formats(value: &[u8], name: &[u8]) -> bool {
    let mut scan = Scan {
        rest: value,
        inside: false,
    };
    while let Some((used, after)) = next_name(scan) {
        if same(used, name) {
            return true;
        }
        scan = after;
    }
    false
}

const fn holds(names: &[&str], name: &[u8]) -> bool {
    let mut names = names;
    while let [held, others @ ..] = names {
        if same(held.as_bytes(), name) {
            return true;
        }
        names = others;
    }
    false
}

const fn same(first: &[u8], second: &[u8]) -> bool {
    let (mut first, mut second) = (first, second);
    loop {
        match (first, second) {
            ([], []) => return true,
            ([one, others @ ..], [other, rest @ ..]) if *one == *other => {
                first = others;
                second = rest;
            }
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Catalog, Catalogs, File, Locale, assert_uses};

    #[test]
    #[should_panic(expected = "has no value")]
    fn assert_uses_refuses_title_only_message() {
        let headed = File::new("en", "things", "headed =\n    .title = A title\n");
        assert_uses(&[headed], "headed", &[]);
    }

    const FILES: &[File] = &[
        File::new(
            "en",
            "things",
            "gone = English alone\nnamed = Hello, { $name }.\ntitled = Titled\n    .title = A title\ntwice = Once\n",
        ),
        File::new("en", "more", "twice = Twice\n"),
        File::new(
            "zh-CN",
            "things",
            "named = 你好，{ $who }。\ntitled = 有标题\ntwice = 两次\n",
        ),
    ];

    static MESSAGES: Catalog = Catalog::new(FILES);

    #[test]
    fn check_reports_missing_differing_and_duplicate() {
        let mut catalogs = Catalogs::new(&[&MESSAGES]);
        // `new` adds this crate's formats, which have no `zh-CN` yet.
        catalogs.catalogs = vec![&MESSAGES];
        catalogs.offered = vec![Locale::ENGLISH, Locale::FIXTURE, Locale("zh-CN")];
        let faults: Vec<String> = catalogs
            .check()
            .iter()
            .map(|fault| fault.split(' ').take(2).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(
            faults,
            [
                "en: twice",
                "zh-CN: gone",
                "zh-CN: named",
                "zh-CN: titled.title"
            ]
        );
    }
}
