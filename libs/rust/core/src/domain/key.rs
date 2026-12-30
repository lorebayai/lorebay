use sea_orm::ColumnTrait;
use sea_orm::sea_query::Expr;

use super::stored::stored_id;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ItemRef<'a> {
    Id(&'a str),
    Key(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KeyKind {
    Check,
    Decision,
    File,
    Goal,
    Knowledge,
    Request,
    Suggestion,
    Task,
    VerifiedItem,
}

impl<'a> ItemRef<'a> {
    pub(crate) fn parse(kind: KeyKind, segment: &'a str) -> Self {
        parse_key(kind, segment).map_or(Self::Id(segment), Self::Key)
    }

    /// None when the ID is malformed, so the lookup answers not found.
    pub(crate) fn condition(self, number: impl ColumnTrait, id: impl ColumnTrait) -> Option<Expr> {
        match self {
            Self::Id(segment) => stored_id(segment).map(|stored| id.eq(stored)),
            Self::Key(value) => Some(number.eq(value)),
        }
    }
}

impl KeyKind {
    pub(crate) const fn prefix(self) -> &'static str {
        match self {
            Self::Check => "C",
            Self::Decision => "D",
            Self::File => "F",
            Self::Goal => "G",
            Self::Knowledge => "K",
            Self::Request => "R",
            Self::Suggestion => "S",
            Self::Task => "T",
            Self::VerifiedItem => "V",
        }
    }
}

pub(crate) fn format_key(kind: KeyKind, number: i64) -> String {
    format!("{}-{number}", kind.prefix())
}

pub(crate) fn parse_key(kind: KeyKind, key: &str) -> Option<i64> {
    let (actual, value) = key.split_once('-')?;
    let number = value.parse::<i64>().ok()?;
    (actual == kind.prefix() && number > 0 && key == format_key(kind, number)).then_some(number)
}

pub(crate) fn is_key_shaped(kind: KeyKind, level: &str) -> bool {
    parse_key(kind, &level.to_ascii_uppercase()).is_some()
}
