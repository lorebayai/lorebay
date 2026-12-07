use typed_builder::TypedBuilder;

use crate::odf_style::points;

/// A draw shape's placing attributes as written: its box, a line's ends and its transform, each None when absent.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Geometry {
    x: Option<String>,
    y: Option<String>,
    width: Option<String>,
    height: Option<String>,
    x1: Option<String>,
    y1: Option<String>,
    x2: Option<String>,
    y2: Option<String>,
    transform: Option<String>,
}

impl Geometry {
    /// Records the attribute `key` names, when it is one that places the shape.
    pub(crate) fn set(&mut self, key: &str, value: &str) {
        let field = match key {
            HEIGHT => &mut self.height,
            TRANSFORM => &mut self.transform,
            WIDTH => &mut self.width,
            X => &mut self.x,
            X1 => &mut self.x1,
            X2 => &mut self.x2,
            Y => &mut self.y,
            Y1 => &mut self.y1,
            Y2 => &mut self.y2,
            _ => return,
        };
        *field = Some(value.to_owned());
    }
}

/// Whether a shape lies wholly outside a page of `(width, height)` points, a shape touching the page counting as on
/// it; a shape whose geometry does not parse is not off the page.
pub(crate) fn off_page(geometry: &Geometry, (width, height): (f64, f64)) -> bool {
    let Some(corners) = corners(geometry) else {
        return false;
    };
    let ((left, right), (top, bottom)) =
        (span(corners.map(|(x, _)| x)), span(corners.map(|(_, y)| y)));
    [left, right, top, bottom]
        .iter()
        .all(|edge| edge.is_finite())
        && (right < 0.0 || left > width || bottom < 0.0 || top > height)
}

const HEIGHT: &str = "svg:height";
const MATRIX: &str = "matrix";
// LibreOffice reads a length without a unit in hundredths of a millimeter.
const POINTS_PER_HUNDREDTH_MM: f64 = 72.0 / 2540.0;
const ROTATE: &str = "rotate";
const SCALE: &str = "scale";
const SKEW_X: &str = "skewX";
const SKEW_Y: &str = "skewY";
const TRANSFORM: &str = "draw:transform";
const TRANSLATE: &str = "translate";
const WIDTH: &str = "svg:width";
const X: &str = "svg:x";
const X1: &str = "svg:x1";
const X2: &str = "svg:x2";
const Y: &str = "svg:y";
const Y1: &str = "svg:y1";
const Y2: &str = "svg:y2";

/// A point on the page, across then down, in points.
type Point = (f64, f64);

/// An affine map taking `(x, y)` to `(a·x + c·y + e, b·x + d·y + f)`, its six numbers in that order.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Affine([f64; 6]);

impl Affine {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn translation(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    fn apply(self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// This map, then `next`.
    fn then(self, next: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [next_a, next_b, next_c, next_d, next_e, next_f] = next.0;
        Self([
            next_a * a + next_c * b,
            next_b * a + next_d * b,
            next_a * c + next_c * d,
            next_b * c + next_d * d,
            next_a * e + next_c * f + next_e,
            next_b * e + next_d * f + next_f,
        ])
    }
}

/// The shape's four corners on the page, a line's two ends each given twice.
fn corners(geometry: &Geometry) -> Option<[Point; 4]> {
    let (corners, origin) = outline(geometry)?;
    let map = match geometry.transform.as_deref() {
        Some(value) => transform(value)?,
        None => Affine::IDENTITY,
    };
    let map = map.then(Affine::translation(origin.0, origin.1));
    Some(corners.map(|corner| map.apply(corner)))
}

/// The shape's corners before its transform, from its box or a line's ends, and where that box's origin lies after
/// it; LibreOffice adds `svg:x` and `svg:y` after the transform.
fn outline(geometry: &Geometry) -> Option<([Point; 4], Point)> {
    let ends = [&geometry.x1, &geometry.y1, &geometry.x2, &geometry.y2];
    if ends.iter().any(|end| end.is_some()) {
        let [x1, y1, x2, y2] = ends.map(|end| optional_length(end.as_deref()));
        let (x1, y1, x2, y2) = (x1?, y1?, x2?, y2?);
        let origin = (x1.min(x2), y1.min(y2));
        let (start, end) = (
            (x1 - origin.0, y1 - origin.1),
            (x2 - origin.0, y2 - origin.1),
        );
        return Some(([start, end, start, end], origin));
    }
    let width = optional_length(geometry.width.as_deref())?;
    let height = optional_length(geometry.height.as_deref())?;
    let origin = (
        optional_length(geometry.x.as_deref())?,
        optional_length(geometry.y.as_deref())?,
    );
    let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
    Some((corners, origin))
}

/// A `draw:transform`'s steps applied in order, as LibreOffice applies them: angles in radians, `rotate` turning
/// counterclockwise on the page, `skewX` moving lower points left and `skewY` moving points further right up.
fn transform(value: &str) -> Option<Affine> {
    let mut map = Affine::IDENTITY;
    let mut rest = value.trim_start_matches(is_separator);
    while !rest.is_empty() {
        let (step, after) = rest.split_once(')')?;
        let (name, arguments) = step.split_once('(')?;
        let arguments: Vec<&str> = arguments
            .split(is_separator)
            .filter(|argument| !argument.is_empty())
            .collect();
        map = map.then(transform_step(name.trim(), &arguments)?);
        rest = after.trim_start_matches(is_separator);
    }
    Some(map)
}

fn transform_step(name: &str, arguments: &[&str]) -> Option<Affine> {
    match (name, arguments) {
        (MATRIX, [a, b, c, d, e, f]) => Some(Affine([
            number(a)?,
            number(b)?,
            number(c)?,
            number(d)?,
            length(e)?,
            length(f)?,
        ])),
        (ROTATE, [angle]) => {
            let (sin, cos) = number(angle)?.sin_cos();
            Some(Affine([cos, -sin, sin, cos, 0.0, 0.0]))
        }
        (SCALE, [both]) => {
            let both = number(both)?;
            Some(Affine([both, 0.0, 0.0, both, 0.0, 0.0]))
        }
        (SCALE, [x, y]) => Some(Affine([number(x)?, 0.0, 0.0, number(y)?, 0.0, 0.0])),
        (SKEW_X, [angle]) => Some(Affine([1.0, 0.0, -number(angle)?.tan(), 1.0, 0.0, 0.0])),
        (SKEW_Y, [angle]) => Some(Affine([1.0, -number(angle)?.tan(), 0.0, 1.0, 0.0, 0.0])),
        (TRANSLATE, [x]) => Some(Affine::translation(length(x)?, 0.0)),
        (TRANSLATE, [x, y]) => Some(Affine::translation(length(x)?, length(y)?)),
        _ => None,
    }
}

fn is_separator(character: char) -> bool {
    character.is_whitespace() || character == ','
}

/// A length in points, from a number with a unit or, as LibreOffice reads one without, hundredths of a millimeter.
fn length(value: &str) -> Option<f64> {
    points(value).or_else(|| Some(number(value)? * POINTS_PER_HUNDREDTH_MM))
}

/// A length that is 0 when absent and None when it does not parse.
fn optional_length(value: Option<&str>) -> Option<f64> {
    value.map_or(Some(0.0), length)
}

fn number(value: &str) -> Option<f64> {
    value.parse().ok().filter(|number: &f64| number.is_finite())
}

/// The least and greatest of `values`.
fn span(values: [f64; 4]) -> (f64, f64) {
    values.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(least, greatest), &value| (least.min(value), greatest.max(value)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rationale, the shape's attributes, and whether it lies off a 28 cm by 15.75 cm slide.
    type Case = (&'static str, &'static [(&'static str, &'static str)], bool);

    const CASES: [Case; 18] = [
        (
            "a box on the slide is on it",
            &[(X, "2cm"), (Y, "2cm"), (WIDTH, "20cm"), (HEIGHT, "3cm")],
            false,
        ),
        (
            "a box left of the slide is off it",
            &[(X, "-40cm"), (Y, "2cm"), (WIDTH, "10cm"), (HEIGHT, "3cm")],
            true,
        ),
        (
            "a box below the slide is off it",
            &[(X, "2cm"), (Y, "40cm"), (WIDTH, "10cm"), (HEIGHT, "3cm")],
            true,
        ),
        (
            "a box touching the slide's left edge counts as on it",
            &[(X, "-10cm"), (WIDTH, "10cm"), (HEIGHT, "3cm")],
            false,
        ),
        (
            "a shape with no geometry sits at the slide's corner",
            &[],
            false,
        ),
        (
            "a slight rotation keeps a box translated off the slide off it",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "3cm"),
                (
                    TRANSFORM,
                    "rotate (0.000174532925199433) translate (-40cm 2cm)",
                ),
            ],
            true,
        ),
        (
            "without a rotation this box lies above the slide",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "translate (-5cm -3cm)"),
            ],
            true,
        ),
        (
            "rotating the box clockwise first brings its far corner onto the slide",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "rotate (-0.5) translate (-5cm -3cm)"),
            ],
            false,
        ),
        (
            "svg:x adds to the transform's translation",
            &[
                (X, "40cm"),
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "translate (-40cm 6cm)"),
            ],
            false,
        ),
        (
            "a translation without units counts hundredths of a millimeter",
            &[
                (Y, "6cm"),
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "translate (-4000000 0)"),
            ],
            true,
        ),
        (
            "a matrix's translation moves the box",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "matrix (1 0 0 1 -40cm 0cm)"),
            ],
            true,
        ),
        (
            "a scale before the translation shrinks the box off the slide",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "scale (0.5) translate (-6cm 0cm)"),
            ],
            true,
        ),
        (
            "a skew along x leaning the box's bottom right brings it onto the slide",
            &[
                (WIDTH, "1cm"),
                (HEIGHT, "10cm"),
                (TRANSFORM, "skewX (-0.5) translate (-3cm 2cm)"),
            ],
            false,
        ),
        (
            "a skew along y leaning the box's right end down brings it onto the slide",
            &[
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "skewY (-0.5) translate (2cm -3cm)"),
            ],
            false,
        ),
        (
            "a line left of the slide is off it",
            &[(X1, "-40cm"), (Y1, "2cm"), (X2, "-30cm"), (Y2, "4cm")],
            true,
        ),
        (
            "a line crossing the slide's edge is on it",
            &[(X1, "-10cm"), (Y1, "2cm"), (X2, "5cm"), (Y2, "4cm")],
            false,
        ),
        (
            "an unparsable transform leaves the shape unflagged",
            &[
                (X, "-40cm"),
                (WIDTH, "10cm"),
                (HEIGHT, "1cm"),
                (TRANSFORM, "rotate (30deg)"),
            ],
            false,
        ),
        (
            "an unparsable length leaves the shape unflagged",
            &[(X, "far left"), (WIDTH, "10cm"), (HEIGHT, "1cm")],
            false,
        ),
    ];
    const SLIDE: (f64, f64) = (28.0 * 72.0 / 2.54, 15.75 * 72.0 / 2.54);

    #[test]
    fn off_page_finds_shapes_wholly_outside_page() {
        for (case, attributes, expected) in CASES {
            let mut geometry = Geometry::default();
            for (key, value) in attributes {
                geometry.set(key, value);
            }
            assert_eq!(off_page(&geometry, SLIDE), expected, "{case}");
        }
    }
}
