use sea_orm::DbErr;
use thiserror::Error;

/// A failure to append, read, or consume events.
#[derive(Debug, Error)]
pub enum EventError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("another process took consumer {consumer}'s lease")]
    Deposed { consumer: String },
    #[error("in-write consumer {consumer} failed")]
    InWrite {
        consumer: String,
        #[source]
        source: anyhow::Error,
    },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{consumer} has no log handler")]
    NotALogConsumer { consumer: String },
    #[error("consumer {consumer} has no position; register_positions writes it at server start")]
    Unregistered { consumer: String },
}
