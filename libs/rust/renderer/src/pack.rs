use std::ops::Range;

use serde::de::Error as _;
use serde::{Deserialize, Serialize};
use serde_json::Error as JsonError;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::wire::{JsonObject, deserialize_objects};

/// A part named by the pack's index, borrowing its bytes from the pack.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PackPart<'a> {
    pub name: String,
    pub media_type: String,
    pub bytes: &'a [u8],
}

#[derive(Debug, Error)]
pub enum PackError {
    #[error("the pack header is invalid or truncated")]
    Header,
    #[error(transparent)]
    Index(#[from] JsonError),
    #[error("the pack index passes the input or its size limit")]
    IndexBounds,
    #[error("a part extends past the pack's payload")]
    PartBounds,
    #[error("the pack is too large to write")]
    TooLarge,
}

/// Reads the pack's parts in index order, checking their ranges before borrowing the bytes.
pub fn read_pack(input: &[u8]) -> Result<Vec<PackPart<'_>>, PackError> {
    let tail = input.strip_prefix(MAGIC).ok_or(PackError::Header)?;
    let (length, tail) = tail
        .split_at_checked(LENGTH_BYTES)
        .ok_or(PackError::Header)?;
    let length = u32::from_be_bytes(length.try_into().map_err(|_| PackError::Header)?);
    let length = usize::try_from(length).map_err(|_| PackError::IndexBounds)?;
    let (index, payload) = tail
        .split_at_checked(length)
        .ok_or(PackError::IndexBounds)?;
    let JsonObject(index): JsonObject<Index> = serde_json::from_slice(index)?;
    index
        .parts
        .into_iter()
        .map(|entry| read_part(payload, entry))
        .collect()
}

/// A part's place in its pack, in bytes from the pack's start.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PackRange {
    pub name: String,
    pub media_type: String,
    pub range: Range<u64>,
}

/// A pack's parts in index order, and the size in bytes of the whole pack they end.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PackIndex {
    pub parts: Vec<PackRange>,
    pub size: u64,
}

/// What a pack's first bytes tell of its index.
#[derive(Clone, Debug)]
pub enum PackPrefix {
    Index(PackIndex),
    /// The index ends further on: give this many bytes from the pack's start.
    NeedsMore(u64),
}

/// Reads a pack's index from its first bytes, without the parts' bytes.
///
/// Refuses a wrong header, an index over 1 MiB or without parts, and ranges that overflow.
pub fn read_pack_index(prefix: &[u8]) -> Result<PackPrefix, PackError> {
    let Some((header, tail)) = prefix.split_at_checked(HEADER_BYTES) else {
        return Ok(PackPrefix::NeedsMore(HEADER_BYTES as u64));
    };
    let length = header.strip_prefix(MAGIC).ok_or(PackError::Header)?;
    let length = u32::from_be_bytes(length.try_into().map_err(|_| PackError::Header)?);
    let length = usize::try_from(length).map_err(|_| PackError::IndexBounds)?;
    if length > INDEX_LIMIT {
        return Err(PackError::IndexBounds);
    }
    let start = (HEADER_BYTES + length) as u64;
    let Some(index) = tail.get(..length) else {
        return Ok(PackPrefix::NeedsMore(start));
    };
    let JsonObject(index): JsonObject<Index> = serde_json::from_slice(index)?;
    if index.parts.is_empty() {
        return Err(JsonError::custom("the pack index names no parts").into());
    }
    let parts = index
        .parts
        .into_iter()
        .map(|entry| place_part(start, entry))
        .collect::<Result<Vec<_>, _>>()?;
    let size = parts
        .iter()
        .fold(start, |size, part| size.max(part.range.end));
    Ok(PackPrefix::Index(
        PackIndex::builder().parts(parts).size(size).build(),
    ))
}

/// The parts of a pack to write, in index order.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Pack {
    parts: Vec<(String, &'static str, Vec<u8>)>,
}

impl Pack {
    pub fn part(&mut self, name: impl Into<String>, media_type: &'static str, bytes: Vec<u8>) {
        self.parts.push((name.into(), media_type, bytes));
    }

    /// The parts' bytes alone. The finished pack adds its header and index.
    #[cfg(feature = "sidecar")]
    pub(crate) fn byte_count(&self) -> usize {
        self.parts.iter().map(|(_, _, bytes)| bytes.len()).sum()
    }

    /// Removes the last part added, if any.
    #[cfg(feature = "sidecar")]
    pub(crate) fn pop_part(&mut self) {
        self.parts.pop();
    }

    /// The exact serialized pack size, including header and JSON index.
    #[cfg(feature = "sidecar")]
    pub(crate) fn encoded_len(&self) -> Result<usize, PackError> {
        let (index, offset) = encode_index(&self.parts)?;
        (MAGIC.len() + LENGTH_BYTES)
            .checked_add(index.len())
            .and_then(|length| length.checked_add(offset))
            .ok_or(PackError::TooLarge)
    }
}

fn encode_index(parts: &[(String, &'static str, Vec<u8>)]) -> Result<(Vec<u8>, usize), PackError> {
    let mut offset = 0_usize;
    let mut entries = Vec::with_capacity(parts.len());
    for (name, media_type, bytes) in parts {
        let length = bytes.len();
        entries.push(
            IndexEntry::builder()
                .name(name.clone())
                .media_type(*media_type)
                .offset(offset)
                .length(length)
                .build(),
        );
        offset = offset.checked_add(length).ok_or(PackError::TooLarge)?;
    }
    let index = serde_json::to_vec(&Index::builder().parts(entries).build())?;
    u32::try_from(index.len()).map_err(|_| PackError::TooLarge)?;
    Ok((index, offset))
}

pub fn write_pack(pack: Pack) -> Result<Vec<u8>, PackError> {
    let size_error = || PackError::TooLarge;
    let (index, offset) = encode_index(&pack.parts)?;
    let index_length = u32::try_from(index.len()).map_err(|_| size_error())?;
    let capacity = (MAGIC.len() + LENGTH_BYTES)
        .checked_add(index.len())
        .and_then(|length| length.checked_add(offset))
        .ok_or_else(size_error)?;
    let mut packed = Vec::new();
    packed
        .try_reserve_exact(capacity)
        .map_err(|_| size_error())?;
    packed.extend_from_slice(MAGIC);
    packed.extend_from_slice(&index_length.to_be_bytes());
    packed.extend_from_slice(&index);
    for (_, _, bytes) in pack.parts {
        packed.extend_from_slice(&bytes);
    }
    Ok(packed)
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Index {
    #[serde(deserialize_with = "deserialize_objects")]
    parts: Vec<IndexEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct IndexEntry {
    name: String,
    #[serde(rename = "type")]
    media_type: String,
    offset: usize,
    length: usize,
}

fn read_part(payload: &[u8], entry: IndexEntry) -> Result<PackPart<'_>, PackError> {
    let end = entry
        .offset
        .checked_add(entry.length)
        .ok_or(PackError::PartBounds)?;
    let bytes = payload
        .get(entry.offset..end)
        .ok_or(PackError::PartBounds)?;
    Ok(PackPart::builder()
        .name(entry.name)
        .media_type(entry.media_type)
        .bytes(bytes)
        .build())
}

fn place_part(payload: u64, entry: IndexEntry) -> Result<PackRange, PackError> {
    let place = |offset: usize| {
        u64::try_from(offset)
            .ok()
            .and_then(|offset| payload.checked_add(offset))
    };
    let end = entry.offset.checked_add(entry.length);
    let (Some(start), Some(end)) = (place(entry.offset), end.and_then(place)) else {
        return Err(PackError::PartBounds);
    };
    Ok(PackRange::builder()
        .name(entry.name)
        .media_type(entry.media_type)
        .range(start..end)
        .build())
}

const HEADER_BYTES: usize = MAGIC.len() + LENGTH_BYTES;
const INDEX_LIMIT: usize = 1_048_576;
const LENGTH_BYTES: usize = size_of::<u32>();
const MAGIC: &[u8; 4] = b"LBRN";

#[cfg(test)]
mod tests {
    use super::{Pack, PackPrefix, read_pack, read_pack_index, write_pack};

    #[test]
    fn pack_round_trips_parts_and_refuses_malformed_ranges() {
        let empty = ("empty", "application/octet-stream", b"".as_slice());
        let still = ("960", "image/png", b"abc".as_slice());
        let strip = ("2/strip", "image/jpeg", b"\x00\xff".as_slice());
        let empty_tail = ("empty-tail", "application/octet-stream", b"".as_slice());
        let round_trips: [&[_]; 4] = [&[], &[empty], &[still], &[still, empty, strip, empty_tail]];
        for parts in round_trips {
            let mut pack = Pack::default();
            for &(name, media_type, bytes) in parts {
                pack.part(name, media_type, bytes.to_vec());
            }
            let packed = write_pack(pack).expect("valid parts form a pack");
            let read = read_pack(&packed).expect("written packs are readable");
            let actual: Vec<_> = read
                .iter()
                .map(|part| (part.name.as_str(), part.media_type.as_str(), part.bytes))
                .collect();
            assert_eq!(
                actual, parts,
                "the index preserves part order and byte boundaries"
            );
        }

        let index = br#"{"parts":[{"name":"240","type":"image/png","offset":0,"length":3}]}"#;
        let valid = fixture(index, b"xyz");
        let decoded = read_pack(&valid).expect("the wire index's offsets follow its JSON");
        assert_eq!(
            decoded[0].bytes, b"xyz",
            "offset zero starts at the payload"
        );

        for array_index in [
            b"[[]]".as_slice(),
            br#"{"parts":[["240","image/png",0,3]]}"#,
        ] {
            assert!(
                read_pack(&fixture(array_index, b"xyz")).is_err(),
                "the index and its parts use named members"
            );
        }

        let bad_offset = fixture(
            br#"{"parts":[{"name":"bad","type":"image/png","offset":4,"length":0}]}"#,
            b"xyz",
        );
        let overflow = fixture(
            br#"{"parts":[{"name":"bad","type":"image/png","offset":1,"length":18446744073709551615}]}"#,
            b"xyz",
        );
        for malformed in [
            &valid[..valid.len() - 1],
            &valid[..7],
            &valid[..8],
            b"BAD!\0\0\0\0",
            &fixture(b"{", b""),
            &bad_offset,
            &overflow,
        ] {
            assert!(
                read_pack(malformed).is_err(),
                "each declared range must fit the input"
            );
        }
        index_alone_places_parts_and_refuses_bad_prefixes();
    }

    fn index_alone_places_parts_and_refuses_bad_prefixes() {
        let index = br#"{"parts":[{"name":"b","type":"image/png","offset":3,"length":2},{"name":"a","type":"image/jpeg","offset":0,"length":3}]}"#;
        let start = 8 + index.len() as u64;
        let prefix = fixture(index, b"");
        let PackPrefix::Index(read) = read_pack_index(&prefix).expect("the index is whole") else {
            panic!("the whole index needs no more bytes");
        };
        let placed: Vec<_> = read
            .parts
            .iter()
            .map(|part| {
                (
                    part.name.as_str(),
                    part.media_type.as_str(),
                    part.range.clone(),
                )
            })
            .collect();
        assert_eq!(
            placed,
            [
                ("b", "image/png", start + 3..start + 5),
                ("a", "image/jpeg", start..start + 3),
            ]
        );
        assert_eq!(read.size, start + 5, "the largest end closes the pack");

        for (short, needed) in [(&prefix[..7], 8), (&prefix[..9], start)] {
            assert!(
                matches!(read_pack_index(short), Ok(PackPrefix::NeedsMore(bytes)) if bytes == needed)
            );
        }
        let overflow = br#"{"parts":[{"name":"a","type":"image/png","offset":1,"length":18446744073709551615}]}"#;
        let far = br#"{"parts":[{"name":"a","type":"image/png","offset":18446744073709551615,"length":0}]}"#;
        for refused in [
            b"BAD!\0\0\0\0".to_vec(),
            [b"LBRN".as_slice(), &1_048_577_u32.to_be_bytes()].concat(),
            fixture(br#"{"parts":[]}"#, b""),
            fixture(b"[[]]", b""),
            fixture(overflow, b""),
            fixture(far, b""),
        ] {
            assert!(read_pack_index(&refused).is_err(), "{refused:?}");
        }
    }

    fn fixture(index: &[u8], payload: &[u8]) -> Vec<u8> {
        let length = u32::try_from(index.len()).expect("the fixture uses a short index");
        [b"LBRN", length.to_be_bytes().as_slice(), index, payload].concat()
    }
}
