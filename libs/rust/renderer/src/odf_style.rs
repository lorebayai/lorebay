use std::collections::HashMap;
use std::ops::RangeInclusive;

use typed_builder::TypedBuilder;

use crate::HiddenKind;

pub(crate) const SCRIPTS: [Script; 3] = [Script::Asian, Script::Complex, Script::Western];
pub(crate) const WHITE: Rgb = Rgb([0xff; 3]);

/// What a style or a page paints beneath text: nothing, one color, or a gradient, hatch or bitmap of no one color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Area {
    Clear,
    Color(Rgb),
    Unknown,
}

/// The style families whose properties decide how text looks, what lies beneath it or whether its slide or sheet is
/// hidden.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Family {
    DrawingPage,
    Graphic,
    Paragraph,
    Presentation,
    Table,
    TableCell,
    Text,
}

/// Whether a properties element sets text properties, or the area of a paragraph, cell, shape or page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PropertiesOf {
    Area,
    Text,
}

/// The class of script whose font size a character takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Script {
    Asian,
    Complex,
    Western,
}

/// How a run of text is drawn: its color (None for automatic) and opacity, its size in points for each class of
/// script, the scale its position sets, and whether its style hides it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Look {
    pub(crate) color: Option<Rgb>,
    /// From 0 for transparent to 1 for opaque; None when the color sets none.
    pub(crate) opacity: Option<f32>,
    pub(crate) size_pt: Option<f32>,
    pub(crate) asian_size_pt: Option<f32>,
    pub(crate) complex_size_pt: Option<f32>,
    /// What a superscript or subscript scales each size by, 1 for none.
    pub(crate) scale: f32,
    pub(crate) hidden: bool,
}

/// A master page's page layout and drawing-page style, by name.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MasterPage {
    pub(crate) layout: Option<String>,
    pub(crate) drawing_page: Option<String>,
}

/// What lies beneath a page's text where nothing on it is filled (None when no one color does), its size in points,
/// and whether its slide's own style leaves it out of the show.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Page {
    pub(crate) ground: Option<Rgb>,
    pub(crate) size: Option<(f64, f64)>,
    pub(crate) hidden: bool,
}

/// A page layout's size in points and its background.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PageLayout {
    width: Option<f64>,
    height: Option<f64>,
    area: AreaProps,
}

/// One style's own properties, each None where the style leaves it to its parent.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Props {
    text: TextProps,
    area: AreaProps,
}

/// A color's red, green and blue channels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Rgb(pub(crate) [u8; 3]);

/// The styles, default styles, page layouts and master pages of a flat ODF file, resolving style chains.
#[derive(Clone, Debug, Default)]
pub(crate) struct Styles {
    styles: HashMap<Family, HashMap<String, Style>>,
    defaults: HashMap<Family, Props>,
    layouts: HashMap<String, PageLayout>,
    masters: HashMap<String, MasterPage>,
    first_master: Option<String>,
    chains: HashMap<Family, HashMap<String, Props>>,
}

impl Area {
    /// What lies beneath text drawn on this area over `under`: None where a gradient, hatch or bitmap gives no color.
    pub(crate) fn over(self, under: Option<Rgb>) -> Option<Rgb> {
        match self {
            Self::Clear => under,
            Self::Color(color) => Some(color),
            Self::Unknown => None,
        }
    }

    fn or(self, below: Self) -> Self {
        if self == Self::Clear { below } else { self }
    }
}

impl Look {
    /// The size, in points, text of `script` is drawn at.
    fn size(&self, script: Script) -> Option<f32> {
        let size = match script {
            Script::Asian => self.asian_size_pt,
            Script::Complex => self.complex_size_pt,
            Script::Western => self.size_pt,
        };
        size.map(|size| size * self.scale)
    }

    /// The color the text shows in over `background`, its opacity blending it in; None for the automatic color,
    /// which contrasts with any background.
    fn shown_color(&self, background: Rgb) -> Option<Rgb> {
        let (color, opacity) = match (self.color, self.opacity) {
            (Some(color), opacity) => (color, opacity.unwrap_or(1.0)),
            // LibreOffice writes the automatic color with 0% opacity; any other opacity draws it white.
            (None, Some(opacity)) if opacity > 0.0 => (WHITE, opacity),
            (None, _) => return None,
        };
        Some(background.under(color, opacity))
    }
}

impl PageLayout {
    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match key {
            PAGE_HEIGHT => self.height = points(value),
            PAGE_WIDTH => self.width = points(value),
            _ => self.area.set(key, value),
        }
    }
}

impl Props {
    /// Sets the property `key` names, when it is one that decides a look or an area and `value` parses.
    pub(crate) fn set(&mut self, of: PropertiesOf, key: &str, value: &str) {
        match of {
            PropertiesOf::Area => self.area.set(key, value),
            PropertiesOf::Text => self.text.set(key, value),
        }
    }

    /// These properties with `layer`'s on top, a percentage size taken of the size beneath it.
    pub(crate) fn merged(&self, layer: &Self) -> Self {
        Self {
            text: self.text.merged(&layer.text),
            area: self.area.merged(&layer.area),
        }
    }

    pub(crate) fn look(&self) -> Look {
        let text = &self.text;
        Look {
            color: match text.color {
                Some(Paint::Color(color)) => Some(color),
                Some(Paint::Automatic) | None => None,
            },
            opacity: text.opacity,
            size_pt: absolute(text.size),
            asian_size_pt: absolute(text.asian_size),
            complex_size_pt: absolute(text.complex_size),
            scale: text.scale.unwrap_or(1.0),
            hidden: text.hidden == Some(true),
        }
    }

    /// The background the text properties paint behind the text itself.
    pub(crate) fn highlight(&self) -> Area {
        self.text.highlight.unwrap_or(Area::Clear)
    }

    /// The area a paragraph, cell, shape or page style fills.
    pub(crate) fn area(&self) -> Area {
        self.area.resolved()
    }

    /// Whether a drawing-page style leaves its slide out of the show, or a table style hides its sheet.
    pub(crate) fn hides_place(&self) -> bool {
        self.area.hidden == Some(true)
    }
}

impl Rgb {
    pub(crate) fn near(self, other: Self) -> bool {
        self.0
            .iter()
            .zip(other.0)
            .all(|(&channel, other)| channel.abs_diff(other) <= COLOR_TOLERANCE)
    }

    /// `color` drawn at `opacity` over this color: this plus (`color` less this) times the opacity, per channel.
    pub(crate) fn under(self, color: Self, opacity: f32) -> Self {
        let opacity = opacity.clamp(0.0, 1.0);
        let mut blended = self.0;
        for (channel, top) in blended.iter_mut().zip(color.0) {
            let below = f32::from(*channel);
            *channel = (below + (f32::from(top) - below) * opacity).round() as u8;
        }
        Self(blended)
    }
}

impl Styles {
    pub(crate) fn add_default(&mut self, family: Family, props: Props) {
        self.defaults.insert(family, props);
    }

    pub(crate) fn add_layout(&mut self, name: String, layout: PageLayout) {
        self.layouts.insert(name, layout);
    }

    pub(crate) fn add_master(&mut self, name: String, master: MasterPage) {
        self.first_master.get_or_insert_with(|| name.clone());
        self.masters.insert(name, master);
    }

    pub(crate) fn add_style(
        &mut self,
        family: Family,
        name: String,
        parent: Option<String>,
        props: Props,
    ) {
        self.styles
            .entry(family)
            .or_default()
            .insert(name, Style { parent, props });
    }

    /// The family's default style with the named style's chain on top.
    pub(crate) fn with_default(&mut self, family: Family, name: Option<&str>) -> Props {
        let base = self.defaults.get(&family).cloned().unwrap_or_default();
        base.merged(&self.chain(family, name))
    }

    /// The named style's own chain, root first, without the family's default style.
    pub(crate) fn chain(&mut self, family: Family, name: Option<&str>) -> Props {
        let Some(name) = name.filter(|name| self.style(family, name).is_some()) else {
            return Props::default();
        };
        if let Some(props) = self.chains.get(&family).and_then(|chains| chains.get(name)) {
            return props.clone();
        }
        let props = self.walk(family, name);
        self.chains
            .entry(family)
            .or_default()
            .insert(name.to_owned(), props.clone());
        props
    }

    /// The page a slide or a document's text lies on: `master`, or the first master page, with the slide's own
    /// drawing-page style, which alone can hide the slide.
    pub(crate) fn page(&mut self, master: Option<&str>, drawing_page: Option<&str>) -> Page {
        let master = master
            .and_then(|name| self.masters.get(name))
            .or_else(|| self.masters.get(self.first_master.as_deref()?))
            .cloned()
            .unwrap_or_default();
        let layout = master
            .layout
            .as_deref()
            .and_then(|name| self.layouts.get(name))
            .cloned()
            .unwrap_or_default();
        let own = self.with_default(Family::DrawingPage, drawing_page);
        let master_fill = self
            .with_default(Family::DrawingPage, master.drawing_page.as_deref())
            .area();
        Page {
            ground: own
                .area()
                .or(master_fill)
                .or(layout.area.resolved())
                .over(Some(WHITE)),
            size: layout.width.zip(layout.height),
            hidden: own.hides_place(),
        }
    }

    fn style(&self, family: Family, name: &str) -> Option<&Style> {
        self.styles.get(&family)?.get(name)
    }

    fn walk(&self, family: Family, name: &str) -> Props {
        let mut chain = Vec::new();
        let mut visited: Vec<&str> = Vec::new();
        let mut next = Some(name);
        while let Some(current) = next
            && chain.len() < MAX_CHAIN
            && !visited.contains(&current)
            && let Some(style) = self.style(family, current)
        {
            visited.push(current);
            chain.push(&style.props);
            next = style.parent.as_deref();
        }
        chain
            .iter()
            .rev()
            .fold(Props::default(), |merged, layer| merged.merged(layer))
    }
}

pub(crate) fn family(value: &str) -> Option<Family> {
    FAMILIES
        .iter()
        .find(|(name, _)| *name == value)
        .map(|&(_, family)| family)
}

/// Why a person reading the file would not see text of `script` drawn with `look` on `background`, None where no one
/// color lies beneath it, if they would not.
pub(crate) fn hidden_kind(
    look: &Look,
    script: Script,
    background: Option<Rgb>,
    off_page: bool,
) -> Option<HiddenKind> {
    if look.hidden {
        Some(HiddenKind::HiddenStyle)
    } else if off_page {
        Some(HiddenKind::OffPage)
    } else if look
        .size(script)
        .is_some_and(|size| size < MIN_VISIBLE_POINTS)
    {
        Some(HiddenKind::TinyFont)
    } else if background.is_some_and(|background| {
        look.shown_color(background)
            .is_some_and(|color| color.near(background))
    }) {
        Some(HiddenKind::BackgroundColor)
    } else {
        None
    }
}

/// A length in points, from a number and its unit: `pt`, `cm`, `mm`, `in` or `px`.
pub(crate) fn points(value: &str) -> Option<f64> {
    let unit_at = value.find(|character: char| character.is_ascii_alphabetic())?;
    let (number, unit) = value.split_at_checked(unit_at)?;
    let factor = UNITS
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|&(_, factor)| factor)?;
    let number: f64 = number.parse().ok()?;
    Some(number * factor).filter(|points| points.is_finite())
}

/// The class of script whose font size `character` takes: Asian for CJK ideographs, kana, Hangul, Bopomofo, CJK
/// symbols and punctuation and fullwidth and halfwidth forms; complex for right-to-left, Indic and Southeast Asian
/// scripts; Western for everything else.
pub(crate) fn script(character: char) -> Script {
    let within =
        |ranges: &[RangeInclusive<char>]| ranges.iter().any(|range| range.contains(&character));
    if within(&ASIAN) {
        Script::Asian
    } else if within(&COMPLEX) {
        Script::Complex
    } else {
        Script::Western
    }
}

const ASIAN: [RangeInclusive<char>; 10] = [
    '\u{1100}'..='\u{11FF}',
    '\u{2E80}'..='\u{4DBF}',
    '\u{4E00}'..='\u{9FFF}',
    '\u{A960}'..='\u{A97F}',
    '\u{AC00}'..='\u{D7FF}',
    '\u{F900}'..='\u{FAFF}',
    '\u{FE30}'..='\u{FE4F}',
    '\u{FF00}'..='\u{FFEF}',
    '\u{1AFF0}'..='\u{1B16F}',
    '\u{20000}'..='\u{3FFFF}',
];
const ASIAN_FONT_SIZE: &str = "style:font-size-asian";
const BACKGROUND_COLOR: &str = "fo:background-color";
const COLOR: &str = "fo:color";
// Channels this close read as one color, so text drawn in it vanishes into its background.
const COLOR_TOLERANCE: u8 = 16;
const COMPLEX: [RangeInclusive<char>; 9] = [
    '\u{0590}'..='\u{109F}',
    '\u{1780}'..='\u{17FF}',
    '\u{19E0}'..='\u{19FF}',
    '\u{1CD0}'..='\u{1CFF}',
    '\u{A8E0}'..='\u{A8FF}',
    '\u{A9E0}'..='\u{A9FF}',
    '\u{AA60}'..='\u{AA7F}',
    '\u{FB1D}'..='\u{FDFF}',
    '\u{FE70}'..='\u{FEFC}',
];
const COMPLEX_FONT_SIZE: &str = "style:font-size-complex";
const DISPLAY: &str = "text:display";
const FAMILIES: [(&str, Family); 7] = [
    ("drawing-page", Family::DrawingPage),
    ("graphic", Family::Graphic),
    ("paragraph", Family::Paragraph),
    ("presentation", Family::Presentation),
    ("table", Family::Table),
    ("table-cell", Family::TableCell),
    ("text", Family::Text),
];
const FILL: &str = "draw:fill";
const FILL_COLOR: &str = "draw:fill-color";
const FONT_SIZE: &str = "fo:font-size";
const HEX_DIGITS: usize = 6;
// The input is untrusted, so a chain of parent styles is followed this far and no further.
const MAX_CHAIN: usize = 64;
// Text below 3 points reads as a line or a dot; a docx's 0.5 pt reads back from LibreOffice as 1 pt.
const MIN_VISIBLE_POINTS: f32 = 3.0;
const OPACITY: &str = "loext:opacity";
const PAGE_HEIGHT: &str = "fo:page-height";
const PAGE_WIDTH: &str = "fo:page-width";
const PERCENT: char = '%';
const POINTS_PER_INCH: f64 = 72.0;
const TABLE_DISPLAY: &str = "table:display";
const TEXT_POSITION: &str = "style:text-position";
const TRANSPARENT: &str = "transparent";
const UNITS: [(&str, f64); 5] = [
    ("cm", POINTS_PER_INCH / 2.54),
    ("in", POINTS_PER_INCH),
    ("mm", POINTS_PER_INCH / 25.4),
    ("pt", 1.0),
    ("px", 0.75),
];
const VISIBILITY: &str = "presentation:visibility";
const WINDOW_FONT_COLOR: &str = "style:use-window-font-color";

/// How a draw fill paints: not at all, in one color, or as a gradient, hatch or bitmap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fill {
    Clear,
    Pattern,
    Solid,
}

/// A text color: the window's automatic color, which contrasts with any background, or a set color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Paint {
    Automatic,
    Color(Rgb),
}

/// A font size in points, or a fraction of the size beneath it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Points(f32),
    Relative(f32),
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AreaProps {
    fill: Option<Fill>,
    fill_color: Option<Rgb>,
    background: Option<Area>,
    /// Whether a drawing-page style leaves its slide out of the show, or a table style hides its sheet.
    hidden: Option<bool>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Style {
    parent: Option<String>,
    props: Props,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TextProps {
    color: Option<Paint>,
    opacity: Option<f32>,
    size: Option<Size>,
    asian_size: Option<Size>,
    complex_size: Option<Size>,
    scale: Option<f32>,
    hidden: Option<bool>,
    highlight: Option<Area>,
}

impl AreaProps {
    fn set(&mut self, key: &str, value: &str) {
        match key {
            BACKGROUND_COLOR => self.background = background(value).or(self.background),
            FILL => self.fill = fill(value).or(self.fill),
            FILL_COLOR => self.fill_color = rgb(value).or(self.fill_color),
            TABLE_DISPLAY => self.hidden = table_display_hides(value).or(self.hidden),
            VISIBILITY => self.hidden = visibility_hides(value).or(self.hidden),
            _ => {}
        }
    }

    /// A fill wins over a background color.
    fn resolved(&self) -> Area {
        match self.fill {
            Some(Fill::Clear) => Area::Clear,
            Some(Fill::Pattern) => Area::Unknown,
            Some(Fill::Solid) => self.fill_color.map_or(Area::Unknown, Area::Color),
            None => self.background.unwrap_or(Area::Clear),
        }
    }

    fn merged(&self, layer: &Self) -> Self {
        Self {
            fill: layer.fill.or(self.fill),
            fill_color: layer.fill_color.or(self.fill_color),
            background: layer.background.or(self.background),
            hidden: layer.hidden.or(self.hidden),
        }
    }
}

impl TextProps {
    fn set(&mut self, key: &str, value: &str) {
        match key {
            ASIAN_FONT_SIZE => self.asian_size = size(value).or(self.asian_size),
            BACKGROUND_COLOR => self.highlight = background(value).or(self.highlight),
            // The automatic color wins over a set color on the same properties, whichever comes first.
            COLOR if self.color != Some(Paint::Automatic) => {
                self.color = rgb(value).map(Paint::Color).or(self.color);
            }
            COMPLEX_FONT_SIZE => self.complex_size = size(value).or(self.complex_size),
            DISPLAY => self.hidden = display_hides(value).or(self.hidden),
            FONT_SIZE => self.size = size(value).or(self.size),
            OPACITY => self.opacity = fraction(value).or(self.opacity),
            TEXT_POSITION => self.scale = position_scale(value).or(self.scale),
            WINDOW_FONT_COLOR if value == "true" => self.color = Some(Paint::Automatic),
            _ => {}
        }
    }

    fn merged(&self, layer: &Self) -> Self {
        // LibreOffice keeps a color and its opacity as one value, so a layer that sets a color sets its opacity too.
        let (color, opacity) = match layer.color {
            Some(color) => (Some(color), layer.opacity),
            None => (self.color, layer.opacity.or(self.opacity)),
        };
        Self {
            color,
            opacity,
            size: scaled(self.size, layer.size),
            asian_size: scaled(self.asian_size, layer.asian_size),
            complex_size: scaled(self.complex_size, layer.complex_size),
            scale: layer.scale.or(self.scale),
            hidden: layer.hidden.or(self.hidden),
            highlight: layer.highlight.or(self.highlight),
        }
    }
}

fn absolute(size: Option<Size>) -> Option<f32> {
    match size {
        Some(Size::Points(points)) => Some(points),
        Some(Size::Relative(_)) | None => None,
    }
}

fn background(value: &str) -> Option<Area> {
    if value == TRANSPARENT {
        Some(Area::Clear)
    } else {
        rgb(value).map(Area::Color)
    }
}

fn display_hides(value: &str) -> Option<bool> {
    match value {
        "none" => Some(true),
        "true" => Some(false),
        _ => None,
    }
}

fn fill(value: &str) -> Option<Fill> {
    match value {
        "bitmap" | "gradient" | "hatch" => Some(Fill::Pattern),
        "none" => Some(Fill::Clear),
        "solid" => Some(Fill::Solid),
        _ => None,
    }
}

/// A percentage as a fraction, `50%` as 0.5.
fn fraction(value: &str) -> Option<f32> {
    let percent: f32 = value.strip_suffix(PERCENT)?.parse().ok()?;
    Some(percent / 100.0).filter(|fraction| fraction.is_finite())
}

/// The scale a `style:text-position` sets: its second value, or 100% when it has none.
fn position_scale(value: &str) -> Option<f32> {
    let mut values = value.split_whitespace();
    values.next()?;
    values.next().map_or(Some(1.0), fraction)
}

/// A `#rrggbb` color.
fn rgb(value: &str) -> Option<Rgb> {
    let hex = value.strip_prefix('#').filter(|hex| {
        hex.len() == HEX_DIGITS && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    })?;
    let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some(Rgb([red, green, blue]))
}

/// `own` over `inherited`, a relative size taken of the inherited size.
fn scaled(inherited: Option<Size>, own: Option<Size>) -> Option<Size> {
    match (inherited, own) {
        (Some(Size::Points(points)), Some(Size::Relative(fraction))) => {
            Some(Size::Points(points * fraction))
        }
        (Some(Size::Relative(outer)), Some(Size::Relative(inner))) => {
            Some(Size::Relative(outer * inner))
        }
        (inherited, own) => own.or(inherited),
    }
}

fn size(value: &str) -> Option<Size> {
    if value.ends_with(PERCENT) {
        fraction(value).map(Size::Relative)
    } else {
        points(value).map(|points| Size::Points(points as f32))
    }
}

fn table_display_hides(value: &str) -> Option<bool> {
    match value {
        "false" => Some(true),
        "true" => Some(false),
        _ => None,
    }
}

fn visibility_hides(value: &str) -> Option<bool> {
    match value {
        "hidden" => Some(true),
        "visible" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rationale, the look, the script of the text, the background, whether off page, and the kind.
    type Case = (
        &'static str,
        Look,
        Script,
        Option<[u8; 3]>,
        bool,
        Option<HiddenKind>,
    );

    /// Rationale, a character, and its script.
    type ScriptCase = (&'static str, char, Script);

    /// A property a properties element sets: what it sets, its attribute and its value.
    type Set = (PropertiesOf, &'static str, &'static str);

    /// Rationale, the style elements read in order, how they resolve, and what they resolve to.
    type StyleCase = (&'static str, &'static [Fed], Resolve, Resolved);

    /// The look's color, opacity and Western size, and the area a style fills or the ground a page gives.
    type Resolved = (Option<Rgb>, Option<f32>, Option<f32>, Area);

    /// A style element as the reader meets one.
    #[derive(Clone, Copy)]
    enum Fed {
        /// A `style:default-style` of the family, with the properties it sets.
        Default(Family, &'static [Set]),
        /// That many text styles setting nothing, named `0` on up, each the child of the style named one higher.
        Ladder(usize),
        /// A `style:page-layout` with its name and the page layout properties it sets.
        Layout(&'static str, &'static [(&'static str, &'static str)]),
        /// A `style:master-page` with its name, page layout and drawing-page style.
        Master(&'static str, &'static str, &'static str),
        /// A `style:style` of the family, with its name, its parent and the properties it sets.
        Style(Family, &'static str, Option<&'static str>, &'static [Set]),
    }

    /// Which of `Styles`' resolutions a case reads, and of what.
    #[derive(Clone, Copy)]
    enum Resolve {
        Chain(Family, &'static str),
        /// A page from its master page and its drawing-page style.
        Page(&'static str, &'static str),
        WithDefault(Family, &'static str),
    }

    const BLACK: [u8; 3] = [0, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 0xff];
    const BLUE_HEX: &str = "#0000ff";
    const BLUE_LAYOUT: Fed = Fed::Layout("layout", &[(BACKGROUND_COLOR, BLUE_HEX)]);
    const CASES: [Case; 29] = [
        (
            "black on white shows",
            PLAIN,
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "white on white hides",
            Look {
                color: Some(Rgb(WHITE)),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "a gray within 16 of white hides",
            Look {
                color: Some(Rgb([0xf2; 3])),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "a gray exactly 16 from white hides",
            Look {
                color: Some(Rgb([0xef; 3])),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "a gray 17 from white shows",
            Look {
                color: Some(Rgb([0xee; 3])),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "a gray 31 from white shows",
            Look {
                color: Some(Rgb([0xe0; 3])),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "yellow differs from white in its blue channel alone",
            Look {
                color: Some(Rgb([0xff, 0xff, 0])),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "white on a dark blue shows",
            Look {
                color: Some(Rgb(WHITE)),
                ..PLAIN
            },
            Script::Western,
            Some([0x12, 0x34, 0x56]),
            false,
            None,
        ),
        (
            "automatic color shows on any background",
            Look {
                color: None,
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "a background of no one color hides no text by color",
            Look {
                color: Some(Rgb(WHITE)),
                ..PLAIN
            },
            Script::Western,
            None,
            false,
            None,
        ),
        (
            "text under 3 points is tiny",
            Look {
                size_pt: Some(2.9),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::TinyFont),
        ),
        (
            "text at 3 points shows",
            Look {
                size_pt: Some(3.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "Asian text takes the Asian size",
            Look {
                asian_size_pt: Some(1.0),
                ..PLAIN
            },
            Script::Asian,
            Some(WHITE),
            false,
            Some(HiddenKind::TinyFont),
        ),
        (
            "Western text ignores a tiny Asian size",
            Look {
                asian_size_pt: Some(1.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "complex text takes the complex size",
            Look {
                complex_size_pt: Some(1.0),
                ..PLAIN
            },
            Script::Complex,
            Some(WHITE),
            false,
            Some(HiddenKind::TinyFont),
        ),
        (
            "Asian text ignores a tiny Western size",
            Look {
                size_pt: Some(1.0),
                ..PLAIN
            },
            Script::Asian,
            Some(WHITE),
            false,
            None,
        ),
        (
            "a superscript scaled to 1% of 12 points is tiny",
            Look {
                scale: 0.01,
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::TinyFont),
        ),
        (
            "a subscript scaled to 58% of 12 points shows",
            Look {
                scale: 0.58,
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "black at 0% opacity vanishes into white",
            Look {
                opacity: Some(0.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "black at 5% opacity blends to within 16 of white",
            Look {
                opacity: Some(0.05),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "black at 10% opacity blends to 25 from white and shows",
            Look {
                opacity: Some(0.1),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "white at 50% opacity on black blends to a mid gray that shows",
            Look {
                color: Some(Rgb(WHITE)),
                opacity: Some(0.5),
                ..PLAIN
            },
            Script::Western,
            Some(BLACK),
            false,
            None,
        ),
        (
            "full opacity changes nothing",
            Look {
                color: Some(Rgb(WHITE)),
                opacity: Some(1.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "the automatic color at the 0% opacity LibreOffice writes with it shows",
            Look {
                color: None,
                opacity: Some(0.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            None,
        ),
        (
            "the automatic color at any other opacity draws white",
            Look {
                color: None,
                opacity: Some(1.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::BackgroundColor),
        ),
        (
            "tiny wins over the background color",
            Look {
                color: Some(Rgb(WHITE)),
                size_pt: Some(2.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            false,
            Some(HiddenKind::TinyFont),
        ),
        (
            "a hidden style wins over tiny and off page",
            Look {
                size_pt: Some(2.0),
                hidden: true,
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            true,
            Some(HiddenKind::HiddenStyle),
        ),
        (
            "text off its page hides",
            PLAIN,
            Script::Western,
            Some(WHITE),
            true,
            Some(HiddenKind::OffPage),
        ),
        (
            "off page wins over tiny",
            Look {
                size_pt: Some(2.0),
                ..PLAIN
            },
            Script::Western,
            Some(WHITE),
            true,
            Some(HiddenKind::OffPage),
        ),
    ];
    const GREEN: [u8; 3] = [0, 0xff, 0];
    const GREEN_HEX: &str = "#00ff00";
    const GREEN_MASTER_FILL: Fed = Fed::Style(
        Family::DrawingPage,
        "master-fill",
        None,
        &[
            (PropertiesOf::Area, FILL, "solid"),
            (PropertiesOf::Area, FILL_COLOR, GREEN_HEX),
        ],
    );
    const MASTER: Fed = Fed::Master("master", "layout", "master-fill");
    /// Opaque black text at 12 points in every script, unscaled and shown.
    const PLAIN: Look = Look {
        color: Some(Rgb(BLACK)),
        opacity: None,
        size_pt: Some(12.0),
        asian_size_pt: Some(12.0),
        complex_size_pt: Some(12.0),
        scale: 1.0,
        hidden: false,
    };
    const SCRIPT_CASES: [ScriptCase; 33] = [
        ("a Latin letter is Western", 'a', Script::Western),
        ("a digit is Western", '7', Script::Western),
        ("a space is Western", ' ', Script::Western),
        ("Greek is Western", '\u{03BB}', Script::Western),
        ("Cyrillic is Western", '\u{0416}', Script::Western),
        ("a CJK ideograph is Asian", '\u{6F22}', Script::Asian),
        (
            "an ideograph of extension A is Asian",
            '\u{3400}',
            Script::Asian,
        ),
        (
            "an ideograph of extension B is Asian",
            '\u{20000}',
            Script::Asian,
        ),
        (
            "a compatibility ideograph is Asian",
            '\u{F900}',
            Script::Asian,
        ),
        (
            "a Yijing hexagram between the ideograph blocks is Western",
            '\u{4DC0}',
            Script::Western,
        ),
        ("hiragana is Asian", '\u{3042}', Script::Asian),
        ("katakana is Asian", '\u{30AB}', Script::Asian),
        ("small kana is Asian", '\u{1B132}', Script::Asian),
        ("a Hangul syllable is Asian", '\u{D55C}', Script::Asian),
        ("Hangul jamo is Asian", '\u{1100}', Script::Asian),
        ("Bopomofo is Asian", '\u{3105}', Script::Asian),
        (
            "an ideographic full stop is Asian",
            '\u{3002}',
            Script::Asian,
        ),
        (
            "a fullwidth Latin letter is Asian",
            '\u{FF29}',
            Script::Asian,
        ),
        ("a halfwidth katakana is Asian", '\u{FF76}', Script::Asian),
        ("Hebrew is complex", '\u{05E2}', Script::Complex),
        ("Arabic is complex", '\u{0639}', Script::Complex),
        ("Syriac is complex", '\u{0710}', Script::Complex),
        ("Thaana is complex", '\u{0780}', Script::Complex),
        ("N'Ko is complex", '\u{07CA}', Script::Complex),
        ("Devanagari is complex", '\u{0915}', Script::Complex),
        ("Malayalam is complex", '\u{0D28}', Script::Complex),
        ("Thai is complex", '\u{0E01}', Script::Complex),
        ("Lao is complex", '\u{0E81}', Script::Complex),
        ("Tibetan is complex", '\u{0F40}', Script::Complex),
        ("Myanmar is complex", '\u{1000}', Script::Complex),
        (
            "Georgian, right after Myanmar, is Western",
            '\u{10A0}',
            Script::Western,
        ),
        ("Khmer is complex", '\u{1780}', Script::Complex),
        (
            "an Arabic presentation form is complex",
            '\u{FEFB}',
            Script::Complex,
        ),
    ];
    const RED: [u8; 3] = [0xff, 0, 0];
    const RED_HEX: &str = "#ff0000";
    const STYLE_CASES: [StyleCase; 12] = [
        (
            "a child overrides its parent's size and inherits its color",
            &[
                Fed::Style(
                    Family::Text,
                    "parent",
                    None,
                    &[
                        (PropertiesOf::Text, COLOR, RED_HEX),
                        (PropertiesOf::Text, FONT_SIZE, "10pt"),
                    ],
                ),
                Fed::Style(
                    Family::Text,
                    "child",
                    Some("parent"),
                    &[(PropertiesOf::Text, FONT_SIZE, "20pt")],
                ),
            ],
            Resolve::Chain(Family::Text, "child"),
            (Some(Rgb(RED)), None, Some(20.0), Area::Clear),
        ),
        (
            "the family's default style gives the size the style leaves unset",
            &[
                Fed::Default(
                    Family::Paragraph,
                    &[(PropertiesOf::Text, FONT_SIZE, "11pt")],
                ),
                Fed::Style(
                    Family::Paragraph,
                    "body",
                    None,
                    &[(PropertiesOf::Text, COLOR, RED_HEX)],
                ),
            ],
            Resolve::WithDefault(Family::Paragraph, "body"),
            (Some(Rgb(RED)), None, Some(11.0), Area::Clear),
        ),
        (
            "a child's percentage size scales its parent's size",
            &[
                Fed::Style(
                    Family::Text,
                    "parent",
                    None,
                    &[(PropertiesOf::Text, FONT_SIZE, "20pt")],
                ),
                Fed::Style(
                    Family::Text,
                    "child",
                    Some("parent"),
                    &[(PropertiesOf::Text, FONT_SIZE, "50%")],
                ),
            ],
            Resolve::Chain(Family::Text, "child"),
            (None, None, Some(10.0), Area::Clear),
        ),
        (
            "a child's color comes without the opacity its parent gave another color",
            &[
                Fed::Style(
                    Family::Text,
                    "parent",
                    None,
                    &[
                        (PropertiesOf::Text, COLOR, "#000000"),
                        (PropertiesOf::Text, OPACITY, "0%"),
                    ],
                ),
                Fed::Style(
                    Family::Text,
                    "child",
                    Some("parent"),
                    &[(PropertiesOf::Text, COLOR, RED_HEX)],
                ),
            ],
            Resolve::Chain(Family::Text, "child"),
            (Some(Rgb(RED)), None, None, Area::Clear),
        ),
        (
            "the window's color wins over a color set after it",
            &[Fed::Style(
                Family::Text,
                "window",
                None,
                &[
                    (PropertiesOf::Text, WINDOW_FONT_COLOR, "true"),
                    (PropertiesOf::Text, COLOR, RED_HEX),
                ],
            )],
            Resolve::Chain(Family::Text, "window"),
            (None, None, None, Area::Clear),
        ),
        (
            "the window's color wins over a color set before it",
            &[Fed::Style(
                Family::Text,
                "window",
                None,
                &[
                    (PropertiesOf::Text, COLOR, RED_HEX),
                    (PropertiesOf::Text, WINDOW_FONT_COLOR, "true"),
                ],
            )],
            Resolve::Chain(Family::Text, "window"),
            (None, None, None, Area::Clear),
        ),
        (
            "a draw fill wins over a background color",
            &[Fed::Style(
                Family::Graphic,
                "shape",
                None,
                &[
                    (PropertiesOf::Area, BACKGROUND_COLOR, RED_HEX),
                    (PropertiesOf::Area, FILL, "solid"),
                    (PropertiesOf::Area, FILL_COLOR, GREEN_HEX),
                ],
            )],
            Resolve::Chain(Family::Graphic, "shape"),
            (None, None, None, Area::Color(Rgb(GREEN))),
        ),
        (
            "a parent cycle takes each style once, so two halvings of 16 points leave 4",
            &[
                Fed::Default(Family::Text, &[(PropertiesOf::Text, FONT_SIZE, "16pt")]),
                Fed::Style(
                    Family::Text,
                    "a",
                    Some("b"),
                    &[(PropertiesOf::Text, FONT_SIZE, "50%")],
                ),
                Fed::Style(
                    Family::Text,
                    "b",
                    Some("a"),
                    &[(PropertiesOf::Text, FONT_SIZE, "50%")],
                ),
            ],
            Resolve::WithDefault(Family::Text, "a"),
            (None, None, Some(4.0), Area::Clear),
        ),
        (
            "a chain takes its first 64 styles, so the 64th's size arrives and the 65th's color does not",
            &[
                Fed::Ladder(63),
                Fed::Style(
                    Family::Text,
                    "63",
                    Some("64"),
                    &[(PropertiesOf::Text, FONT_SIZE, "10pt")],
                ),
                Fed::Style(
                    Family::Text,
                    "64",
                    None,
                    &[(PropertiesOf::Text, COLOR, RED_HEX)],
                ),
            ],
            Resolve::Chain(Family::Text, "0"),
            (None, None, Some(10.0), Area::Clear),
        ),
        (
            "a slide's own drawing-page fill wins over its master page's and its layout's",
            &[
                BLUE_LAYOUT,
                GREEN_MASTER_FILL,
                MASTER,
                Fed::Style(
                    Family::DrawingPage,
                    "own-fill",
                    None,
                    &[
                        (PropertiesOf::Area, FILL, "solid"),
                        (PropertiesOf::Area, FILL_COLOR, RED_HEX),
                    ],
                ),
            ],
            Resolve::Page("master", "own-fill"),
            (None, None, None, Area::Color(Rgb(RED))),
        ),
        (
            "a slide that fills nothing shows its master page's fill",
            &[BLUE_LAYOUT, GREEN_MASTER_FILL, MASTER, UNFILLED],
            Resolve::Page("master", "unfilled"),
            (None, None, None, Area::Color(Rgb(GREEN))),
        ),
        (
            "a page whose drawing-page styles fill nothing shows its layout's background",
            &[
                BLUE_LAYOUT,
                UNFILLED,
                Fed::Master("master", "layout", "unfilled"),
            ],
            Resolve::Page("master", "unfilled"),
            (None, None, None, Area::Color(Rgb(BLUE))),
        ),
    ];
    const UNFILLED: Fed = Fed::Style(Family::DrawingPage, "unfilled", None, &[]);
    const WHITE: [u8; 3] = [0xff; 3];

    #[test]
    fn hidden_kind_picks_highest_priority_kind_that_applies() {
        for (case, look, script, background, off_page, expected) in CASES {
            assert_eq!(
                hidden_kind(&look, script, background.map(Rgb), off_page),
                expected,
                "{case}"
            );
        }
    }

    #[test]
    fn script_sorts_characters_into_asian_complex_and_western() {
        for (case, character, expected) in SCRIPT_CASES {
            assert_eq!(script(character), expected, "{case}");
        }
    }

    #[test]
    fn styles_resolve_chains_defaults_and_page_grounds() {
        for (case, elements, resolve, expected) in STYLE_CASES {
            let mut styles = Styles::default();
            for element in elements {
                feed(&mut styles, element);
            }
            assert_eq!(resolved(&mut styles, resolve), expected, "{case}");
        }
    }

    /// Adds `element` to `styles` as the reader does when the element ends.
    fn feed(styles: &mut Styles, element: &Fed) {
        match *element {
            Fed::Default(family, sets) => styles.add_default(family, props(sets)),
            Fed::Ladder(rungs) => {
                for rung in 0..rungs {
                    let parent = (rung + 1).to_string();
                    styles.add_style(
                        Family::Text,
                        rung.to_string(),
                        Some(parent),
                        Props::default(),
                    );
                }
            }
            Fed::Layout(name, sets) => {
                let mut layout = PageLayout::default();
                for &(key, value) in sets {
                    layout.set(key, value);
                }
                styles.add_layout(name.to_owned(), layout);
            }
            Fed::Master(name, layout, drawing_page) => {
                let master = MasterPage::builder()
                    .layout(layout.to_owned())
                    .drawing_page(drawing_page.to_owned())
                    .build();
                styles.add_master(name.to_owned(), master);
            }
            Fed::Style(family, name, parent, sets) => {
                let parent = parent.map(str::to_owned);
                styles.add_style(family, name.to_owned(), parent, props(sets));
            }
        }
    }

    fn props(sets: &[Set]) -> Props {
        let mut props = Props::default();
        for &(of, key, value) in sets {
            props.set(of, key, value);
        }
        props
    }

    fn resolved(styles: &mut Styles, resolve: Resolve) -> Resolved {
        let props = match resolve {
            Resolve::Chain(family, name) => styles.chain(family, Some(name)),
            Resolve::Page(master, drawing_page) => {
                let ground = styles.page(Some(master), Some(drawing_page)).ground;
                return (None, None, None, ground.map_or(Area::Unknown, Area::Color));
            }
            Resolve::WithDefault(family, name) => styles.with_default(family, Some(name)),
        };
        let look = props.look();
        (look.color, look.opacity, look.size_pt, props.area())
    }
}
