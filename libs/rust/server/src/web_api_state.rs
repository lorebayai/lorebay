use std::fmt;
use std::sync::Arc;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_auth::{WEB_API_SURFACE, caller_resolver};
use lorebay_core::{CallerResolver, FileStreams, LibraryState};
use lorebay_types::Parts;
use lorebay_web_api::{UploadSlots, WebApiState};

use crate::AppState;

#[derive(Clone)]
pub(crate) struct WebApiParts {
    library: LibraryState,
    database: lorebay_database::Database,
    caller: Arc<dyn CallerResolver>,
    streams: FileStreams,
    slots: Arc<UploadSlots>,
}

impl WebApiParts {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
        Ok(Self {
            database: parts
                .get::<lorebay_database::Database>()
                .context("missing Database")?,
            library: parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
            caller: caller_resolver(parts, WEB_API_SURFACE)?,
            streams: parts.get::<FileStreams>().context("missing FileStreams")?,
            slots: Arc::new(UploadSlots::default()),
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

    fn caller_time_zone(&self, person_id: &str) -> BoxFuture<'_, Result<Option<String>>> {
        let person_id = person_id.to_owned();
        Box::pin(
            async move { lorebay_auth::person_time_zone(&self.web_api.database, &person_id).await },
        )
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.web_api.caller.as_ref()
    }

    fn file_streams(&self) -> &FileStreams {
        &self.web_api.streams
    }

    fn upload_slots(&self) -> &UploadSlots {
        &self.web_api.slots
    }
}
