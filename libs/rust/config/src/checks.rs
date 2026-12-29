use std::fmt::{self, Display, Formatter};
use std::ops::{Bound, RangeBounds, RangeInclusive};
use std::str::FromStr;
use std::time::Duration;

use crate::{CountText, DurationText};

use crate::SectionsError;

/// The range of a count that has none of its own.
pub const COUNT_RANGE: RangeInclusive<u32> = 1..=10_000;

/// Integer count accepted by `Group::count`.
pub trait Count: sealed::Count {}

/// Any `Checked` number that can explain a `Group::refuse_number` rule.
pub trait CheckedValue: sealed::CheckedMeta {}

/// Every problem found in one configuration.
#[derive(Debug, Default)]
pub struct Checks {
    problems: Vec<Problem>,
    unknown: Vec<String>,
    set: Vec<(String, String)>,
}

/// One problem found while checking configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    key: String,
    kind: ProblemKind,
}

/// A number after its own range check, carrying its full path and written text.
#[derive(Clone, Debug)]
pub struct Checked<T> {
    pub value: T,
    path: String,
    text: String,
    quoted: bool,
    pub(crate) failed: bool,
}

/// One group of settings; knows its own path.
#[derive(Debug)]
pub struct Group<'a> {
    checks: &'a mut Checks,
    path: String,
}

impl<T: sealed::Count> Count for T {}

impl<T> CheckedValue for Checked<T> {}

impl Checks {
    /// Collects configuration problems beside any unknown keys from `load_sections`.
    #[must_use]
    pub fn new(unknown: Vec<String>) -> Self {
        Self {
            problems: Vec::new(),
            unknown,
            set: Vec::new(),
        }
    }

    /// Opens the root setting group.
    pub fn root(&mut self) -> Group<'_> {
        Group {
            checks: self,
            path: String::new(),
        }
    }

    /// Returns each number the configuration sets as its path and value, or `SectionsError::Problems` when any setting or unknown key failed.
    pub fn finish(mut self) -> Result<Vec<(String, String)>, SectionsError> {
        self.problems
            .extend(self.unknown.into_iter().map(|key| Problem {
                key,
                kind: ProblemKind::Unknown,
            }));
        if self.problems.is_empty() {
            Ok(self.set)
        } else {
            Err(SectionsError::Problems(self.problems))
        }
    }
}

impl Problem {
    /// Full dotted path of the offending setting or unknown key.
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Display for Problem {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ProblemKind::Number {
                text,
                allowed,
                because,
            } => {
                let allowed = allowed.trim_end_matches('.');
                write!(formatter, "{} is {text}. Allowed: {allowed}", self.key)?;
                if because.is_empty() {
                    formatter.write_str(".")
                } else {
                    formatter.write_str(", because ")?;
                    write_reasons(formatter, because)?;
                    formatter.write_str(".")
                }
            }
            ProblemKind::Setting { allowed } => {
                let allowed = allowed.trim_end_matches('.');
                write!(formatter, "{} isn't valid. Allowed: {allowed}.", self.key)
            }
            ProblemKind::Unknown => write!(formatter, "{} isn't a setting.", self.key),
        }
    }
}

impl Group<'_> {
    /// Checks written durations, keeping each slot's value when unset or refused.
    pub fn durations<const N: usize>(
        &mut self,
        entries: [(
            &str,
            Option<&DurationText>,
            &mut Duration,
            RangeInclusive<Duration>,
        ); N],
    ) {
        for (key, written, value, allowed) in entries {
            *value = self.duration(key, written, *value, allowed).value;
        }
    }

    /// Checks written counts, keeping each slot's value when unset or refused.
    pub fn counts<T: Count + TryFrom<i64>, const N: usize>(
        &mut self,
        entries: [(&str, Option<i64>, &mut T, RangeInclusive<T>); N],
    ) {
        for (key, written, value, allowed) in entries {
            *value = self.count(key, written, *value, allowed).value;
        }
    }

    /// Opens a child group under this group's path.
    pub fn group(&mut self, name: &str) -> Group<'_> {
        let path = self.child_path(name);
        Group {
            checks: self.checks,
            path,
        }
    }

    /// Checks a written integer against `allowed`, returning `default` when unset or out of range.
    /// A value that doesn't fit `T` is out of range.
    pub fn count<W: Copy + Display, T: Count + TryFrom<W>>(
        &mut self,
        key: &str,
        written: Option<W>,
        default: T,
        allowed: impl RangeBounds<T>,
    ) -> Checked<T> {
        let written = written.map(|value| Written {
            value: T::try_from(value).ok(),
            text: value.to_string(),
            quoted: false,
        });
        self.number(key, written, default, allowed)
    }

    /// Checks a written count text against `allowed`, preserving overflowing integers for the report.
    /// Non-numeric text gets a value-free refusal so misplaced secrets are never printed.
    pub fn count_text<T: Count + FromStr>(
        &mut self,
        key: &str,
        written: Option<&CountText>,
        default: T,
        allowed: impl RangeBounds<T>,
    ) -> Checked<T> {
        let path = self.child_path(key);
        let Some(text) = written else {
            return Checked {
                value: default,
                path,
                text: default.to_string(),
                quoted: false,
                failed: false,
            };
        };
        let raw = text.as_str();
        let digits = raw.strip_prefix('-').unwrap_or(raw);
        let numeric = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        if !numeric {
            self.refuse(key, format!("a whole number in {}", format_range(&allowed)));
            return Checked {
                value: default,
                path,
                text: String::new(),
                quoted: false,
                failed: true,
            };
        }
        self.number(
            key,
            Some(Written {
                value: raw.parse::<T>().ok(),
                text: raw.to_owned(),
                quoted: false,
            }),
            default,
            allowed,
        )
    }

    /// Refuses `number` not above `limit`, naming both; does nothing if either already failed.
    pub fn more_than<T: PartialOrd>(&mut self, number: &Checked<T>, limit: &Checked<T>) {
        if number.value <= limit.value {
            self.refuse_number(number, format!("more than {}", limit.text), &[limit]);
        }
    }

    /// Refuses `number` not below `limit`, naming both; does nothing if either already failed.
    pub fn less_than<T: PartialOrd>(&mut self, number: &Checked<T>, limit: &Checked<T>) {
        if number.value >= limit.value {
            self.refuse_number(number, format!("less than {}", limit.text), &[limit]);
        }
    }

    /// Refuses `number` above `limit`, naming both; does nothing if either already failed.
    pub fn at_most<T: PartialOrd>(&mut self, number: &Checked<T>, limit: &Checked<T>) {
        if number.value > limit.value {
            self.refuse_number(number, format!("{} or less", limit.text), &[limit]);
        }
    }

    /// Refuses `number` below `limit`, naming both; does nothing if either already failed.
    pub fn at_least<T: PartialOrd>(&mut self, number: &Checked<T>, limit: &Checked<T>) {
        if number.value < limit.value {
            self.refuse_number(number, format!("{} or more", limit.text), &[limit]);
        }
    }

    /// Reports `number` against other numbers; a refused leader silences only its own relation.
    pub fn refuse_number<T>(
        &mut self,
        number: &Checked<T>,
        allowed: impl Display,
        because: &[&dyn CheckedValue],
    ) {
        if number.failed
            || because.iter().any(|item| item.failed())
            || self
                .checks
                .problems
                .iter()
                .any(|problem| because.iter().any(|item| item.path() == problem.key))
        {
            return;
        }
        self.checks.problems.push(Problem {
            key: number.path.clone(),
            kind: ProblemKind::Number {
                text: number.shown(),
                allowed: allowed.to_string(),
                because: because
                    .iter()
                    .map(|item| Reason {
                        key: item.path().to_owned(),
                        text: item.text().to_owned(),
                    })
                    .collect(),
            },
        });
    }

    /// Reports a setting by its key alone without exposing its value.
    pub fn refuse(&mut self, key: &str, allowed: impl Display) {
        self.checks.problems.push(Problem {
            key: self.child_path(key),
            kind: ProblemKind::Setting {
                allowed: allowed.to_string(),
            },
        });
    }

    pub(crate) fn number<T: Count>(
        &mut self,
        key: &str,
        written: Option<Written<T>>,
        default: T,
        allowed: impl RangeBounds<T>,
    ) -> Checked<T> {
        let path = self.child_path(key);
        let Some(Written {
            value,
            text,
            quoted,
        }) = written
        else {
            return Checked {
                value: default,
                path,
                text: default.to_string(),
                quoted: false,
                failed: false,
            };
        };
        self.checks.set.push((path.clone(), text.clone()));
        let value = value.filter(|value| allowed.contains(value));
        let checked = Checked {
            value: value.unwrap_or(default),
            path,
            text,
            quoted,
            failed: value.is_none(),
        };
        if checked.failed {
            self.checks.problems.push(Problem {
                key: checked.path.clone(),
                kind: ProblemKind::Number {
                    text: checked.shown(),
                    allowed: format_range(&allowed),
                    because: Vec::new(),
                },
            });
        }
        checked
    }

    fn child_path(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.path)
        }
    }
}

impl<T> Checked<T> {
    /// Whether this setting failed its own check.
    pub const fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn map<U>(self, value: impl FnOnce(T) -> U) -> Checked<U> {
        Checked {
            value: value(self.value),
            path: self.path,
            text: self.text,
            quoted: self.quoted,
            failed: self.failed,
        }
    }

    // Quoting keeps a written text apart from the sentence around it.
    fn shown(&self) -> String {
        if self.quoted {
            format!("{:?}", self.text)
        } else {
            self.text.clone()
        }
    }
}

/// A number as the configuration wrote it; `value` is `None` when the text can't be read.
pub(crate) struct Written<T> {
    pub(crate) value: Option<T>,
    pub(crate) text: String,
    pub(crate) quoted: bool,
}

pub(crate) fn format_problems(problems: &[Problem]) -> String {
    let noun = if problems.len() == 1 {
        "problem"
    } else {
        "problems"
    };
    let mut out = format!("The configuration has {} {noun}:", problems.len());
    for problem in problems {
        out.push_str("\n  ");
        out.push_str(&problem.to_string());
    }
    out
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ProblemKind {
    Number {
        text: String,
        allowed: String,
        because: Vec<Reason>,
    },
    Setting {
        allowed: String,
    },
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Reason {
    key: String,
    text: String,
}

fn write_reasons(formatter: &mut Formatter<'_>, because: &[Reason]) -> fmt::Result {
    for (index, reason) in because.iter().enumerate() {
        if index > 0 {
            if index + 1 == because.len() {
                formatter.write_str(" and ")?;
            } else {
                formatter.write_str(", ")?;
            }
        }
        write!(formatter, "{} is {}", reason.key, reason.text)?;
    }
    Ok(())
}

fn format_range<T: Count>(range: &impl RangeBounds<T>) -> String {
    let start = match range.start_bound() {
        Bound::Included(&lo) => Some(lo),
        Bound::Excluded(&lo) => match lo.one_more() {
            Some(next) => Some(next),
            None => return "none".to_owned(),
        },
        Bound::Unbounded => None,
    };
    match (start, range.end_bound()) {
        (Some(lo), Bound::Unbounded) => format!("{lo} or more"),
        (None, Bound::Included(&hi)) => format!("{hi} or less"),
        (None, Bound::Excluded(&hi)) => format!("less than {hi}"),
        (None, Bound::Unbounded) => "any value".to_owned(),
        (Some(lo), Bound::Included(&hi)) => format_closed(lo, hi),
        (Some(lo), Bound::Excluded(&hi)) => match hi.one_less() {
            Some(max) if max >= lo => format_closed(lo, max),
            _ => format!("less than {hi}"),
        },
    }
}

fn format_closed<T: Count>(lo: T, hi: T) -> String {
    if lo == hi {
        lo.to_string()
    } else if lo > hi {
        format!("less than {lo}")
    } else {
        format!("{lo} to {hi}")
    }
}

pub(crate) mod sealed {
    use std::fmt::Display;

    use super::Checked;

    pub trait Count: Copy + Ord + Display {
        fn one_less(self) -> Option<Self>;
        fn one_more(self) -> Option<Self>;
    }

    pub trait CheckedMeta {
        fn path(&self) -> &str;
        fn text(&self) -> &str;
        fn failed(&self) -> bool;
    }

    impl<T> CheckedMeta for Checked<T> {
        fn path(&self) -> &str {
            &self.path
        }

        fn text(&self) -> &str {
            &self.text
        }

        fn failed(&self) -> bool {
            self.failed
        }
    }

    macro_rules! impl_count {
        ($($ty:ty),* $(,)?) => {
            $(
                impl Count for $ty {
                    fn one_less(self) -> Option<Self> {
                        self.checked_sub(1)
                    }

                    fn one_more(self) -> Option<Self> {
                        self.checked_add(1)
                    }
                }
            )*
        };
    }

    impl_count!(
        u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
    );
}
