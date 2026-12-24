use std::fmt::{self, Display, Formatter};
use std::ops::{Bound, RangeBounds};

use crate::SectionsError;

/// Integer count accepted by `Group::count`.
pub trait Count: sealed::Count {}

/// Any `Checked` number that can explain a `Group::refuse_number` rule.
pub trait CheckedValue: sealed::CheckedMeta {}

/// Every problem found in one configuration.
#[derive(Debug, Default)]
pub struct Checks {
    problems: Vec<Problem>,
    unknown: Vec<String>,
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
    failed: bool,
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
        }
    }

    /// Opens the root setting group.
    pub fn root(&mut self) -> Group<'_> {
        Group {
            checks: self,
            path: String::new(),
        }
    }

    /// Returns `SectionsError::Problems` when any setting or unknown key failed.
    pub fn finish(mut self) -> Result<(), SectionsError> {
        self.problems
            .extend(self.unknown.into_iter().map(|key| Problem {
                key,
                kind: ProblemKind::Unknown,
            }));
        if self.problems.is_empty() {
            Ok(())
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
    /// Opens a child group under this group's path.
    pub fn group(&mut self, name: &str) -> Group<'_> {
        let path = self.child_path(name);
        Group {
            checks: self.checks,
            path,
        }
    }

    /// Checks a written integer against `allowed`, returning `default` when unset or out of range.
    pub fn count<T: Count>(
        &mut self,
        key: &str,
        written: Option<T>,
        default: T,
        allowed: impl RangeBounds<T>,
    ) -> Checked<T> {
        let path = self.child_path(key);
        let Some(value) = written else {
            return Checked {
                value: default,
                path,
                text: default.to_string(),
                failed: false,
            };
        };
        let text = value.to_string();
        if allowed.contains(&value) {
            return Checked {
                value,
                path,
                text,
                failed: false,
            };
        }
        self.checks.problems.push(Problem {
            key: path.clone(),
            kind: ProblemKind::Number {
                text: text.clone(),
                allowed: format_range(&allowed),
                because: Vec::new(),
            },
        });
        Checked {
            value: default,
            path,
            text,
            failed: true,
        }
    }

    /// Reports `number` against other numbers; does nothing if any of them already failed.
    pub fn refuse_number<T>(
        &mut self,
        number: &Checked<T>,
        allowed: impl Display,
        because: &[&dyn CheckedValue],
    ) {
        if number.failed || because.iter().any(|item| item.failed()) {
            return;
        }
        self.checks.problems.push(Problem {
            key: number.path.clone(),
            kind: ProblemKind::Number {
                text: number.text.clone(),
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

    fn child_path(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.path)
        }
    }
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

mod sealed {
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
