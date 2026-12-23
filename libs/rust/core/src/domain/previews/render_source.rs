//! The bytes of a version, for the renderer sidecar rendering one attempt of it.

use anyhow::Result;
use lorebay_storage::ByteStream;
use lorebay_types::{Secret, sha256_hex};
use uuid::Uuid;

use super::super::agent_file_stores::version_bytes;
use super::super::request_decide::database_now;
use super::RenditionState;
use super::read::gone_since_read;
use super::renditions::version_stands;
use crate::repository::RenderJobRepository;
use crate::{AgentFileError, FileStreams, LibraryState};

/// The size and bytes of the version that the attempt `attempt` renders, for a caller holding its grant.
/// `None` for an ended or unknown attempt, a wrong grant or a removed version, which a caller can't tell apart.
pub async fn read_render_source(
    state: &LibraryState,
    streams: &FileStreams,
    attempt: Uuid,
    grant: &Secret<String>,
) -> Result<Option<(u64, ByteStream<'static>)>> {
    let hash = sha256_hex(grant.expose());
    let found = state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let Some(job) = jobs.by_attempt(attempt).await? else {
                return Ok(None);
            };
            let now = database_now(tx).await?;
            let current = job.state == RenditionState::Pending.as_str()
                && job.claimed_until.is_some_and(|until| until > now)
                && job.grant_hash.as_ref() == Some(&hash);
            if !current {
                return Ok(None);
            }
            let version = version_stands(tx, job.version_id).await?;
            Ok::<_, anyhow::Error>(version.map(|version| (version, job.size)))
        })
        .await?;
    let Some((version, size)) = found else {
        return Ok(None);
    };
    match version_bytes(streams, &version)
        .await
        .map_err(gone_since_read)
    {
        Ok(bytes) => Ok(Some((u64::try_from(size)?, bytes))),
        Err(AgentFileError::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
