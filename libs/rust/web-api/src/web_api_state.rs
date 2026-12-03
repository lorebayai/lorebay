use lorebay_core::{CallerResolver, LibraryState};

use crate::LocalFiles;

/// Supplies per-server dependencies shared by Core Web API and signed-file handlers.
pub trait WebApiState: Clone + Send + Sync + 'static {
    /// Returns the shared Core state through which handlers access content and enforce permissions.
    fn library(&self) -> &LibraryState;

    /// Accepts both person and agent sign-ins for the Web API surface.
    fn caller_resolver(&self) -> &dyn CallerResolver;

    /// Returns the local store backing signed content URLs issued by Core.
    fn local_files(&self) -> &dyn LocalFiles;
}
