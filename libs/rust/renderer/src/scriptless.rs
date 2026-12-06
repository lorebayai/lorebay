use std::borrow::Cow;
use std::cell::RefCell;
use std::mem::take;
use std::rc::Rc;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED};
use html5ever::serialize::{SerializeOpts, TraversalScope, serialize};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{QuirksMode, TreeBuilderOpts};
use html5ever::{Attribute, ParseOpts, QualName, ns, parse_document};
use markup5ever_rcdom::{Handle, Node, NodeData, RcDom, SerializableHandle};

use crate::convert::{ConvertError, failed};

/// The page as UTF-8 HTML without comments, `script`, `link`, `base` or `meta http-equiv` elements, `set` or
/// `animate` elements that animate a `target`, `srcdoc` attributes, `target` and `ping` on links, or U+001B in
/// text and attribute values; `noscript` content shows in its place, a quirks-mode doctype is dropped so the copy
/// stays in quirks mode, and each `meta` charset names UTF-8. The text of a `style`, `xmp`, `iframe`, `noembed`,
/// `noframes` or `plaintext` element is emptied when it could parse as markup, after a style loses its `<!--` and
/// `-->` markers. Fails when the copy holds U+001B, or a parse of it with scripting off or on still finds any of
/// them.
pub(crate) fn scriptless_html(source: &[u8]) -> Result<Vec<u8>, ConvertError> {
    let html = cleaned(&decode(source))?;
    match reparse_finding(&html) {
        Some(finding) => Err(failed(format!(
            "the scriptless copy parses with a {finding}"
        ))),
        None => Ok(html.into_bytes()),
    }
}

const ANIMATED_ATTRIBUTE: &str = "attributeName";
const CHARSET_ATTRIBUTE: &str = "charset";
const COMMENT_CLOSE: &str = "-->";
const COMMENT_OPEN: &str = "<!--";
const CONTENT_ATTRIBUTE: &str = "content";
const CONTENT_TYPE: &str = "content-type";
const ESCAPE: char = '\u{1b}';
const FORBIDDEN_ELEMENTS: [(&str, Forbidden); 4] = [
    ("base", Forbidden::Base),
    ("link", Forbidden::Link),
    ("noscript", Forbidden::Noscript),
    ("script", Forbidden::Script),
];
const HTTP_EQUIV: &str = "http-equiv";
// Browsers look for a page's encoding label within its first 1,024 bytes.
const LABEL_SCAN_LIMIT: usize = 1_024;
const LEADING_NEWLINE_ELEMENTS: [&str; 3] = ["listing", "pre", "textarea"];
const LINK_ATTRIBUTES: [(&str, Forbidden); 2] =
    [("ping", Forbidden::Ping), (TARGET, Forbidden::Target)];
const LINK_ELEMENTS: [&str; 2] = ["a", "area"];
const MARKUP_OPENERS: [&str; 3] = ["<!", "</", "<?"];
const META: &str = "meta";
const META_OPEN: &str = "<meta";
const NEWLINE: &str = "\n";
const RAW_TEXT_ELEMENTS: [&str; 6] = ["iframe", "noembed", "noframes", "plaintext", "style", "xmp"];
const SRCDOC: &str = "srcdoc";
const STYLE: &str = "style";
const TAG_END: &str = ">";
const TARGET: &str = "target";
const TARGET_ANIMATIONS: [&str; 2] = ["animate", "set"];
const UTF8_LABEL: &str = "utf-8";

/// Markup a scriptless copy never holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Forbidden {
    Base,
    Comment,
    EscapeCharacter,
    HttpEquivMeta,
    Link,
    MarkupInRawText,
    Noscript,
    Ping,
    Script,
    Srcdoc,
    Target,
    TargetAnimation,
}

impl Forbidden {
    fn named(self) -> &'static str {
        match self {
            Self::Base => "base element",
            Self::Comment => "comment",
            Self::EscapeCharacter => "U+001B escape character",
            Self::HttpEquivMeta => "http-equiv meta element",
            Self::Link => "link element",
            Self::MarkupInRawText => "markup in raw text",
            Self::Noscript => "noscript element",
            Self::Ping => "ping attribute",
            Self::Script => "script element",
            Self::Srcdoc => "srcdoc attribute",
            Self::Target => "target attribute",
            Self::TargetAnimation => "target animation element",
        }
    }
}

/// A BOM wins, then the encoding a meta element declares in the first 1,024 bytes, read as the HTML standard's
/// prescan reads it, then UTF-8 when the bytes are valid UTF-8, else windows-1252. A second BOM stays in the text,
/// as a browser keeps it.
fn decode(source: &[u8]) -> String {
    let (encoding, body) = match Encoding::for_bom(source) {
        Some((encoding, length)) => (encoding, source.get(length..).unwrap_or_default()),
        None => (sniffed_encoding(source), source),
    };
    encoding.decode_without_bom_handling(body).0.into_owned()
}

fn sniffed_encoding(source: &[u8]) -> &'static Encoding {
    let head = source.get(..LABEL_SCAN_LIMIT).unwrap_or(source);
    prescan(head).unwrap_or_else(|| {
        if str::from_utf8(source).is_ok() {
            UTF_8
        } else {
            WINDOWS_1252
        }
    })
}

/// The encoding a meta element in `head` declares, by the HTML standard's prescan without its XML declaration
/// steps; None when none does before the bytes run out.
fn prescan(head: &[u8]) -> Option<&'static Encoding> {
    let mut cursor = Cursor {
        bytes: head,
        position: 0,
    };
    while cursor.byte().is_some() {
        if let Scanned::Declared(encoding) = cursor.construct()? {
            return Some(prescanned(encoding));
        }
        cursor.position += 1;
    }
    None
}

/// A browser's prescan reads a UTF-16 label as UTF-8, since the label sits in ASCII-compatible bytes, and
/// `x-user-defined` as windows-1252.
fn prescanned(labeled: &'static Encoding) -> &'static Encoding {
    if [UTF_16BE, UTF_16LE].contains(&labeled) {
        UTF_8
    } else if labeled == X_USER_DEFINED {
        WINDOWS_1252
    } else {
        labeled
    }
}

/// The encoding a `content` value names, by the standard's extraction of a character encoding from a meta element.
fn content_charset(content: &[u8]) -> Option<&'static Encoding> {
    let charset = CHARSET_ATTRIBUTE.as_bytes();
    let mut rest = content;
    loop {
        let start = rest
            .windows(charset.len())
            .position(|window| window.eq_ignore_ascii_case(charset))?;
        rest = rest.get(start + charset.len()..)?.trim_ascii_start();
        if let Some(value) = rest.strip_prefix(b"=") {
            return content_label(value.trim_ascii_start()).and_then(Encoding::for_label);
        }
    }
}

/// A quoted label up to its closing quote, or a bare one up to whitespace or `;`; None when a quote never closes.
fn content_label(value: &[u8]) -> Option<&[u8]> {
    match *value.first()? {
        quote @ (b'"' | b'\'') => {
            let quoted = value.get(1..)?;
            quoted.get(..quoted.iter().position(|&byte| byte == quote)?)
        }
        _ => {
            let end = value
                .iter()
                .position(|&byte| byte.is_ascii_whitespace() || byte == b';')
                .unwrap_or(value.len());
            value.get(..end)
        }
    }
}

/// A position in a page's first bytes as the prescan walks them; each read is None once the bytes run out.
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Cursor<'_> {
    fn byte(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn rest(&self) -> &[u8] {
        self.bytes.get(self.position..).unwrap_or_default()
    }

    fn at(&self, prefix: &str) -> bool {
        self.rest().starts_with(prefix.as_bytes())
    }

    /// Reads the comment, tag or other markup that starts at the position, if one does, and moves to its last byte.
    fn construct(&mut self) -> Option<Scanned> {
        if self.at(COMMENT_OPEN) {
            // The `--` before the `>` can be the opener's own, so `<!-->` ends at once.
            self.skip_to("<!".len(), COMMENT_CLOSE)?;
        } else if self.at_meta() {
            return self.meta();
        } else if self.at_tag() {
            self.skip_until(|byte| byte.is_ascii_whitespace() || byte == b'>')?;
            while let TagPart::Attribute { .. } = self.attribute()? {}
        } else if MARKUP_OPENERS.iter().any(|opener| self.at(opener)) {
            self.skip_to("<".len(), TAG_END)?;
        }
        Some(Scanned::Skipped)
    }

    /// `<meta`, in any case, then whitespace or `/`.
    fn at_meta(&self) -> bool {
        let rest = self.rest();
        rest.get(..META_OPEN.len())
            .is_some_and(|open| open.eq_ignore_ascii_case(META_OPEN.as_bytes()))
            && rest
                .get(META_OPEN.len())
                .is_some_and(|&byte| byte.is_ascii_whitespace() || byte == b'/')
    }

    /// `<`, then an optional `/`, then an ASCII letter.
    fn at_tag(&self) -> bool {
        let name = self
            .rest()
            .strip_prefix(b"<")
            .map(|after| after.strip_prefix(b"/").unwrap_or(after));
        name.and_then(<[u8]>::first)
            .is_some_and(u8::is_ascii_alphabetic)
    }

    fn meta(&mut self) -> Option<Scanned> {
        self.position += META_OPEN.len();
        let mut attributes = MetaAttributes::default();
        while let TagPart::Attribute { name, value } = self.attribute()? {
            attributes.read(name, &value);
        }
        Some(
            attributes
                .encoding()
                .map_or(Scanned::Skipped, Scanned::Declared),
        )
    }

    /// The next attribute by the standard's "get an attribute", its name and value in ASCII lowercase.
    fn attribute(&mut self) -> Option<TagPart> {
        self.skip_until(|byte| !byte.is_ascii_whitespace() && byte != b'/')?;
        let first = self.byte()?;
        if first == b'>' {
            return Some(TagPart::End);
        }
        // The first byte belongs to the name even when it is `=`.
        self.position += 1;
        let mut name = vec![first.to_ascii_lowercase()];
        name.extend(
            self.take_until(|byte| {
                matches!(byte, b'=' | b'/' | b'>') || byte.is_ascii_whitespace()
            })?,
        );
        self.skip_until(|byte| !byte.is_ascii_whitespace())?;
        if self.byte()? != b'=' {
            let value = Vec::new();
            return Some(TagPart::Attribute { name, value });
        }
        self.position += 1;
        let value = self.attribute_value()?;
        Some(TagPart::Attribute { name, value })
    }

    fn attribute_value(&mut self) -> Option<Vec<u8>> {
        self.skip_until(|byte| !byte.is_ascii_whitespace())?;
        match self.byte()? {
            quote @ (b'"' | b'\'') => {
                self.position += 1;
                let value = self.take_until(|byte| byte == quote)?;
                self.position += 1;
                Some(value)
            }
            b'>' => Some(Vec::new()),
            _ => self.take_until(|byte| byte.is_ascii_whitespace() || byte == b'>'),
        }
    }

    /// Moves to the first byte from the position that `end` matches.
    fn skip_until(&mut self, end: impl Fn(u8) -> bool) -> Option<()> {
        self.position += self.rest().iter().position(|&byte| end(byte))?;
        Some(())
    }

    /// Moves to the last byte of the first `pattern` that starts at least `from` bytes past the position.
    fn skip_to(&mut self, from: usize, pattern: &str) -> Option<()> {
        let pattern = pattern.as_bytes();
        let offset = self
            .rest()
            .get(from..)?
            .windows(pattern.len())
            .position(|window| window == pattern)?;
        self.position += from + offset + pattern.len().saturating_sub(1);
        Some(())
    }

    /// The bytes before the first that `end` matches, in ASCII lowercase, leaving the position on that byte.
    fn take_until(&mut self, end: impl Fn(u8) -> bool) -> Option<Vec<u8>> {
        let start = self.position;
        self.skip_until(end)?;
        self.bytes
            .get(start..self.position)
            .map(<[u8]>::to_ascii_lowercase)
    }
}

/// One meta element's attributes as the prescan reads them.
#[derive(Default)]
struct MetaAttributes {
    charset: MetaCharset,
    got_pragma: bool,
    names: Vec<Vec<u8>>,
}

impl MetaAttributes {
    /// Reads one attribute; a name read before is skipped.
    fn read(&mut self, name: Vec<u8>, value: &[u8]) {
        if self.names.contains(&name) {
            return;
        }
        if name == HTTP_EQUIV.as_bytes() {
            self.got_pragma |= value == CONTENT_TYPE.as_bytes();
        } else if name == CONTENT_ATTRIBUTE.as_bytes() && matches!(self.charset, MetaCharset::Unset)
        {
            if let Some(encoding) = content_charset(value) {
                self.charset = MetaCharset::Content(encoding);
            }
        } else if name == CHARSET_ATTRIBUTE.as_bytes() {
            self.charset = MetaCharset::Attribute(Encoding::for_label(value));
        }
        self.names.push(name);
    }

    fn encoding(&self) -> Option<&'static Encoding> {
        match self.charset {
            MetaCharset::Attribute(encoding) => encoding,
            MetaCharset::Content(encoding) => self.got_pragma.then_some(encoding),
            MetaCharset::Unset => None,
        }
    }
}

/// A meta element's charset so far: a `charset` attribute's, which needs no pragma and may name no encoding, or a
/// `content` value's, which counts only with `http-equiv="content-type"`.
#[derive(Default)]
enum MetaCharset {
    Attribute(Option<&'static Encoding>),
    Content(&'static Encoding),
    #[default]
    Unset,
}

/// What the prescan found at a comment, tag or other markup.
enum Scanned {
    Declared(&'static Encoding),
    Skipped,
}

/// What "get an attribute" read: an attribute, or the `>` that ends the tag.
enum TagPart {
    Attribute { name: Vec<u8>, value: Vec<u8> },
    End,
}

fn cleaned(text: &str) -> Result<String, ConvertError> {
    let dom = parse(text, false);
    // The serializer writes only a doctype's name, which would leave quirks mode; no doctype parses as quirks.
    if dom.quirks_mode.get() == QuirksMode::Quirks {
        dom.document
            .children
            .borrow_mut()
            .retain(|child| !matches!(child.data, NodeData::Doctype { .. }));
    }
    strip(&dom.document);
    lift_templates(&dom.document);
    keep_leading_newlines(&dom.document);
    let options = SerializeOpts {
        scripting_enabled: false,
        traversal_scope: TraversalScope::ChildrenOnly(None),
        ..SerializeOpts::default()
    };
    let mut html = Vec::new();
    serialize(
        &mut html,
        &SerializableHandle::from(Rc::clone(&dom.document)),
        options,
    )
    .map_err(failed)?;
    String::from_utf8(html).map_err(failed)
}

fn parse(html: &str, scripting: bool) -> RcDom {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: scripting,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    parse_document(RcDom::default(), options).one(html)
}

/// Walks an explicit stack, since a deep page would overflow the call stack of a recursive walk.
fn strip(document: &Handle) {
    // An escape character lets a copy read as ISO-2022-JP turn text into markup, and removing one can make a tag,
    // so raw text is checked after.
    remove_escapes(document);
    let mut stack = vec![Rc::clone(document)];
    while let Some(node) = stack.pop() {
        clean_attributes(&node);
        clean_raw_text(&node);
        let kept = kept_children(&node);
        stack.extend(kept.iter().cloned());
        *node.children.borrow_mut() = kept;
        stack.extend(template_contents(&node));
    }
}

/// Removes U+001B from every text node and attribute value, template contents included.
fn remove_escapes(document: &Handle) {
    let mut stack = vec![Rc::clone(document)];
    while let Some(node) = stack.pop() {
        stack.extend(node.children.borrow().iter().cloned());
        stack.extend(template_contents(&node));
        match &node.data {
            NodeData::Element { attrs, .. } => attrs
                .borrow_mut()
                .iter_mut()
                .for_each(|attribute| drop_escapes(&mut attribute.value)),
            NodeData::Text { contents } => drop_escapes(&mut contents.borrow_mut()),
            _ => {}
        }
    }
}

fn drop_escapes(text: &mut StrTendril) {
    if text.contains(ESCAPE) {
        *text = StrTendril::from(text.replace(ESCAPE, ""));
    }
}

fn clean_attributes(node: &Handle) {
    let NodeData::Element { name, attrs, .. } = &node.data else {
        return;
    };
    let mut attrs = attrs.borrow_mut();
    attrs.retain(|attribute| forbidden_attribute(name, attribute).is_none());
    if is_named(name, META) {
        attrs
            .iter_mut()
            .filter(|attribute| is_named(&attribute.name, CHARSET_ATTRIBUTE))
            .for_each(|attribute| attribute.value = UTF8_LABEL.into());
    }
}

fn clean_raw_text(node: &Handle) {
    let NodeData::Element { name, .. } = &node.data else {
        return;
    };
    if !holds_raw_text(name) {
        return;
    }
    let text = raw_text(node);
    let body = raw_text_body(name, &text);
    // Parsers disagree about which elements hold raw text, so text another parser could read as markup goes.
    let kept = if holds_markup(&body) { "" } else { &body };
    if kept == text {
        return;
    }
    let mut children = node.children.borrow_mut();
    children.retain(|child| !matches!(child.data, NodeData::Text { .. }));
    if !kept.is_empty() {
        let text_node = Node::new(NodeData::Text {
            contents: RefCell::new(StrTendril::from(kept)),
        });
        text_node.parent.set(Some(Rc::downgrade(node)));
        children.insert(0, text_node);
    }
}

/// The node's children without forbidden elements, each `noscript` replaced by its own kept children.
fn kept_children(node: &Handle) -> Vec<Handle> {
    let mut pending = take(&mut *node.children.borrow_mut());
    pending.reverse();
    let mut kept = Vec::with_capacity(pending.len());
    while let Some(child) = pending.pop() {
        match node_forbidden(&child) {
            None => {
                child.parent.set(Some(Rc::downgrade(node)));
                kept.push(child);
            }
            Some(Forbidden::Noscript) => {
                pending.extend(take(&mut *child.children.borrow_mut()).into_iter().rev());
            }
            Some(_) => {}
        }
    }
    kept
}

/// Moves each template's contents into its children, innermost first, since the serializer writes children only.
fn lift_templates(document: &Handle) {
    let mut templates = Vec::new();
    let mut stack = vec![Rc::clone(document)];
    while let Some(node) = stack.pop() {
        stack.extend(node.children.borrow().iter().cloned());
        if let Some(contents) = template_contents(&node) {
            stack.push(contents);
            templates.push(node);
        }
    }
    for template in templates.iter().rev() {
        let Some(contents) = template_contents(template) else {
            continue;
        };
        let lifted = take(&mut *contents.children.borrow_mut());
        for child in &lifted {
            child.parent.set(Some(Rc::downgrade(template)));
        }
        template.children.borrow_mut().extend(lifted);
    }
}

/// Doubles a leading newline in `pre`, `listing` and `textarea`, since a parse drops one right after the start tag.
fn keep_leading_newlines(document: &Handle) {
    let mut stack = vec![Rc::clone(document)];
    while let Some(node) = stack.pop() {
        stack.extend(node.children.borrow().iter().cloned());
        if !drops_leading_newline(&node) {
            continue;
        }
        let Some(first) = node.children.borrow().first().cloned() else {
            continue;
        };
        if let NodeData::Text { contents } = &first.data {
            let mut text = contents.borrow_mut();
            if text.starts_with(NEWLINE) {
                let doubled = format!("{NEWLINE}{}", *text);
                *text = StrTendril::from(doubled);
            }
        }
    }
}

fn drops_leading_newline(node: &Handle) -> bool {
    matches!(&node.data, NodeData::Element { name, .. }
        if name.ns == ns!(html) && LEADING_NEWLINE_ELEMENTS.iter().any(|element| is_named(name, element)))
}

/// An escape character anywhere in `html`, else the first forbidden thing a parse with scripting off, then on,
/// finds, named.
fn reparse_finding(html: &str) -> Option<String> {
    html.contains(ESCAPE)
        .then_some(Forbidden::EscapeCharacter)
        .or_else(|| {
            [false, true]
                .into_iter()
                .find_map(|scripting| first_forbidden(&parse(html, scripting).document))
        })
        .map(|forbidden| forbidden.named().to_owned())
}

/// Visits in document order, an element before its descendants and its children before its template contents.
fn first_forbidden(document: &Handle) -> Option<Forbidden> {
    let mut stack = vec![Rc::clone(document)];
    while let Some(node) = stack.pop() {
        let found = node_forbidden(&node)
            .or_else(|| attribute_forbidden(&node))
            .or_else(|| raw_text_forbidden(&node));
        if found.is_some() {
            return found;
        }
        stack.extend(template_contents(&node));
        stack.extend(node.children.borrow().iter().rev().cloned());
    }
    None
}

fn node_forbidden(node: &Handle) -> Option<Forbidden> {
    let (name, attrs) = match &node.data {
        // Comments render nothing, and the serializer writes their text unescaped for any parser to misread.
        NodeData::Comment { .. } => return Some(Forbidden::Comment),
        NodeData::Element { name, attrs, .. } => (name, attrs.borrow()),
        _ => return None,
    };
    FORBIDDEN_ELEMENTS
        .into_iter()
        .find_map(|(element, forbidden)| is_named(name, element).then_some(forbidden))
        .or_else(|| {
            let has_http_equiv = is_named(name, META)
                && attrs
                    .iter()
                    .any(|attribute| is_named(&attribute.name, HTTP_EQUIV));
            has_http_equiv.then_some(Forbidden::HttpEquivMeta)
        })
        // SVG animation can set a link's target after the attribute is gone.
        .or_else(|| animates_target(name, &attrs).then_some(Forbidden::TargetAnimation))
}

fn animates_target(name: &QualName, attrs: &[Attribute]) -> bool {
    TARGET_ANIMATIONS
        .iter()
        .any(|animation| is_named(name, animation))
        && attrs.iter().any(|attribute| {
            is_named(&attribute.name, ANIMATED_ATTRIBUTE)
                && attribute.value.trim_ascii().eq_ignore_ascii_case(TARGET)
        })
}

fn attribute_forbidden(node: &Handle) -> Option<Forbidden> {
    let NodeData::Element { name, attrs, .. } = &node.data else {
        return None;
    };
    attrs
        .borrow()
        .iter()
        .find_map(|attribute| forbidden_attribute(name, attribute))
}

fn raw_text_forbidden(node: &Handle) -> Option<Forbidden> {
    let NodeData::Element { name, .. } = &node.data else {
        return None;
    };
    let holds = holds_raw_text(name) && holds_markup(&raw_text(node));
    holds.then_some(Forbidden::MarkupInRawText)
}

fn forbidden_attribute(element: &QualName, attribute: &Attribute) -> Option<Forbidden> {
    if is_named(&attribute.name, SRCDOC) {
        return Some(Forbidden::Srcdoc);
    }
    if !LINK_ELEMENTS.iter().any(|link| is_named(element, link)) {
        return None;
    }
    LINK_ATTRIBUTES
        .into_iter()
        .find_map(|(name, forbidden)| is_named(&attribute.name, name).then_some(forbidden))
}

/// Ignores namespace and case, so an SVG or MathML element counts as its HTML namesake does.
fn is_named(name: &QualName, local: &str) -> bool {
    str::eq_ignore_ascii_case(&name.local, local)
}

/// The kept HTML elements whose text the serializer writes unescaped.
fn holds_raw_text(name: &QualName) -> bool {
    name.ns == ns!(html) && RAW_TEXT_ELEMENTS.iter().any(|raw| is_named(name, raw))
}

fn raw_text(node: &Handle) -> String {
    node.children
        .borrow()
        .iter()
        .filter_map(|child| match &child.data {
            NodeData::Text { contents } => Some(contents.borrow().to_string()),
            _ => None,
        })
        .collect()
}

/// A style's text without the `<!--` and `-->` that wrap it, which CSS ignores; any other text whole.
fn raw_text_body<'a>(name: &QualName, text: &'a str) -> Cow<'a, str> {
    is_named(name, STYLE)
        .then(|| uncommented(text))
        .flatten()
        .map_or(Cow::Borrowed(text), Cow::Owned)
}

/// The text with only the markers that wrap it removed, the whitespace around them kept; None when none wrap it.
fn uncommented(text: &str) -> Option<String> {
    let leading_length = text.len() - text.trim_ascii_start().len();
    let (leading, rest) = text.split_at_checked(leading_length)?;
    let body = rest.trim_ascii_end();
    let trailing = rest.get(body.len()..)?;
    let inner = body
        .strip_prefix(COMMENT_OPEN)?
        .strip_suffix(COMMENT_CLOSE)?;
    Some([leading, inner, trailing].concat())
}

/// A `<` that starts a tag, an end tag, a comment or a bogus comment in an HTML tokenizer's data state.
fn holds_markup(text: &str) -> bool {
    text.as_bytes().windows(2).any(|pair| {
        matches!(pair, [b'<', next] if next.is_ascii_alphabetic() || matches!(next, b'/' | b'!' | b'?'))
    })
}

fn template_contents(node: &Handle) -> Option<Handle> {
    match &node.data {
        NodeData::Element {
            template_contents, ..
        } => template_contents.borrow().clone(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use Outcome::{Clean, Fails};

    /// What a page's scriptless copy holds and, in lowercase, lacks, or the finding that fails the job.
    enum Outcome {
        Clean(&'static [&'static str], &'static [&'static str]),
        Fails(&'static str),
    }

    /// A page's name and bytes, and the outcome of its scriptless copy.
    type Strip = (&'static str, &'static [u8], Outcome);

    // An older parser could end raw text inside a comment, which could bring back any of these.
    const COMMENT_ESCAPES: [&str; 5] = ["<script", "<base", "http-equiv", "<link", "<!--"];
    const FINDINGS: [(&str, Option<&str>); 13] = [
        ("<p>clean</p>", None),
        ("<p><script>a()</script>", Some("script element")),
        ("<p><noscript><b>x</b></noscript>", Some("noscript element")),
        ("<head><base href=x></head>", Some("base element")),
        // The walk reaches template contents, which no element's children hold.
        (
            "<template><a ping=x>i</a></template>",
            Some("ping attribute"),
        ),
        (
            "<svg><meta http-equiv=refresh>",
            Some("http-equiv meta element"),
        ),
        (
            "<select><style><script>a()</script></style></select>",
            Some("markup in raw text"),
        ),
        ("<style>@media (width < 600px) {}</style>", None),
        // A copy's style never keeps comment markers, which an older parser could read as a comment.
        ("<style><!-- p{} --></style>", Some("markup in raw text")),
        ("<p>a<!-- c --></p>", Some("comment")),
        (
            "<svg><set attributeName=target to=_top></set></svg>",
            Some("target animation element"),
        ),
        // An HTML-namespace element keeps the attribute name in lowercase.
        (
            "<set attributename=target>",
            Some("target animation element"),
        ),
        ("<p>a\u{1b}$B</p>", Some("U+001B escape character")),
    ];
    // Older parsers read a select's raw text as markup, which could bring back any of these.
    const RAW_TEXT_ESCAPES: [&str; 4] = ["<script", "<meta http-equiv", "<base", "<link"];
    const STRIPS: [Strip; 63] = [
        (
            "scripts and links",
            b"<head><link rel=stylesheet href=x><base href=//e><script>a()</script></head><p>t",
            Clean(&["<p>t</p>"], &["<script", "<link", "<base"]),
        ),
        (
            "meta refresh",
            b"<meta http-equiv=refresh content=\"0;url=//e\"><meta charset=windows-1252>",
            Clean(&["<meta charset=\"utf-8\">"], &["http-equiv"]),
        ),
        (
            "noscript unwrapped",
            b"<body><noscript><p>kept</p><img src=x></noscript>",
            Clean(&["<p>kept</p>", "<img src=\"x\">"], &["<noscript"]),
        ),
        (
            "srcdoc, target, ping",
            b"<iframe srcdoc=\"<script>a()</script>\"></iframe><a href=y target=_top ping=//e>l</a><map><area target=_blank ping=//e></map>",
            Clean(&["<a href=\"y\">l</a>"], &["srcdoc", "target=", "ping="]),
        ),
        (
            "template contents kept and cleaned",
            b"<template><b>kept</b><script>a()</script><template><a target=x>i</a></template></template>",
            Clean(
                &["<template><b>kept</b><template><a>i</a></template></template>"],
                &["<script", "target="],
            ),
        ),
        (
            "windows-1252 without a label",
            b"<p>caf\xe9</p>",
            Clean(&["caf\u{e9}"], &[]),
        ),
        (
            "x-user-defined label read as windows-1252",
            b"<meta charset=x-user-defined><p>caf\xe9</p>",
            Clean(&["caf\u{e9}"], &[]),
        ),
        (
            "UTF-16 label read as UTF-8",
            b"<meta charset=utf-16le><p>hi</p>",
            Clean(&["<p>hi</p>"], &[]),
        ),
        (
            "UTF-8 BOM wins over a meta label",
            b"\xef\xbb\xbf<meta charset=windows-1252><p>\xc3\xa9</p>",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        (
            "svg script",
            b"<svg><script>a()</script></svg>",
            Clean(&["<svg></svg>"], &["<script"]),
        ),
        (
            "windows-1251 label",
            b"<meta charset=windows-1251><p>\xe9",
            Clean(&["\u{439}"], &[]),
        ),
        (
            "meta charset with spaces around its equals sign",
            b"<meta charset = \"windows-1251\"><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "unquoted meta charset with an uppercase name",
            b"<meta CHARSET=windows-1251><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "content charset with spaces around its equals sign",
            b"<meta http-equiv=\"content-type\" content=\"text/html; charset = windows-1251\"><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "meta charset in a comment",
            b"<!-- <meta charset=windows-1251> --><p>\xe9",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        (
            "meta charset after an empty comment",
            b"<!--><meta charset=windows-1251><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "meta charset in a comment holding a tag end",
            b"<!-- a > b <meta charset=windows-1251> --><p>\xe9",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        // Only a meta element declares an encoding, and another tag's attribute values hold no markup.
        (
            "charsets in another tag",
            b"<a charset=koi8-r title=\"<meta charset=windows-1251>\"><p>\xe9",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        (
            "content charset without a content-type pragma",
            b"<meta content=\"text/html; charset=windows-1251\"><p>\xe9",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        (
            "uppercase meta with a slash and a single-quoted charset",
            b"<META/charset='windows-1251'><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        // A charset attribute outranks an earlier content charset, and a repeated name keeps its first value.
        (
            "content charset, then two charsets",
            b"<meta http-equiv=content-type content=\"text/html; charset=koi8-r\" charset=windows-1251 \
              charset=koi8-r><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "charset, then a content charset",
            b"<meta charset=windows-1251 http-equiv=content-type content=\"text/html; charset=koi8-r\"><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "unknown charset, then a known one",
            b"<meta charset=bogus><meta charset=windows-1251><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "quoted content charset after a bare charset word",
            b"<meta http-equiv=content-type content=\"text/html; charset charset='windows-1251'\"><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        // An unclosed quote names nothing, and a semicolon ends a bare label.
        (
            "content charsets with an unclosed quote, then a semicolon",
            b"<meta http-equiv=content-type content='text/html; charset=\"koi8-r'>\
              <meta http-equiv=content-type content=\"text/html; charset=windows-1251;\"><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "metas inside `<?`, `<!` and `</` markup",
            b"<?x <meta charset=koi8-r>><!x <meta charset=koi8-r>></ <meta charset=koi8-r>>\
              <meta charset=windows-1251><p>\xe9",
            Clean(&["<p>\u{439}</p>"], &[]),
        ),
        (
            "valid UTF-8 without a label",
            b"<p>\xc3\xa9",
            Clean(&["<p>\u{e9}</p>"], &[]),
        ),
        (
            "UTF-16BE label read as UTF-8",
            b"<meta charset=utf-16be><p>hi</p>",
            Clean(&["<p>hi</p>"], &[]),
        ),
        (
            "script text in a select's style",
            b"<select><style><script>a()</script></style></select>",
            Clean(&["<style></style>"], &RAW_TEXT_ESCAPES),
        ),
        (
            "head markup in a select's style",
            b"<select><style><input><meta http-equiv=refresh content=\"0;url=//e\"><base href=//e>\
              <link rel=stylesheet href=//e></style></select>",
            Clean(&["<style></style>"], &RAW_TEXT_ESCAPES),
        ),
        (
            "style after an unclosed select",
            b"<div><select></div><style><script>a()</script></style>",
            Clean(&["<style></style>"], &RAW_TEXT_ESCAPES),
        ),
        (
            "commented style",
            b"<style><!-- p{color:red} --></style>",
            Clean(&["p{color:red}"], &["<!--", "-->"]),
        ),
        (
            "CSS range query",
            b"<style>@media (width < 600px) { p { color: red } }</style>",
            Clean(&["<style>@media (width < 600px) { p { color: red } }</style>"], &[]),
        ),
        (
            "whitespace around style comment markers",
            b"<style>  <!-- p{} -->  </style>",
            Clean(&["<style>   p{}   </style>"], &[]),
        ),
        (
            "svg xmp comment in a select",
            b"<select><svg><input><xmp><!--</xmp><script>a()</script>--></xmp></svg></select>",
            Clean(&["<xmp></xmp>"], &COMMENT_ESCAPES),
        ),
        (
            "svg style comment in a select",
            b"<select><svg><select></select><style><!--</style><base href=//e>\
              <meta http-equiv=refresh content=0;url=//e>--></style></svg></select>",
            Clean(&["<style></style>"], &COMMENT_ESCAPES),
        ),
        (
            "svg noembed comment in a select",
            b"<select><svg><keygen><noembed><!--</noembed><link rel=stylesheet href=//e>--></noembed></svg></select>",
            Clean(&["<noembed></noembed>"], &COMMENT_ESCAPES),
        ),
        (
            "uppercase tags in a select's style",
            b"<select><style><INPUT><BASE HREF=//e></style></select>",
            Clean(&["<style></style>"], &["<input", "<base"]),
        ),
        (
            "end tag opener in raw text",
            b"<style>p{} </ x</style>",
            Clean(&["<style></style>"], &["</ x"]),
        ),
        (
            "declaration opener in raw text",
            b"<style>p{} <!x</style>",
            Clean(&["<style></style>"], &["<!x"]),
        ),
        (
            "processing instruction opener in raw text",
            b"<style>p{} <?x</style>",
            Clean(&["<style></style>"], &["<?x"]),
        ),
        (
            "iframe raw text",
            b"<iframe><p>f</p></iframe>",
            Clean(&["<iframe></iframe>"], &["<p>f"]),
        ),
        (
            "xmp raw text",
            b"<xmp><b>x</b></xmp>",
            Clean(&["<xmp></xmp>"], &["<b>x"]),
        ),
        (
            "noembed raw text",
            b"<noembed><i>n</i></noembed>",
            Clean(&["<noembed></noembed>"], &["<i>n"]),
        ),
        (
            "noframes raw text",
            b"<noframes><p>n</p></noframes>",
            Clean(&["<noframes></noframes>"], &["<p>n"]),
        ),
        (
            "plaintext fails the job",
            b"<plaintext><b>x</b>",
            Fails("markup in raw text"),
        ),
        (
            "set animating a link's target",
            b"<svg><a href=//e><set attributeName=target to=_top></set>x</a></svg>",
            Clean(&["<a href=\"//e\">x</a>"], &["<set", "target"]),
        ),
        (
            "animate targeting a link from outside it",
            b"<svg><animate href=\"#l\" attributeName=\"target\" values=\"_top\"></animate><a id=l href=//e>x</a></svg>",
            Clean(&["<a id=\"l\" href=\"//e\">x</a>"], &["<animate", "target"]),
        ),
        (
            "target animation in other spacing and case",
            b"<svg><a href=//e><set attributeName=\" TARGET \" to=_top></set>x</a></svg>",
            Clean(&["<a href=\"//e\">x</a>"], &["<set", "target"]),
        ),
        (
            "opacity animation",
            b"<svg><animate attributeName=\"opacity\" values=\"0;1\" dur=\"1s\"></animate></svg>",
            Clean(
                &["<animate attributeName=\"opacity\" values=\"0;1\" dur=\"1s\"></animate>"],
                &[],
            ),
        ),
        (
            "pre newline after a dropped comment",
            b"<pre><!--c-->\nline</pre>",
            Clean(&["<pre>\n\nline</pre>"], &[]),
        ),
        (
            "pre with two leading newlines",
            b"<pre>\n\nx</pre>",
            Clean(&["<pre>\n\nx</pre>"], &[]),
        ),
        (
            "pre without a leading newline",
            b"<pre>x\ny</pre>",
            Clean(&["<pre>x\ny</pre>"], &[]),
        ),
        (
            "quirks doctype dropped",
            b"<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\"><p>t",
            Clean(&["<p>t</p>"], &["<!doctype"]),
        ),
        (
            "standards doctype kept",
            b"<!DOCTYPE html><p>t",
            Clean(&["<!DOCTYPE html>", "<p>t</p>"], &[]),
        ),
        (
            "no doctype",
            b"<p>t",
            Clean(&["<p>t</p>"], &["<!doctype"]),
        ),
        (
            "escape characters in attribute values",
            b"<a title=\"&#x1b;$B\" data-x=\"&#x1b;(B><script>a()</script>\">x</a>",
            Clean(
                &["<a title=\"$B\" data-x=\"(B&gt;&lt;script&gt;a()&lt;/script&gt;\">x</a>"],
                &["\u{1b}"],
            ),
        ),
        // A character reference stays literal in raw text, and `<&` opens no tag.
        (
            "escape character reference in a style",
            b"<style><&#x1b;script></style>",
            Clean(&["<style><&#x1b;script></style>"], &["\u{1b}"]),
        ),
        (
            "escape character in a style",
            b"<style><\x1bscript></style>",
            Clean(&["<style></style>"], &["\u{1b}", "<script"]),
        ),
        // Read as ISO-2022-JP, the escapes would swallow the title's closing quote and make `target` an attribute.
        (
            "escape characters around a link's closing quote",
            b"<a href=//e title=\"&#x1b;$B\">&#27;(B\" target=_top x=\"</a><b title=\"\">y</b>",
            Clean(
                &["<a href=\"//e\" title=\"$B\">(B\" target=_top x=\"</a><b title=\"\">y</b>"],
                &["\u{1b}"],
            ),
        ),
        (
            "escape characters in template contents",
            b"<template><svg><text x=\"&#x1b;$B\">&#x1b;(B</text></svg></template>",
            Clean(&["<template><svg><text x=\"$B\">(B</text></svg></template>"], &["\u{1b}"]),
        ),
        (
            "escape characters in noscript text",
            b"<p><noscript>&#x1b;$B</noscript></p>",
            Clean(&["<p>$B</p>"], &["\u{1b}", "<noscript"]),
        ),
        (
            "escape character in a tag name",
            b"<p\x1b>x</p>",
            Fails("U+001B escape character"),
        ),
    ];

    #[test]
    fn scriptless_html_strips_active_content() {
        for (name, input, outcome) in STRIPS {
            let result = scriptless_html(input);
            let (holds, lacks) = match outcome {
                Clean(holds, lacks) => (holds, lacks),
                Fails(finding) => {
                    let error = result
                        .expect_err("a copy that still parses with forbidden markup fails the job");
                    assert!(
                        error.to_string().ends_with(finding),
                        "{name}: fails with {finding}"
                    );
                    continue;
                }
            };
            let copy = String::from_utf8(
                result.expect("a page cleaned of everything forbidden gets a copy"),
            )
            .expect("the serializer writes UTF-8");
            for needle in holds {
                assert!(copy.contains(needle), "{name}: keeps {needle}");
            }
            for needle in lacks {
                assert!(
                    !copy.to_ascii_lowercase().contains(needle),
                    "{name}: drops {needle}"
                );
            }
            assert_eq!(
                is_quirks(&copy),
                is_quirks(&decode(input)),
                "{name}: the copy is in quirks mode exactly when the page is"
            );
        }
    }

    fn is_quirks(html: &str) -> bool {
        parse(html, false).quirks_mode.get() == QuirksMode::Quirks
    }

    #[test]
    fn reparse_finding_names_forbidden_markup() {
        for (html, expected) in FINDINGS {
            assert_eq!(reparse_finding(html).as_deref(), expected, "{html}");
        }
    }
}
