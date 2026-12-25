use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::{fmt, ptr};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_syntax::ast::{Expression, InlineExpression, Pattern, PatternElement};
use serde_json::{Map, Value as JsonValue};
use typed_builder::TypedBuilder;
use unic_langid::LanguageIdentifier;

use crate::{Locale, Marks, Message, Value, message, messages, pattern_names};

/// One Fluent file a crate ships: its locale, its name and its text.
#[derive(Clone, Copy, Debug)]
pub struct File {
    pub(crate) locale: &'static str,
    pub(crate) name: &'static str,
    pub(crate) source: &'static str,
}

/// A crate's messages, in every locale it ships.
pub struct Catalog {
    pub(crate) files: &'static [File],
    bundles: OnceLock<BTreeMap<&'static str, Bundle>>,
}

/// A Host's catalogs and the locales it offers.
#[derive(Clone, Copy, Debug, TypedBuilder)]
pub struct HostCatalogs {
    pub locales: &'static [&'static str],
    pub catalogs: &'static [&'static Catalog],
}

/// The catalogs of the crates a server runs, and the locales it offers.
#[derive(Clone, Debug)]
pub struct Catalogs {
    pub(crate) catalogs: Vec<&'static Catalog>,
    pub(crate) offered: Vec<Locale>,
    pub(crate) default: Option<Locale>,
}

impl File {
    pub const fn new(locale: &'static str, name: &'static str, source: &'static str) -> Self {
        Self {
            locale,
            name,
            source,
        }
    }
}

impl Catalog {
    pub const fn new(files: &'static [File]) -> Self {
        Self {
            files,
            bundles: OnceLock::new(),
        }
    }

    #[doc(hidden)]
    pub fn __message(&'static self, id: &'static str) -> Message {
        Message::catalog(self, id)
    }

    /// The words of `id` in `locale`, else in English.
    pub(crate) fn format(
        &self,
        id: &str,
        locale: Locale,
        values: &[(Cow<'static, str>, Value)],
        marks: Marks,
    ) -> Option<String> {
        self.format_in(id, locale, values, marks)
            .or_else(|| self.format_in(id, Locale::ENGLISH, values, marks))
    }

    fn format_in(
        &self,
        id: &str,
        locale: Locale,
        values: &[(Cow<'static, str>, Value)],
        marks: Marks,
    ) -> Option<String> {
        let bundle = self.bundle(locale)?;
        let pattern = bundle.get_message(id)?.value()?;
        let mut args = FluentArgs::new();
        for (name, value) in values {
            // A `select` picks its variant by the value, which marks would hide.
            let marks = if selects(pattern, name) {
                marks.unisolated()
            } else {
                marks
            };
            let value: FluentValue = match value {
                Value::Count(count) => (*count).into(),
                value => value.worded(locale, marks)?.into(),
            };
            args.set(name.as_ref(), value);
        }
        let mut errors = Vec::new();
        let words = bundle.format_pattern(pattern, Some(&args), &mut errors);
        errors.is_empty().then(|| words.into_owned())
    }

    /// The `attribute` of `id` in `locale` alone.
    fn attribute(&self, id: &str, attribute: &str, locale: Locale) -> Option<String> {
        let bundle = self.bundle(locale)?;
        let pattern = bundle.get_message(id)?.get_attribute(attribute)?.value();
        let mut errors = Vec::new();
        let words = bundle.format_pattern(pattern, None, &mut errors);
        errors.is_empty().then(|| words.into_owned())
    }

    /// The value names the English message `id` uses in any branch, or `None` without a value.
    fn english_names(&self, id: &str) -> Option<BTreeSet<&str>> {
        let pattern = self.bundle(Locale::ENGLISH)?.get_message(id)?.value()?;
        let mut names = BTreeSet::new();
        pattern_names(pattern, &mut names);
        Some(names)
    }

    fn bundle(&self, locale: Locale) -> Option<&Bundle> {
        self.bundles
            .get_or_init(|| bundles(self.files))
            .get(locale.as_str())
    }
}

impl fmt::Debug for Catalog {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Catalog").finish_non_exhaustive()
    }
}

/// A catalog is a static, so it equals itself alone.
impl PartialEq for Catalog {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self, other)
    }
}

impl Eq for Catalog {}

impl Catalogs {
    /// These catalogs and this crate's formats, offering the locales `locales.json` lists.
    pub fn new(catalogs: &[&'static Catalog]) -> Self {
        let mut offered = Locale::listed();
        if cfg!(feature = "fixture-locale") {
            offered.push(Locale::FIXTURE);
        }
        Self {
            catalogs: [&[&messages::MESSAGES], catalogs].concat(),
            offered,
            default: None,
        }
    }

    /// Adds a Host's catalogs, and offers only the locales both lists hold.
    pub fn with_host(mut self, host: HostCatalogs) -> Self {
        self.offered
            .retain(|locale| *locale == Locale::FIXTURE || host.locales.contains(&locale.as_str()));
        self.catalogs.extend_from_slice(host.catalogs);
        self
    }

    pub fn offered(&self) -> &[Locale] {
        &self.offered
    }

    /// The offered locale that serves these `Accept-Language` values, read to their first
    /// `entries` entries.
    pub fn negotiate<'a>(
        &self,
        accept_language: impl Iterator<Item = &'a str>,
        entries: usize,
    ) -> Option<Locale> {
        crate::negotiate(&self.offered, accept_language, entries)
    }

    /// The `.title` of the message `id` in `locale` alone, from whichever catalog defines it.
    pub fn title(&self, id: &str, locale: &Locale) -> Option<String> {
        self.catalogs
            .iter()
            .find_map(|catalog| catalog.attribute(id, "title", *locale))
    }

    /// The values to store beside `code` so that `stored` words `message` again, or `None`
    /// unless `message` is `code`'s own, from the catalog `stored` reads, with exactly the text
    /// and counts its English names.
    pub fn storable_values(&self, code: &str, message: &Message) -> Option<Map<String, JsonValue>> {
        let id = message_id(code);
        let (catalog, names) = self.defining(&id)?;
        if message.id() != Some(&id) || message.defined_in() != Some(catalog) {
            return None;
        }
        let values = message.values()?;
        let all_named = values.keys().all(|name| names.contains(name.as_str()));
        (all_named && values.len() == names.len()).then_some(values)
    }

    /// The message stored as `code` and `values`, or `stored-unknown` when it can't be read.
    pub fn stored(&self, code: &str, values: &Map<String, JsonValue>) -> Message {
        let id = message_id(code);
        if let Some((catalog, names)) = self.defining(&id)
            && let Some(parsed) = stored_values(values, &names)
        {
            return Message::stored(catalog, id, parsed);
        }
        tracing::warn!(code, "stored message cannot be read from catalogs");
        stored_unknown(code)
    }

    /// The first catalog that words `id` in English, and the value names those words use.
    fn defining(&self, id: &str) -> Option<(&'static Catalog, BTreeSet<&'static str>)> {
        self.catalogs.iter().find_map(|&catalog| {
            let names = catalog.english_names(id)?;
            Some((catalog, names))
        })
    }
}

/// The fallback message for a stored code that can't be read from a catalog.
pub fn stored_unknown(code: &str) -> Message {
    message!(
        messages,
        "stored-unknown",
        code = Value::Text(code.to_owned())
    )
}

/// The message ID for a problem or reason code, with `.` and `_` as `-`.
pub fn message_id(code: &str) -> String {
    code.replace(['.', '_'], "-")
}

fn stored_values(
    values: &Map<String, JsonValue>,
    names: &BTreeSet<&str>,
) -> Option<Vec<(Cow<'static, str>, Value)>> {
    let mut parsed = Vec::with_capacity(names.len());
    for (name, value) in values {
        let value = match value {
            JsonValue::String(text) => Value::Text(text.clone()),
            JsonValue::Number(number) => Value::Count(number.as_i64()?),
            _ => return None,
        };
        if names.contains(name.as_str()) {
            parsed.push((Cow::Owned(name.clone()), value));
        }
    }
    if names
        .iter()
        .all(|name| parsed.iter().any(|(present, _)| present == name))
    {
        Some(parsed)
    } else {
        None
    }
}

type Bundle = FluentBundle<FluentResource>;

fn bundles(files: &'static [File]) -> BTreeMap<&'static str, Bundle> {
    let mut bundles = BTreeMap::new();
    for file in files {
        // `conflicts` reports what doesn't parse or is defined twice; the rest still words.
        let resource = FluentResource::try_new(file.source.to_owned())
            .unwrap_or_else(|(resource, _)| resource);
        bundles
            .entry(file.locale)
            .or_insert_with(|| empty_bundle(file.locale))
            .add_resource_overriding(resource);
    }
    bundles
}

fn selects(pattern: &Pattern<&str>, name: &str) -> bool {
    pattern.elements.iter().any(|element| match element {
        PatternElement::Placeable { expression } => expression_selects(expression, name),
        PatternElement::TextElement { .. } => false,
    })
}

fn expression_selects(expression: &Expression<&str>, name: &str) -> bool {
    match expression {
        Expression::Inline(InlineExpression::Placeable { expression }) => {
            expression_selects(expression, name)
        }
        Expression::Inline(_) => false,
        Expression::Select { selector, variants } => {
            matches!(selector, InlineExpression::VariableReference { id } if id.name == name)
                || variants.iter().any(|variant| selects(&variant.value, name))
        }
    }
}

fn empty_bundle(locale: &str) -> Bundle {
    let language: LanguageIdentifier = locale.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // Isolation marks would change the English bytes; the web and mail isolate with markup.
    bundle.set_use_isolating(false);
    bundle
}
