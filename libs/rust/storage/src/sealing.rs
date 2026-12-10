use std::ops::Range;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::rand;
use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use typed_builder::TypedBuilder;
use zeroize::Zeroizing;

use crate::keys::{KEY_LEN, TAG_LEN, cipher, framed, storage_error};
use crate::{ByteStream, Location, ScopeKey, StorageError};

pub const FRAME_LEN: usize = 64 * 1024;

/// A validated object header shared by every part of one object.
#[derive(Clone, Debug)]
pub struct ObjectHeader([u8; HEADER_LEN]);

/// The plaintext offset and declared length of a part's object.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PartBounds {
    pub offset: u64,
    pub object_len: u64,
}

/// One sealed part and the SHA-256 fingerprint of its sealed bytes.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SealedPart {
    pub bytes: Bytes,
    pub plain_len: u64,
    pub fingerprint: [u8; 32],
}

/// A checked plaintext range and the header and frame reads needed to open it.
#[derive(Clone, Debug)]
pub struct SealedRange {
    /// Read these bytes first for the per-object salt.
    pub header: Range<u64>,
    /// The half-open sealed byte range containing only the needed frames.
    pub frames: Range<u64>,
    /// Plaintext bytes to skip at the start of the first opened frame.
    pub skip: u64,
    /// Plaintext bytes to return after skipping.
    pub take: u64,
    key: ScopeKey,
    location: Location,
    layout: Layout,
    first: u64,
    end: u64,
}

impl ObjectHeader {
    pub fn new() -> Result<Self, StorageError> {
        let mut bytes = [0; HEADER_LEN];
        bytes[..MAGIC.len()].copy_from_slice(MAGIC);
        rand::fill(&mut bytes[MAGIC.len()..]).map_err(|error| StorageError::Other(error.into()))?;
        Ok(Self(bytes))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StorageError> {
        let bytes: [u8; HEADER_LEN] = bytes.try_into().map_err(|_| StorageError::Corrupt)?;
        if &bytes[..MAGIC.len()] != MAGIC {
            return Err(StorageError::Corrupt);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl SealedRange {
    /// Header and frame streams must have exactly the requested lengths.
    pub fn open<'a>(&self, header: Bytes, frames: ByteStream<'a>) -> ByteStream<'a> {
        let range = self.clone();
        stream::once(async move { range.opener(&header, Reader::new(frames)) })
            .map_ok(|state| stream::try_unfold(state, OpenState::next))
            .try_flatten()
            .boxed()
    }

    fn opener<'a>(&self, header: &[u8], reader: Reader<'a>) -> Result<OpenState<'a>, StorageError> {
        Ok::<_, StorageError>(OpenState {
            reader,
            cipher: object_cipher(&self.key, &self.location, header)?,
            location: self.location.clone(),
            layout: self.layout.clone(),
            index: self.first,
            end: self.end,
            skip: self.skip,
            take: self.take,
        })
    }
}

/// Includes the header and one authenticated empty frame for an empty object; saturates on overflow.
pub fn sealed_len(plain_len: u64) -> u64 {
    let frames = plain_len.div_ceil(FRAME_LEN as u64).max(1);
    plain_len
        .saturating_add(frames.saturating_mul(TAG_LEN as u64))
        .saturating_add(HEADER_LEN as u64)
}

/// Seals in 64 KiB frames with a random per-object salt and location-bound authentication.
pub fn seal<'a>(key: &ScopeKey, location: &Location, plain: ByteStream<'a>) -> ByteStream<'a> {
    let state = SealState {
        reader: Reader::new(plain),
        key: key.clone(),
        location: location.clone(),
        cipher: None,
        index: 0,
        end: None,
        done: false,
    };
    stream::try_unfold(state, SealState::next).boxed()
}

/// Seals whole frames from an aligned offset; only the declared final frame is marked last.
/// InvalidRange refuses an unaligned offset, a short partial frame or bytes past object_len.
pub async fn seal_part(
    key: &ScopeKey,
    location: &Location,
    header: &ObjectHeader,
    bounds: PartBounds,
    plain: ByteStream<'_>,
) -> Result<SealedPart, StorageError> {
    let invalid = || StorageError::InvalidRange {
        range: bounds.offset..bounds.object_len,
        plain_len: bounds.object_len,
    };
    if !bounds.offset.is_multiple_of(FRAME_LEN as u64) || bounds.offset > bounds.object_len {
        return Err(invalid());
    }
    let state = SealState {
        reader: Reader::new(plain),
        key: key.clone(),
        location: location.clone(),
        cipher: Some(object_cipher(key, location, header.as_bytes())?),
        index: bounds.offset / FRAME_LEN as u64,
        end: Some(bounds.object_len),
        done: false,
    };
    let mut frames = stream::try_unfold(state, SealState::next).boxed();
    let mut bytes = Vec::new();
    if bounds.offset == 0 {
        bytes.extend_from_slice(header.as_bytes());
    }
    let mut plain_len = 0;
    while let Some(frame) = frames.try_next().await? {
        plain_len += frame.len() as u64 - TAG_LEN as u64;
        bytes.extend_from_slice(&frame);
    }
    let end = bounds.offset.checked_add(plain_len).ok_or_else(invalid)?;
    if end > bounds.object_len
        || (plain_len == 0 && bounds.object_len != 0)
        || (end < bounds.object_len && !plain_len.is_multiple_of(FRAME_LEN as u64))
    {
        return Err(invalid());
    }
    let fingerprint = digest(&SHA256, &bytes)
        .as_ref()
        .try_into()
        .map_err(|_| StorageError::Corrupt)?;
    Ok(SealedPart {
        bytes: bytes.into(),
        plain_len,
        fingerprint,
    })
}

/// Refuses missing, trailing, relocated or reordered bytes, including an unauthenticated last frame.
/// `sealed_len` includes the header and tags; the input must have exactly this length.
pub fn open<'a>(
    key: &ScopeKey,
    location: &Location,
    sealed_len: u64,
    sealed: ByteStream<'a>,
) -> ByteStream<'a> {
    let key = key.clone();
    let location = location.clone();
    stream::once(async move {
        let layout = Layout::new(sealed_len)?;
        let mut reader = Reader::new(sealed);
        let header = reader.exact(HEADER_LEN).await?;
        Ok::<_, StorageError>(OpenState {
            cipher: object_cipher(&key, &location, &header)?,
            reader,
            location,
            index: 0,
            end: layout.frames,
            skip: 0,
            take: layout.plain,
            layout,
        })
    })
    .map_ok(|state| stream::try_unfold(state, OpenState::next))
    .try_flatten()
    .boxed()
}

/// Returns two sealed reads; only the frames covering the checked plaintext range are decrypted.
/// `sealed_len` includes the header and tags; invalid plaintext ranges return `InvalidRange`.
pub fn open_range(
    key: &ScopeKey,
    location: &Location,
    sealed_len: u64,
    plain: Range<u64>,
) -> Result<SealedRange, StorageError> {
    let layout = Layout::new(sealed_len)?;
    if plain.start > plain.end || plain.end > layout.plain {
        return Err(StorageError::InvalidRange {
            range: plain,
            plain_len: layout.plain,
        });
    }
    let first = plain.start / FRAME_LEN as u64;
    let end = if plain.is_empty() {
        first
    } else {
        plain.end.div_ceil(FRAME_LEN as u64)
    };
    let frame_start = HEADER_LEN as u64 + first * SEALED_FRAME_LEN as u64;
    let frame_end = (HEADER_LEN as u64)
        .saturating_add(end.saturating_mul(SEALED_FRAME_LEN as u64))
        .min(sealed_len);
    Ok(SealedRange {
        header: 0..HEADER_LEN as u64,
        frames: frame_start..frame_end,
        skip: plain.start % FRAME_LEN as u64,
        take: plain.end - plain.start,
        key: key.clone(),
        location: location.clone(),
        layout,
        first,
        end,
    })
}

const HEADER_LEN: usize = 37;
const MAGIC: &[u8; 5] = b"LBSE\x01";
const OBJECT_KEY_LABEL: &[u8] = b"lorebay.object.v1";
const SEALED_FRAME_LEN: usize = FRAME_LEN + TAG_LEN;

#[derive(Clone, Debug)]
struct Layout {
    frames: u64,
    plain: u64,
}

struct OpenState<'a> {
    reader: Reader<'a>,
    cipher: LessSafeKey,
    location: Location,
    layout: Layout,
    index: u64,
    end: u64,
    skip: u64,
    take: u64,
}

struct Reader<'a> {
    stream: ByteStream<'a>,
    chunk: Bytes,
}

struct SealState<'a> {
    reader: Reader<'a>,
    key: ScopeKey,
    location: Location,
    cipher: Option<LessSafeKey>,
    index: u64,
    end: Option<u64>,
    done: bool,
}

impl Layout {
    fn new(length: u64) -> Result<Self, StorageError> {
        let payload = length
            .checked_sub(HEADER_LEN as u64)
            .ok_or(StorageError::Corrupt)?;
        let frames = payload.div_ceil(SEALED_FRAME_LEN as u64);
        let plain = payload
            .checked_sub(frames * TAG_LEN as u64)
            .ok_or(StorageError::Corrupt)?;
        if frames == 0 || sealed_len(plain) != length {
            return Err(StorageError::Corrupt);
        }
        Ok(Self { frames, plain })
    }
}

impl<'a> OpenState<'a> {
    async fn next(mut self) -> Result<Option<(Bytes, Self)>, StorageError> {
        if self.index == self.end {
            if self.take != 0 || !self.reader.take(1).await?.is_empty() {
                return Err(StorageError::Corrupt);
            }
            return Ok(None);
        }
        let last = self.index + 1 == self.layout.frames;
        let len = if last {
            (self.layout.plain - self.index * FRAME_LEN as u64) as usize
        } else {
            FRAME_LEN
        };
        let mut bytes = self.reader.exact(len + TAG_LEN).await?;
        let aad = frame_aad(&self.location, self.index, last)?;
        let plain_len = self
            .cipher
            .open_in_place(nonce(self.index), Aad::from(aad), &mut bytes)
            .map_err(|_| StorageError::Corrupt)?
            .len();
        bytes.truncate(plain_len);
        let skip = self.skip as usize;
        let take = plain_len
            .checked_sub(skip)
            .ok_or(StorageError::Corrupt)?
            .min(self.take as usize);
        let chunk = Bytes::from(bytes).slice(skip..skip + take);
        self.skip = 0;
        self.take -= take as u64;
        self.index += 1;
        if self.index == self.end && !self.reader.take(1).await?.is_empty() {
            return Err(StorageError::Corrupt);
        }
        Ok(Some((chunk, self)))
    }
}

impl<'a> Reader<'a> {
    fn new(stream: ByteStream<'a>) -> Self {
        Self {
            stream,
            chunk: Bytes::new(),
        }
    }

    async fn has_more(&mut self) -> Result<bool, StorageError> {
        while self.chunk.is_empty() {
            let Some(chunk) = self.stream.next().await else {
                return Ok(false);
            };
            self.chunk = chunk?;
        }
        Ok(true)
    }

    async fn take(&mut self, len: usize) -> Result<Vec<u8>, StorageError> {
        let mut bytes = Vec::with_capacity(len + TAG_LEN);
        while bytes.len() < len {
            if !self.has_more().await? {
                break;
            }
            let take = (len - bytes.len()).min(self.chunk.len());
            bytes.extend_from_slice(&self.chunk.split_to(take));
        }
        Ok(bytes)
    }

    async fn exact(&mut self, len: usize) -> Result<Vec<u8>, StorageError> {
        let bytes = self.take(len).await?;
        if bytes.len() != len {
            return Err(StorageError::Corrupt);
        }
        Ok(bytes)
    }
}

impl<'a> SealState<'a> {
    async fn next(mut self) -> Result<Option<(Bytes, Self)>, StorageError> {
        if self.done {
            return Ok(None);
        }
        if self.cipher.is_none() {
            let header = ObjectHeader::new()?;
            self.cipher = Some(object_cipher(&self.key, &self.location, header.as_bytes())?);
            return Ok(Some((Bytes::copy_from_slice(header.as_bytes()), self)));
        }
        let mut bytes = self.reader.take(FRAME_LEN).await?;
        if bytes.is_empty() && self.end.is_some_and(|end| end != 0) {
            return Ok(None);
        }
        let last = match self.end {
            Some(end) => {
                let position = self.index * FRAME_LEN as u64 + bytes.len() as u64;
                if position > end || (position < end && bytes.len() != FRAME_LEN) {
                    return Err(StorageError::InvalidRange {
                        range: self.index * FRAME_LEN as u64..position,
                        plain_len: end,
                    });
                }
                position == end
            }
            None => !self.reader.has_more().await?,
        };
        let aad = frame_aad(&self.location, self.index, last)?;
        self.cipher
            .as_ref()
            .ok_or(StorageError::Corrupt)?
            .seal_in_place_append_tag(nonce(self.index), Aad::from(aad), &mut bytes)
            .map_err(|_| StorageError::Corrupt)?;
        self.index = self.index.checked_add(1).ok_or(StorageError::Corrupt)?;
        if last && self.end.is_some() && self.reader.has_more().await? {
            return Err(StorageError::InvalidRange {
                range: 0..self.end.unwrap_or(0).saturating_add(1),
                plain_len: self.end.unwrap_or(0),
            });
        }
        self.done = last;
        Ok(Some((Bytes::from(bytes), self)))
    }
}

fn object_cipher(
    key: &ScopeKey,
    location: &Location,
    header: &[u8],
) -> Result<LessSafeKey, StorageError> {
    if header.len() != HEADER_LEN || &header[..MAGIC.len()] != MAGIC {
        return Err(StorageError::Corrupt);
    }
    let salt = Salt::new(HKDF_SHA256, &header[MAGIC.len()..]);
    let prk = salt.extract(key.0.expose());
    let location = framed(location.as_str().as_bytes()).map_err(storage_error)?;
    let info = [OBJECT_KEY_LABEL, location.as_slice()];
    let mut derived = Zeroizing::new([0; KEY_LEN]);
    prk.expand(&info, &AES_256_GCM)
        .map_err(|_| StorageError::Corrupt)?
        .fill(derived.as_mut())
        .map_err(|_| StorageError::Corrupt)?;
    cipher(derived.as_ref()).map_err(|_| StorageError::Corrupt)
}

fn frame_aad(location: &Location, index: u64, last: bool) -> Result<Vec<u8>, StorageError> {
    let mut aad = framed(location.as_str().as_bytes()).map_err(storage_error)?;
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(last));
    Ok(aad)
}

fn nonce(index: u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[4..].copy_from_slice(&index.to_be_bytes());
    Nonce::assume_unique_for_key(bytes)
}
