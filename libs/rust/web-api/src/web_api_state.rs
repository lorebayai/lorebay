use lorebay_core::{CallerResolver, LibraryState};

use crate::LocalFiles;

pub trait WebApiState: Clone + Send + Sync + 'static {
    fn library(&self) -> &LibraryState;

    /// Accepts both person and agent sign-ins for the Web API surface.
    fn caller_resolver(&self) -> &dyn CallerResolver;

    fn local_files(&self) -> &dyn LocalFiles;
}
