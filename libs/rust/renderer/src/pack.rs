use serde::{Deserialize, Serialize};
use serde_json::Error as JsonError;
use thiserror::Error;
use typed_builder::TypedBuilder;

#[cfg(feature = "sidecar")]
use crate::convert::{ConvertError, failed};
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
    #[error("the pack index extends past the input")]
    IndexBounds,
    #[error("a part extends past the pack's payload")]
    PartBounds,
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

#[cfg(feature = "sidecar")]
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Pack {
    parts: Vec<(String, &'static str, Vec<u8>)>,
}

#[cfg(feature = "sidecar")]
impl Pack {
    pub(crate) fn part(
        &mut self,
        name: impl Into<String>,
        media_type: &'static str,
        bytes: Vec<u8>,
    ) {
        self.parts.push((name.into(), media_type, bytes));
    }

    /// The parts' bytes alone. The finished pack adds its header and index.
    pub(crate) fn byte_count(&self) -> usize {
        self.parts.iter().map(|(_, _, bytes)| bytes.len()).sum()
    }
}

#[cfg(feature = "sidecar")]
pub(crate) fn write_pack(pack: Pack) -> Result<Vec<u8>, ConvertError> {
    let size_error = || failed("the pack is too large to write");
    let mut offset = 0_usize;
    let mut entries = Vec::with_capacity(pack.parts.len());
    let mut payloads = Vec::with_capacity(pack.parts.len());
    for (name, media_type, bytes) in pack.parts {
        let length = bytes.len();
        entries.push(
            IndexEntry::builder()
                .name(name)
                .media_type(media_type)
                .offset(offset)
                .length(length)
                .build(),
        );
        offset = offset.checked_add(length).ok_or_else(size_error)?;
        payloads.push(bytes);
    }
    let index = serde_json::to_vec(&Index::builder().parts(entries).build()).map_err(failed)?;
    let index_length = u32::try_from(index.len()).map_err(failed)?;
    let capacity = (MAGIC.len() + LENGTH_BYTES)
        .checked_add(index.len())
        .and_then(|length| length.checked_add(offset))
        .ok_or_else(size_error)?;
    let mut packed = Vec::new();
    packed.try_reserve_exact(capacity).map_err(failed)?;
    packed.extend_from_slice(MAGIC);
    packed.extend_from_slice(&index_length.to_be_bytes());
    packed.extend_from_slice(&index);
    for bytes in payloads {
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

const LENGTH_BYTES: usize = size_of::<u32>();
const MAGIC: &[u8; 4] = b"LBRN";

#[cfg(test)]
mod tests {
    use super::{Pack, read_pack, write_pack};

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
    }

    fn fixture(index: &[u8], payload: &[u8]) -> Vec<u8> {
        let length = u32::try_from(index.len()).expect("the fixture uses a short index");
        [b"LBRN", length.to_be_bytes().as_slice(), index, payload].concat()
    }
}
