use std::ops::Range;

use lorebay_messages::{Message, message};
use lorebay_renderer::{
    ArchiveListing, Facts, LISTING_PART, PackPrefix, PackRange, PreviewText, RenditionKind,
    read_pack, read_pack_index,
};
use lorebay_storage::{
    ByteStream, FRAME_LEN, Location, ObjectKind, ScopeChain, ScopeKey, StorageError, sealed_len,
};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::de::DeserializeOwned;
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::{Position, Url};
use uuid::Uuid;

use super::super::agent_file_stores::{
    check_scopes, collect_stream, content_bytes, object_location, resolve_file_version,
    scope_chain, version_location,
};
use super::super::agent_files::path_file;
use super::super::key::{ItemRef, KeyKind};
use super::super::space_access::{check_active_person, check_caller_namespace};
use super::super::stored::{require_stored_id, stored_id};
use super::image::DISPLAY_PART;
use super::kinds::{
    Planned, PreviewFileKind, Reason, file_kind, live_media_type, plan, rendition_name,
    source_media_type, takes_frame,
};
use super::versions::readable_versions;
use super::{RenditionState, TEXT_PART};
use crate::entity::{render_job, space_agent_file as file, space_agent_file_version as version};
use crate::repository::{AgentFileVersionRepository, RenderJobRepository};
use crate::{
    ActorChannel, AgentFileError, ByteRange, CallTarget, Caller, CallerError, FileAt, FileStreams,
    LibrarySettings, LibraryState, OperationHandle, TenantError, messages,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FilePreview {
    pub version_id: Uuid,
    pub state: &'static str,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub renditions: Vec<FileRendition>,
    pub facts: Facts,
    pub changed_slides: Option<Vec<u32>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileRendition {
    pub kind: &'static str,
    pub state: &'static str,
    pub reason: Option<String>,
    pub parts: u32,
}

/// One image of a version's renditions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewPart {
    Display,
    /// A page or slide, numbered from 1, at its view size.
    Page(u32),
    /// A page or slide, numbered from 1, at the strip's size.
    PageStrip(u32),
    /// A video's frames in one sheet.
    Sprite,
    /// The still that wide in pixels: 240, 480 or 960.
    Still(u32),
}

/// A preview image's bytes, decrypted as the stream is read.
#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewImage {
    /// `image/jpeg` or `image/png`.
    pub media_type: &'static str,
    pub length: u64,
    pub bytes: ByteStream<'static>,
}

/// A player's media: the version's own bytes where they play, else its `playable` copy.
#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewMedia {
    /// `video/mp4`, `video/webm`, `audio/mpeg`, `audio/mp4` or `audio/wav`.
    pub media_type: &'static str,
    /// The whole media's length in bytes.
    pub size: u64,
    /// The bytes of the media `bytes` holds; `None` is all of them.
    pub range: Option<Range<u64>>,
    pub bytes: ByteStream<'static>,
}

/// A live preview document's bytes, decrypted as the stream is read.
#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewLive {
    /// `text/html`, `text/html; charset=utf-8`, `image/jpeg`, `image/png` or `image/svg+xml`.
    pub media_type: &'static str,
    pub length: u64,
    pub bytes: ByteStream<'static>,
}

/// State of the version's scripts-off rendition (`scriptless` for a page, `display` for an SVG).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewTabRendition {
    Failed,
    Preparing,
    Ready,
}

/// What the server needs to serve or renew a version's tab page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewTab {
    pub is_page: bool,
    pub scripts_off: PreviewTabRendition,
}

#[derive(Debug, Error)]
pub enum PreviewError {
    #[error("{}", .0.english())]
    BrowserOnly(Message),
    #[error(transparent)]
    File(#[from] AgentFileError),
    /// A rendition asked for before it is recorded, with its state and a failed one's reason.
    #[error("this preview is {state}")]
    NotReady {
        state: &'static str,
        reason: Option<String>,
    },
}

impl PreviewError {
    pub fn message(&self) -> Message {
        match self {
            Self::BrowserOnly(detail) => detail.clone(),
            Self::File(error) => error.message(),
            Self::NotReady { .. } => message!(messages, "previews-not-ready"),
        }
    }
}

impl From<CallerError> for PreviewError {
    fn from(error: CallerError) -> Self {
        Self::File(AgentFileError::Caller(error))
    }
}
impl From<anyhow::Error> for PreviewError {
    fn from(error: anyhow::Error) -> Self {
        Self::File(AgentFileError::Internal(error))
    }
}
impl From<DbErr> for PreviewError {
    fn from(error: DbErr) -> Self {
        Self::File(AgentFileError::Database(error))
    }
}
impl From<TenantError> for PreviewError {
    fn from(error: TenantError) -> Self {
        Self::File(AgentFileError::Tenant(error))
    }
}

/// Reads one live version's preview state for a browser session in its current namespace.
pub async fn get_file_preview(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    at: FileAt<'_>,
    version: &str,
) -> Result<FilePreview, PreviewError> {
    require_preview_browser(state, caller)?;
    let result = state
        .run_read(
            caller,
            "get_file_preview",
            CallTarget::Space(at.space),
            async |handle| {
                let found = checked_version(handle, caller, namespace, &at, version).await?;
                let jobs = RenderJobRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .for_version(found.row.id)
                    .await?;
                let preview =
                    file_preview(&found.row, &found.name, found.size, state.settings(), &jobs)?;
                Ok(preview)
            },
        )
        .await;
    hide_deleted(result)
}

/// Reads a live version's recorded `text` rendition for a browser session in its current namespace.
pub async fn get_file_preview_text(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    namespace: &str,
    at: FileAt<'_>,
    version: &str,
) -> Result<PreviewText, PreviewError> {
    let kind = RenditionKind::Text;
    let operation = ("get_file_preview_text", kind);
    let recorded = version_rendition(state, caller, operation, (namespace, at, version)).await?;
    read_json_part(streams, recorded, kind, TEXT_PART).await
}

/// Reads a live version's recorded `listing` rendition for a browser session in its current namespace.
pub async fn get_file_preview_listing(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    namespace: &str,
    at: FileAt<'_>,
    version: &str,
) -> Result<ArchiveListing, PreviewError> {
    let kind = RenditionKind::Listing;
    let operation = ("get_file_preview_listing", kind);
    let recorded = version_rendition(state, caller, operation, (namespace, at, version)).await?;
    read_json_part(streams, recorded, kind, LISTING_PART).await
}

/// Reads one recorded image of a live version for a browser session that may read the version.
///
/// `None` when the caller may read the version but that image isn't recorded for it.
pub async fn read_preview_rendition(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    version: Uuid,
    part: PreviewPart,
) -> Result<Option<PreviewImage>, PreviewError> {
    require_preview_browser(state, caller)?;
    let recorded = state
        .run_read(
            caller,
            "read_preview_rendition",
            CallTarget::None,
            async |handle| recorded_image(handle, (state, caller), version, part).await,
        )
        .await?;
    let Some(recorded) = recorded else {
        return Ok(None);
    };
    let image = read_image(streams, &recorded, part).await;
    Ok(image.map_err(gone_since_read)?)
}

/// Reads a live version's media, or the asked `range` of it, for a browser session that may read the version.
///
/// A range the media can't answer reads all of it. `None` when the caller may read the version but no media is recorded for it.
pub async fn read_preview_media(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    version: Uuid,
    range: Option<ByteRange>,
) -> Result<Option<PreviewMedia>, PreviewError> {
    require_preview_browser(state, caller)?;
    let recorded = state
        .run_read(
            caller,
            "read_preview_media",
            CallTarget::None,
            async |handle| recorded_media(handle, (state, caller), version).await,
        )
        .await?;
    let media = match recorded {
        None => return Ok(None),
        Some(RecordedMedia::Copy(pack)) => read_copy(streams, &pack, range).await,
        Some(RecordedMedia::Source(source, media_type)) => {
            read_source(streams, &source, (media_type, range)).await
        }
    };
    Ok(Some(media.map_err(gone_since_read)?))
}

/// Reads a live version's frame document (own bytes, `scriptless`, or SVG `display`) for a browser session.
///
/// `None` when the caller may read the version but it has no live document in the chosen mode.
pub async fn read_preview_live(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    version: Uuid,
    scripts_on: bool,
) -> Result<Option<PreviewLive>, PreviewError> {
    require_preview_browser(state, caller)?;
    let recorded = state
        .run_read(
            caller,
            "read_preview_live",
            CallTarget::None,
            async |handle| recorded_live(handle, (state, caller), version, scripts_on).await,
        )
        .await?;
    let Some(recorded) = recorded else {
        return Ok(None);
    };
    let live =
        match recorded {
            RecordedLive::Display(pack) => read_image(streams, &pack, PreviewPart::Display)
                .await
                .map(|image| {
                    image.map(|image| PreviewLive {
                        media_type: image.media_type,
                        length: image.length,
                        bytes: image.bytes,
                    })
                }),
            RecordedLive::Scriptless(pack) => read_scriptless(streams, &pack).await.map(Some),
            RecordedLive::Source(source, media_type) => {
                read_source(streams, &source, (media_type, None))
                    .await
                    .map(|media| {
                        Some(PreviewLive {
                            media_type: media.media_type,
                            length: media.size,
                            bytes: media.bytes,
                        })
                    })
            }
        };
    Ok(live.map_err(gone_since_read)?)
}

/// Reads whether a readable frame version is a web page and the state of its scripts-off rendition.
///
/// `None` when the caller may read the version but it takes no frame or exceeds the size limit.
pub async fn read_preview_tab(
    state: &LibraryState,
    caller: &Caller,
    version: Uuid,
) -> Result<Option<PreviewTab>, PreviewError> {
    require_preview_browser(state, caller)?;
    state
        .run_read(
            caller,
            "read_preview_tab",
            CallTarget::None,
            async |handle| recorded_tab(handle, (state, caller), version).await,
        )
        .await
}

pub(crate) fn browser_only_refusal(state: &LibraryState) -> Message {
    let web = Url::parse(&state.settings().web_base).ok();
    let host = web.as_ref().map_or("this host", |url| {
        &url[Position::BeforeHost..Position::AfterPort]
    });
    lorebay_http::browser_only_detail(host)
}

/// A live version the caller may read, and the name and size that decide its renditions.
struct Found {
    row: version::Model,
    name: String,
    size: u64,
}

/// Where a recorded rendition's pack, or a version's own bytes, lie and what opens them.
pub(super) struct RecordedRendition {
    location: Location,
    size: u64,
    chain: ScopeChain,
}

impl RecordedRendition {
    pub(super) fn new(location: Location, size: u64, chain: ScopeChain) -> Self {
        Self {
            location,
            size,
            chain,
        }
    }
}

enum RecordedLive {
    Display(RecordedRendition),
    Scriptless(RecordedRendition),
    Source(RecordedRendition, &'static str),
}

enum RecordedMedia {
    /// The `playable` rendition's pack.
    Copy(RecordedRendition),
    /// The version's own bytes and the type they go out with.
    Source(RecordedRendition, &'static str),
}

pub fn require_preview_browser(state: &LibraryState, caller: &Caller) -> Result<(), PreviewError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(PreviewError::BrowserOnly(browser_only_refusal(state)));
    }
    Ok(())
}

/// The recorded pack of one rendition of a live version a browser session may read.
async fn version_rendition(
    state: &LibraryState,
    caller: &Caller,
    (operation, kind): (&'static str, RenditionKind),
    (namespace, at, version): (&str, FileAt<'_>, &str),
) -> Result<RecordedRendition, PreviewError> {
    require_preview_browser(state, caller)?;
    let result = state
        .run_read(
            caller,
            operation,
            CallTarget::Space(at.space),
            async |handle| {
                let found = checked_version(handle, caller, namespace, &at, version).await?;
                let jobs = RenderJobRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .for_version(found.row.id)
                    .await?;
                recorded_rendition(&found, state.settings(), &jobs, kind)
            },
        )
        .await;
    hide_deleted(result)
}

fn hide_deleted<T>(result: Result<T, PreviewError>) -> Result<T, PreviewError> {
    match result {
        Err(PreviewError::File(AgentFileError::VersionDeleted { .. })) => {
            Err(AgentFileError::NotFound.into())
        }
        other => other,
    }
}

async fn checked_version(
    handle: OperationHandle<'_>,
    caller: &Caller,
    namespace: &str,
    at: &FileAt<'_>,
    version: &str,
) -> Result<Found, PreviewError> {
    let tx = handle.transaction();
    check_caller_namespace(tx, caller, namespace).await?;
    let parent = path_file(
        handle,
        caller,
        at.space,
        ItemRef::parse(KeyKind::File, at.file),
    )
    .await?;
    let name = parent.file_name.clone().ok_or(AgentFileError::NotFound)?;
    let row = preview_version(tx, &parent, version).await?;
    check_scopes(tx, &row).await?;
    let size = stored_size(&row)?;
    Ok(Found { row, name, size })
}

pub(super) fn stored_size(row: &version::Model) -> Result<u64, anyhow::Error> {
    row.size
        .and_then(|size| u64::try_from(size).ok())
        .ok_or_else(|| StorageError::Corrupt.into())
}

const IMAGE_MEDIA_TYPES: [&str; 2] = ["image/jpeg", "image/png"];
const SPRITE_PART: &str = "sprite";
const PLAYABLE_MEDIA_TYPES: [&str; 2] = ["video/mp4", "audio/mp4"];
const PLAYABLE_PART: &str = "playable";
const SCRIPTLESS_MEDIA_TYPES: [&str; 1] = ["text/html; charset=utf-8"];
const SCRIPTLESS_PART: &str = "scriptless";

/// The live version the caller may read through a grant, and its render jobs.
async fn readable_version(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    (operation, version): (&'static str, Uuid),
) -> Result<(Found, Vec<render_job::Model>), PreviewError> {
    check_active_person(handle, caller)
        .await
        .map_err(AgentFileError::from)?;
    let tx = handle.transaction();
    let tenant = require_stored_id(&caller.tenant_id)?;
    let (row, name) = readable_versions((tx, state), caller, operation, (tenant, &[version]))
        .await?
        .pop()
        .ok_or(AgentFileError::NotFound)?;
    let size = stored_size(&row)?;
    let jobs = RenderJobRepository::builder()
        .connection(tx)
        .build()
        .for_version(row.id)
        .await?;
    Ok((Found { row, name, size }, jobs))
}

async fn recorded_image(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    version: Uuid,
    part: PreviewPart,
) -> Result<Option<RecordedRendition>, PreviewError> {
    let asked = ("read_preview_rendition", version);
    let (found, jobs) = readable_version(handle, (state, caller), asked).await?;
    let kind = match part {
        PreviewPart::Display => RenditionKind::Display,
        PreviewPart::Still(_) => RenditionKind::Still,
        PreviewPart::Page(_) | PreviewPart::PageStrip(_) => RenditionKind::Pages,
        PreviewPart::Sprite => RenditionKind::Sprite,
    };
    rendition_if_recorded(&found, state.settings(), &jobs, kind)
}

async fn recorded_media(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    version: Uuid,
) -> Result<Option<RecordedMedia>, PreviewError> {
    let asked = ("read_preview_media", version);
    let (found, jobs) = readable_version(handle, (state, caller), asked).await?;
    let playable = RenditionKind::Playable;
    let Some(pack) = rendition_if_recorded(&found, state.settings(), &jobs, playable)? else {
        return Ok(None);
    };
    // The `playable` job's own facts: a poster's facts can say the source plays before it is done.
    if preview_facts(&[playable], &jobs)?.plays_from_source != Some(true) {
        return Ok(Some(RecordedMedia::Copy(pack)));
    }
    let source = source_rendition(&found)?;
    Ok(Some(RecordedMedia::Source(
        source,
        source_media_type(&found.name),
    )))
}

async fn recorded_live(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    version: Uuid,
    scripts_on: bool,
) -> Result<Option<RecordedLive>, PreviewError> {
    let asked = ("read_preview_live", version);
    let (found, jobs) = readable_version(handle, (state, caller), asked).await?;
    let renderer = &state.settings().preview_kinds;
    if found.size > state.settings().core.files.largest_preview
        || !takes_frame(&found.name, renderer)
    {
        return Ok(None);
    }
    if scripts_on {
        let Some(media_type) = live_media_type(&found.name) else {
            return Ok(None);
        };
        let source = source_rendition(&found)?;
        return Ok(Some(RecordedLive::Source(source, media_type)));
    }
    let kind = match file_kind(&found.name) {
        Some(PreviewFileKind::Svg) => RenditionKind::Display,
        Some(PreviewFileKind::Page) => RenditionKind::Scriptless,
        _ => return Ok(None),
    };
    let Some(pack) = rendition_if_recorded(&found, state.settings(), &jobs, kind)? else {
        return Ok(None);
    };
    Ok(Some(match kind {
        RenditionKind::Display => RecordedLive::Display(pack),
        _ => RecordedLive::Scriptless(pack),
    }))
}

async fn recorded_tab(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    version: Uuid,
) -> Result<Option<PreviewTab>, PreviewError> {
    let asked = ("read_preview_tab", version);
    let (found, jobs) = readable_version(handle, (state, caller), asked).await?;
    let renderer = &state.settings().preview_kinds;
    if found.size > state.settings().core.files.largest_preview
        || !takes_frame(&found.name, renderer)
    {
        return Ok(None);
    }
    let (is_page, kind) = match file_kind(&found.name) {
        Some(PreviewFileKind::Svg) => (false, RenditionKind::Display),
        Some(PreviewFileKind::Page) => (true, RenditionKind::Scriptless),
        _ => return Ok(None),
    };
    let scripts_off = match recorded_rendition(&found, state.settings(), &jobs, kind) {
        Ok(_) => PreviewTabRendition::Ready,
        Err(PreviewError::NotReady {
            state: "failed", ..
        }) => PreviewTabRendition::Failed,
        Err(PreviewError::NotReady { .. }) => PreviewTabRendition::Preparing,
        Err(PreviewError::File(AgentFileError::NotFound)) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(Some(PreviewTab {
        is_page,
        scripts_off,
    }))
}

fn source_rendition(found: &Found) -> Result<RecordedRendition, AgentFileError> {
    let location = found
        .row
        .storage_key
        .as_deref()
        .map(version_location)
        .transpose()?
        .flatten()
        .ok_or(StorageError::Corrupt)?;
    let chain = scope_chain(&found.row)?;
    Ok(RecordedRendition {
        location,
        size: found.size,
        chain,
    })
}

fn rendition_if_recorded(
    found: &Found,
    settings: &LibrarySettings,
    jobs: &[render_job::Model],
    kind: RenditionKind,
) -> Result<Option<RecordedRendition>, PreviewError> {
    match recorded_rendition(found, settings, jobs, kind) {
        Ok(recorded) => Ok(Some(recorded)),
        Err(PreviewError::File(AgentFileError::NotFound) | PreviewError::NotReady { .. }) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Reads the pack's index from its first frames, then only the frames of the asked part.
///
/// `None` when the pack holds no such part.
async fn read_image(
    streams: &FileStreams,
    recorded: &RecordedRendition,
    part: PreviewPart,
) -> Result<Option<PreviewImage>, AgentFileError> {
    let name = match part {
        PreviewPart::Display => DISPLAY_PART.to_owned(),
        PreviewPart::Still(width) => width.to_string(),
        PreviewPart::Page(number) => number.to_string(),
        PreviewPart::PageStrip(number) => format!("{number}/strip"),
        PreviewPart::Sprite => SPRITE_PART.to_owned(),
    };
    let Some((media_type, length, bytes)) =
        read_pack_part(streams, recorded, &name, &IMAGE_MEDIA_TYPES).await?
    else {
        return Ok(None);
    };
    Ok(Some(
        PreviewImage::builder()
            .media_type(media_type)
            .length(length)
            .bytes(bytes)
            .build(),
    ))
}

async fn read_scriptless(
    streams: &FileStreams,
    recorded: &RecordedRendition,
) -> Result<PreviewLive, AgentFileError> {
    let (media_type, length, bytes) =
        read_pack_part(streams, recorded, SCRIPTLESS_PART, &SCRIPTLESS_MEDIA_TYPES)
            .await?
            .ok_or(StorageError::Corrupt)?;
    Ok(PreviewLive::builder()
        .media_type(media_type)
        .length(length)
        .bytes(bytes)
        .build())
}

pub(super) async fn read_pack_part(
    streams: &FileStreams,
    recorded: &RecordedRendition,
    name: &str,
    allowed: &[&'static str],
) -> Result<Option<(&'static str, u64, ByteStream<'static>)>, AgentFileError> {
    let key = streams.keys.for_read(&recorded.chain).await?;
    let Some(found) = pack_part((streams, &key), recorded, name).await? else {
        return Ok(None);
    };
    let media_type = allowed_type(&found, allowed)?;
    let length = found.range.end - found.range.start;
    let bytes = stored_range((streams, &key), recorded, found.range).await?;
    Ok(Some((media_type, length, bytes)))
}

/// Reads the `playable` part alone, with `asked` resolved against the part's own length.
async fn read_copy(
    streams: &FileStreams,
    recorded: &RecordedRendition,
    asked: Option<ByteRange>,
) -> Result<PreviewMedia, AgentFileError> {
    let key = streams.keys.for_read(&recorded.chain).await?;
    let part = pack_part((streams, &key), recorded, PLAYABLE_PART)
        .await?
        .ok_or(StorageError::Corrupt)?;
    let media_type = allowed_type(&part, &PLAYABLE_MEDIA_TYPES)?;
    let size = part.range.end - part.range.start;
    let range = asked.and_then(|asked| asked.resolve(size));
    // Always a range: the whole pack would send its header and index as media.
    let stored = match &range {
        Some(range) => {
            let start = part.range.start.checked_add(range.start);
            let end = part.range.start.checked_add(range.end);
            let (start, end) = start.zip(end).ok_or(StorageError::Corrupt)?;
            start..end
        }
        None => part.range,
    };
    Ok(PreviewMedia::builder()
        .media_type(media_type)
        .size(size)
        .range(range)
        .bytes(stored_range((streams, &key), recorded, stored).await?)
        .build())
}

async fn read_source(
    streams: &FileStreams,
    recorded: &RecordedRendition,
    (media_type, asked): (&'static str, Option<ByteRange>),
) -> Result<PreviewMedia, AgentFileError> {
    let key = streams.keys.for_read(&recorded.chain).await?;
    let range = asked.and_then(|asked| asked.resolve(recorded.size));
    let sealed = sealed_len(recorded.size);
    let bytes = content_bytes(streams, &key, &recorded.location, sealed, range.clone()).await?;
    Ok(PreviewMedia::builder()
        .media_type(media_type)
        .size(recorded.size)
        .range(range)
        .bytes(bytes)
        .build())
}

async fn stored_range(
    (streams, key): (&FileStreams, &ScopeKey),
    recorded: &RecordedRendition,
    range: Range<u64>,
) -> Result<ByteStream<'static>, AgentFileError> {
    let sealed = sealed_len(recorded.size);
    content_bytes(streams, key, &recorded.location, sealed, Some(range)).await
}

/// The named part of a pack, as its index places it, or `None` if the pack holds no such part.
async fn pack_part(
    (streams, key): (&FileStreams, &ScopeKey),
    recorded: &RecordedRendition,
    name: &str,
) -> Result<Option<PackRange>, AgentFileError> {
    let first = recorded.size.min(FRAME_LEN as u64);
    let prefix = stored_range((streams, key), recorded, 0..first).await?;
    let prefix = collect_stream(prefix, FRAME_LEN).await?;
    let corrupt = || AgentFileError::from(StorageError::Corrupt);
    let index = match read_pack_index(&prefix) {
        Ok(PackPrefix::Index(index)) => index,
        // A pack of many pages has an index longer than one frame.
        Ok(PackPrefix::NeedsMore(needed)) if needed <= recorded.size => {
            let capacity = usize::try_from(needed).map_err(|_| corrupt())?;
            let prefix = collect_stream(
                stored_range((streams, key), recorded, 0..needed).await?,
                capacity,
            )
            .await?;
            let Ok(PackPrefix::Index(index)) = read_pack_index(&prefix) else {
                return Err(corrupt());
            };
            index
        }
        _ => return Err(corrupt()),
    };
    if index.size != recorded.size {
        return Err(corrupt());
    }
    Ok(index.parts.into_iter().find(|entry| entry.name == name))
}

/// The part's type among `allowed`: the pack is untrusted, so no other type it names is ever sent.
fn allowed_type(
    part: &PackRange,
    allowed: &[&'static str],
) -> Result<&'static str, AgentFileError> {
    let found = allowed.iter().find(|allowed| **allowed == part.media_type);
    Ok(found.copied().ok_or(StorageError::Corrupt)?)
}

fn recorded_rendition(
    found: &Found,
    settings: &LibrarySettings,
    jobs: &[render_job::Model],
    kind: RenditionKind,
) -> Result<RecordedRendition, PreviewError> {
    let scanned = found.row.scanned == Some(true);
    let sizes = (found.size, settings.core.files.largest_preview);
    let file_kind = match plan(&found.name, sizes, &settings.preview_kinds, scanned) {
        Planned::Jobs(file_kind, kinds) if kinds.contains(&kind) => file_kind,
        _ => return Err(AgentFileError::NotFound.into()),
    };
    let rendition = rendition_state(kind, file_kind, jobs)?;
    if rendition.state != RenditionState::Recorded.preview_state() {
        return Err(PreviewError::NotReady {
            state: rendition.state,
            reason: rendition.reason,
        });
    }
    let row = jobs
        .iter()
        .find(|row| row.rendition_kind == rendition.kind)
        .ok_or_else(|| anyhow::Error::from(StorageError::Corrupt))?;
    let location = row
        .location
        .as_deref()
        .map(|location| object_location(location, ObjectKind::Renditions))
        .transpose()?
        .flatten();
    let size = row.rendition_size.and_then(|size| u64::try_from(size).ok());
    let (Some(location), Some(size)) = (location, size) else {
        return Err(anyhow::Error::from(StorageError::Corrupt).into());
    };
    let chain = scope_chain(&found.row)?;
    Ok(RecordedRendition {
        location,
        size,
        chain,
    })
}

/// Reads the JSON part `name` of a recorded rendition's pack.
async fn read_json_part<T: DeserializeOwned>(
    streams: &FileStreams,
    recorded: RecordedRendition,
    kind: RenditionKind,
    name: &str,
) -> Result<T, PreviewError> {
    let bytes = rendition_bytes(streams, &recorded, kind)
        .await
        .map_err(gone_since_read)?;
    let corrupt = || anyhow::Error::from(StorageError::Corrupt);
    let part = read_pack(&bytes)
        .map_err(|_| corrupt())?
        .into_iter()
        .find(|part| part.name == name)
        .ok_or_else(corrupt)?;
    Ok(serde_json::from_slice(part.bytes).map_err(|_| corrupt())?)
}

// A removal since the read's snapshot takes the key or the object with it.
pub(super) fn gone_since_read(error: AgentFileError) -> AgentFileError {
    match error {
        AgentFileError::Storage(StorageError::ScopeErased(_) | StorageError::NotFound)
        | AgentFileError::VersionDeleted { .. } => AgentFileError::NotFound,
        error => error,
    }
}

async fn rendition_bytes(
    streams: &FileStreams,
    recorded: &RecordedRendition,
    kind: RenditionKind,
) -> Result<Vec<u8>, AgentFileError> {
    if recorded.size > kind.bound_limit() {
        return Err(StorageError::Corrupt.into());
    }
    let key = streams.keys.for_read(&recorded.chain).await?;
    let sealed = sealed_len(recorded.size);
    let bytes = content_bytes(streams, &key, &recorded.location, sealed, None).await?;
    collect_stream(bytes, usize::try_from(recorded.size).unwrap_or_default()).await
}

async fn preview_version(
    tx: &DatabaseTransaction,
    parent: &file::Model,
    selected: &str,
) -> Result<version::Model, AgentFileError> {
    let row = if let Ok(number) = selected.parse::<i64>() {
        if number <= 0 || number.to_string() != selected {
            return Err(AgentFileError::NotFound);
        }
        resolve_file_version(tx, parent, Some(number)).await?
    } else if let Some(id) = stored_id(selected) {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .by_id(id, false)
            .await?
    } else {
        return Err(AgentFileError::NotFound);
    };
    row.filter(|row| {
        row.file_id == parent.id && row.completed_at.is_some() && row.erased_at.is_none()
    })
    .ok_or(AgentFileError::NotFound)
}

fn rendition_state(
    kind: RenditionKind,
    file_kind: PreviewFileKind,
    rows: &[render_job::Model],
) -> Result<FileRendition, anyhow::Error> {
    let row = rows
        .iter()
        .find(|row| row.rendition_kind == rendition_name(kind));
    let state = match row {
        Some(row) => {
            if PreviewFileKind::parse(&row.file_kind) != Some(file_kind) {
                return Err(StorageError::Corrupt.into());
            }
            RenditionState::parse(&row.state).ok_or(StorageError::Corrupt)?
        }
        None => RenditionState::Pending,
    };
    let parts = match (state, row) {
        (RenditionState::Recorded, Some(row)) => row
            .parts
            .and_then(|parts| u32::try_from(parts).ok())
            .ok_or(StorageError::Corrupt)?,
        _ => 0,
    };
    Ok(FileRendition {
        kind: rendition_name(kind),
        state: state.preview_state(),
        reason: row.and_then(|row| row.reason.clone()),
        parts,
    })
}

pub(super) fn file_preview(
    row: &version::Model,
    name: &str,
    size: u64,
    settings: &LibrarySettings,
    jobs: &[render_job::Model],
) -> Result<FilePreview, anyhow::Error> {
    let mut preview = FilePreview {
        version_id: row.id,
        state: "preparing",
        reason: None,
        detail: None,
        renditions: Vec::new(),
        facts: Facts::default(),
        changed_slides: None,
    };
    let largest = settings.core.files.largest_preview;
    let sizes = (size, largest);
    let scanned = row.scanned == Some(true);
    match plan(name, sizes, &settings.preview_kinds, scanned) {
        Planned::Failed(reason) => {
            preview.state = "failed";
            preview.reason = Some(reason.code().into());
            preview.detail = Some(reason.detail(size, largest));
        }
        Planned::Jobs(kind, kinds) => {
            preview.renditions = kinds
                .iter()
                .map(|&rendition| rendition_state(rendition, kind, jobs))
                .collect::<Result<_, _>>()?;
            preview.facts = preview_facts(&kinds, jobs)?;
            let counted = || {
                let renditions = preview.renditions.iter();
                renditions.filter(|rendition| counts_in_version_state(kind, rendition))
            };
            if let Some(failed) = counted().find(|rendition| rendition.state == "failed") {
                preview.state = "failed";
                preview.reason.clone_from(&failed.reason);
                if let Some(code) = &failed.reason {
                    let reason = Reason::parse(code).ok_or(StorageError::Corrupt)?;
                    preview.detail = Some(reason.detail(size, largest));
                }
            } else if counted().all(|rendition| rendition.state == "ready") {
                preview.state = "ready";
            }
        }
    }
    Ok(preview)
}

/// A page's `scriptless` and a video's `playable` count only for the viewers they serve.
fn counts_in_version_state(file_kind: PreviewFileKind, rendition: &FileRendition) -> bool {
    !matches!(
        (file_kind, rendition.kind),
        (PreviewFileKind::Page, "scriptless") | (PreviewFileKind::Video, "playable")
    )
}

fn preview_facts(
    kinds: &[RenditionKind],
    rows: &[render_job::Model],
) -> Result<Facts, anyhow::Error> {
    kinds.iter().try_fold(Facts::default(), |acc, &kind| {
        let Some(row) = rows
            .iter()
            .find(|row| row.rendition_kind == rendition_name(kind))
        else {
            return Ok(acc);
        };
        if row.state != RenditionState::Recorded.as_str() {
            return Ok(acc);
        }
        let value = row.facts.as_ref().ok_or(StorageError::Corrupt)?;
        let facts: Facts =
            serde_json::from_value(value.clone()).map_err(|_| StorageError::Corrupt)?;
        Ok(acc.or(facts))
    })
}
