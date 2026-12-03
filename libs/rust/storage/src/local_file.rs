use std::ffi::OsString;
use std::time::SystemTime;

use typed_builder::TypedBuilder;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredFileKind {
    AgentFile,
    Temporary,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LocalFile {
    pub name: OsString,
    pub kind: StoredFileKind,
    pub modified: SystemTime,
}

#[derive(Clone, Copy, Debug)]
pub enum FileOperation<'a> {
    Download(&'a str),
    Upload,
}
