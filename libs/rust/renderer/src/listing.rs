use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::cut::Cut;

/// The name of the one part a `listing` rendition's pack holds.
pub const LISTING_PART: &str = "listing";

/// An archive's entries. `cut` is set when `entries` holds fewer than `entries_total`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArchiveListing {
    pub entries_total: u64,
    pub entries: Vec<ListedEntry>,
    pub cut: Option<Cut>,
}

/// One entry of an archive, with its path as the archive gives it and its size in bytes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListedEntry {
    pub path: String,
    pub size: u64,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Folder,
}
