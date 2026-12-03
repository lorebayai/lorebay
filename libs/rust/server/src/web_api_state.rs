use std::fmt;
use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_auth::{WEB_API_SURFACE, caller_resolver};
use lorebay_core::{CallerResolver, LibraryState};
use lorebay_types::Parts;
use lorebay_web_api::{LocalFiles, WebApiState};

use crate::AppState;
use crate::local_files::LocalDirectory;

#[derive(Clone)]
pub(crate) struct WebApiParts {
    library: LibraryState,
    caller: Arc<dyn CallerResolver>,
    local_files: Arc<dyn LocalFiles>,
}

impl WebApiParts {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
        Ok(Self {
            library: parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
            caller: caller_resolver(parts, WEB_API_SURFACE)?,
            local_files: parts
                .get::<Arc<LocalDirectory>>()
                .context("missing LocalDirectory")?,
        })
    }
}

impl fmt::Debug for WebApiParts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebApiParts")
            .finish_non_exhaustive()
    }
}

impl WebApiState for AppState {
    fn library(&self) -> &LibraryState {
        &self.web_api.library
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.web_api.caller.as_ref()
    }

    fn local_files(&self) -> &dyn LocalFiles {
        self.web_api.local_files.as_ref()
    }
}
