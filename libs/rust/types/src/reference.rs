use thiserror::Error;
use uuid::Uuid;

/// What a caller typed to name one record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reference<'a> {
    Id(Uuid),
    /// A slug, username or key.
    Name(&'a str),
}

/// Why an ID and a name sent together name no one record.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ReferenceError {
    #[error("This ID and this name are for different records. Send the ID alone.")]
    Disagree,
    #[error("Not found.")]
    NotFound,
}

impl<'a> Reference<'a> {
    /// Only the lowercase, hyphenated form is an ID. An ID that finds nothing is not found:
    /// never try it as a name.
    pub fn parse(value: &'a str) -> Self {
        match Uuid::try_parse(value) {
            Ok(id) if id.to_string() == value => Self::Id(id),
            _ => Self::Name(value),
        }
    }
}

/// True for every text form of a UUID; no slug, username or name may have it.
pub fn is_id_shaped(value: &str) -> bool {
    // `try_parse` knows the `urn:uuid:` prefix only in lowercase.
    Uuid::try_parse(&value.to_ascii_lowercase()).is_ok()
}

/// The one record that an ID and a name both name. Look each up only among what the caller may
/// see, so that `Disagree` never tells that a hidden record exists.
pub fn same_record<T: Eq>(by_id: Option<T>, by_name: Option<T>) -> Result<T, ReferenceError> {
    let (Some(by_id), Some(by_name)) = (by_id, by_name) else {
        return Err(ReferenceError::NotFound);
    };
    if by_id == by_name {
        Ok(by_id)
    } else {
        Err(ReferenceError::Disagree)
    }
}
