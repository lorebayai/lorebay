use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Serialize;
use typed_builder::TypedBuilder;
use zip::ZipArchive;

use crate::Facts;
use crate::convert::{ConvertError, Converted, failed};
use crate::cut::{Cut, CutUnit};
use crate::pack::{Pack, write_pack};
use crate::tool::{SCRATCH, TOOL_LIMIT, Tool, write_source};
use crate::wire::JSON;

/// Lists an archive's entries without extracting it, each path as the archive gives it.
pub(crate) fn listing(source: &[u8], extension: Option<&str>) -> Result<Converted, ConvertError> {
    let rows = list_rows(source, extension)?;
    if zip_locked(source) {
        return Err(ConvertError::PasswordProtected);
    }
    let listing = read_listing(&rows)?;
    let facts = Facts::builder().entries(listing.entries_total).build();
    let mut pack = Pack::default();
    pack.part(
        LISTING_PART,
        JSON,
        serde_json::to_vec(&listing).map_err(failed)?,
    );
    Ok(Converted::builder()
        .pack(write_pack(pack)?)
        .facts(facts)
        .build())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Listing {
    entries_total: u64,
    entries: Vec<ListedEntry>,
    cut: Option<Cut>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ListedEntry {
    path: String,
    size: u64,
    kind: EntryKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum EntryKind {
    File,
    Folder,
}

const BSDTAR: &str = "/usr/bin/bsdtar";
const COMMENT_LENGTH_FIELD: Range<usize> = 20..22;
const END_RECORD_LENGTH: usize = 22;
const END_RECORD_SIGNATURE: &[u8; 4] = b"PK\x05\x06";
const ESCAPES: [(u8, u8); 8] = [
    (b'\\', b'\\'),
    (b'a', 0x07),
    (b'b', 0x08),
    (b'f', 0x0c),
    (b'n', b'\n'),
    (b'r', b'\r'),
    (b't', b'\t'),
    (b'v', 0x0b),
];
const FIELD_COUNT: usize = 8;
const HARDLINK_SEPARATOR: &str = " link to ";
const KEPT_ENTRIES: usize = 5_000;
const KEPT_PATH_BYTES: usize = 1_000_000;
const LISTING_FILE: &str = "listing.txt";
const LISTING_PART: &str = "listing";
const LOCAL_HEADER_SIGNATURE: &[u8; 4] = b"PK\x03\x04";
// Word stems match bsdtar's messages in either case, such as "Passphrase required" and "header is encrypted".
const LOCK_SIGNS: [&str; 2] = ["assphrase", "ncrypt"];
const MAX_COMMENT_LENGTH: usize = 65_535;
const MODE_LENGTH: usize = 10;
const OCTAL_DIGITS: usize = 3;
const ROW_LIMIT: u64 = 1 << 20;
const SIZE_FIELD: usize = 4;
const SYMLINK_SEPARATOR: &str = " -> ";

/// Runs bsdtar's verbose listing into a scratch file, which never extracts an entry.
fn list_rows(source: &[u8], extension: Option<&str>) -> Result<PathBuf, ConvertError> {
    let source = write_source(source, extension)?;
    let rows = Path::new(SCRATCH).join(LISTING_FILE);
    let exit = Tool::new(BSDTAR)
        .args([
            OsStr::new("-tvf"),
            source.as_os_str(),
            OsStr::new("--numeric-owner"),
        ])
        .env("LC_ALL", "C.UTF-8")
        .stdout_to(&rows)?
        .run(TOOL_LIMIT)?;
    if exit.success {
        return Ok(rows);
    }
    if LOCK_SIGNS.iter().any(|sign| exit.stderr.contains(sign)) {
        return Err(ConvertError::PasswordProtected);
    }
    Err(failed(exit.stderr))
}

/// bsdtar lists a zip's encrypted entries without a sign, so the central directory's flags decide.
fn zip_locked(source: &[u8]) -> bool {
    if !source_is_zip(source) {
        return false;
    }
    let Ok(mut archive) = ZipArchive::new(Cursor::new(source)) else {
        return false;
    };
    (0..archive.len()).any(|index| {
        archive
            .by_index_raw(index)
            .is_ok_and(|entry| entry.encrypted())
    })
}

/// A zip that starts the source, or whose end record ends it, is the source itself,
/// not one stored inside another archive, such as a tar's last member, which the zip crate also opens.
fn source_is_zip(source: &[u8]) -> bool {
    source.starts_with(LOCAL_HEADER_SIGNATURE) || end_record_ends_source(source)
}

fn end_record_ends_source(source: &[u8]) -> bool {
    let window = source
        .len()
        .saturating_sub(END_RECORD_LENGTH + MAX_COMMENT_LENGTH);
    (window..source.len())
        .rev()
        .any(|offset| source.get(offset..).is_some_and(record_ends_here))
}

fn record_ends_here(tail: &[u8]) -> bool {
    let comment_length = tail
        .get(COMMENT_LENGTH_FIELD)
        .and_then(|field| <[u8; 2]>::try_from(field).ok())
        .map(u16::from_le_bytes);
    tail.starts_with(END_RECORD_SIGNATURE)
        && comment_length
            .is_some_and(|length| tail.len() == END_RECORD_LENGTH + usize::from(length))
}

/// Counts every row, keeping entries until the first that passes the entry or path-byte cap.
fn read_listing(rows: &Path) -> Result<Listing, ConvertError> {
    let mut reader = BufReader::new(File::open(rows).map_err(failed)?);
    let mut row = Vec::new();
    let mut entries = Vec::new();
    let mut path_bytes = 0_usize;
    let mut total = 0_u64;
    let mut keeping = true;
    while next_row(&mut reader, &mut row)? {
        let entry = listing_line(&String::from_utf8_lossy(&row))
            .ok_or_else(|| failed("bsdtar wrote a row that is not a listing row"))?;
        total += 1;
        path_bytes = path_bytes.saturating_add(entry.path.len());
        // Once one entry is left out, none after it is kept, so a long path never lets shorter later ones in.
        keeping = keeping && entries.len() < KEPT_ENTRIES && path_bytes <= KEPT_PATH_BYTES;
        if keeping {
            entries.push(entry);
        }
    }
    let shown = u64::try_from(entries.len()).map_err(failed)?;
    let cut = (shown < total).then(|| {
        Cut::builder()
            .shown(shown)
            .total(total)
            .unit(CutUnit::Rows)
            .build()
    });
    Ok(Listing::builder()
        .entries_total(total)
        .entries(entries)
        .cut(cut)
        .build())
}

/// Reads the next row into `row` without its newline; false once the listing ends.
fn next_row(reader: &mut impl BufRead, row: &mut Vec<u8>) -> Result<bool, ConvertError> {
    row.clear();
    let read = reader
        .by_ref()
        .take(ROW_LIMIT)
        .read_until(b'\n', row)
        .map_err(failed)?;
    if read == 0 {
        return Ok(false);
    }
    // Only the newline goes, so a name's trailing spaces stay.
    if row.pop() != Some(b'\n') {
        return Err(failed("a listing row passes 1 MiB or has no end"));
    }
    Ok(true)
}

/// Reads one `bsdtar -tv` row: eight fields, one space, then the escaped name.
fn listing_line(line: &str) -> Option<ListedEntry> {
    let mut rest = line;
    let mut fields = Vec::with_capacity(FIELD_COUNT);
    while fields.len() < FIELD_COUNT {
        let (field, tail) = rest.trim_start_matches(' ').split_once(' ')?;
        rest = tail;
        // A device's major ends in a comma when its minor is a field of its own.
        if fields.len() == SIZE_FIELD && field.ends_with(',') {
            continue;
        }
        fields.push(field);
    }
    let [mode, links, _, _, size, _, _, _] = fields.as_slice() else {
        return None;
    };
    let mode_known =
        mode.len() == MODE_LENGTH || (mode.len() == MODE_LENGTH + 1 && mode.ends_with('+'));
    if !mode_known {
        return None;
    }
    let entry_type = mode.chars().next()?;
    let size: u64 = match entry_type {
        'b' | 'c' => 0,
        _ => size.parse().ok()?,
    };
    let name = match entry_type {
        'h' => own_name(rest, HARDLINK_SEPARATOR),
        'l' => own_name(rest, SYMLINK_SEPARATOR),
        // libarchive's cpio reader keeps a hardlink's regular file type; only its links count shows it.
        '-' if links.parse::<u64>().is_ok_and(|count| count > 1) => {
            own_name(rest, HARDLINK_SEPARATOR)
        }
        _ => rest,
    };
    let kind = if entry_type == 'd' {
        EntryKind::Folder
    } else {
        EntryKind::File
    };
    Some(
        ListedEntry::builder()
            .path(unescape(name))
            .size(size)
            .kind(kind)
            .build(),
    )
}

fn own_name<'a>(name: &'a str, separator: &str) -> &'a str {
    name.split_once(separator).map_or(name, |(own, _)| own)
}

/// Turns bsdtar's escapes back into the name's bytes, reading any that are not UTF-8 lossily.
fn unescape(name: &str) -> String {
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match escaped(rest) {
            Some((decoded, after)) => {
                bytes.push(decoded);
                rest = after;
            }
            None => bytes.push(byte),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn escaped(rest: &[u8]) -> Option<(u8, &[u8])> {
    let (&letter, tail) = rest.split_first()?;
    if let Some(&(_, byte)) = ESCAPES.iter().find(|(escape, _)| *escape == letter) {
        return Some((byte, tail));
    }
    let (digits, after) = rest.split_at_checked(OCTAL_DIGITS)?;
    if !digits.iter().all(|digit| (b'0'..=b'7').contains(digit)) {
        return None;
    }
    let octal = str::from_utf8(digits).ok()?;
    Some((u8::from_str_radix(octal, 8).ok()?, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (&'static str, Option<(&'static str, u64, EntryKind)>);

    const ROWS: [Row; 15] = [
        (
            "-rw-r--r--  0 0      0           5 Dec  5 23:39 d/a b.txt",
            Some(("d/a b.txt", 5, EntryKind::File)),
        ),
        (
            "drwxr-xr-x  0 0      0           0 Dec  5 23:39 d/",
            Some(("d/", 0, EntryKind::Folder)),
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  5 23:39 d/new\\nline=#.txt",
            Some(("d/new\nline=#.txt", 1, EntryKind::File)),
        ),
        (
            "-rw-------  0 0      0           1 Dec  5 23:40   lead space -> arrow.txt",
            Some(("  lead space -> arrow.txt", 1, EntryKind::File)),
        ),
        (
            "lrwxrwxrwx  0 0      0           0 Jan  1  1970 link -> target",
            Some(("link", 0, EntryKind::File)),
        ),
        (
            "hrw-r--r--  0 0      0           0 Jan  1  1970 copy link to orig",
            Some(("copy", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 0      0           3 Jan  1  1970 back\\\\slash\\303\\251",
            Some(("back\\slashé", 3, EntryKind::File)),
        ),
        (
            "crw-r--r--  0 0      0   4,    64 Jan  1  1970 dev/tty0",
            Some(("dev/tty0", 0, EntryKind::File)),
        ),
        (
            "crw-r--r--  0 0      0        4,64 Jan  1  1970 dev/tty0",
            Some(("dev/tty0", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--+ 0 0      0           0 Dec  6 00:39 aclf",
            Some(("aclf", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  2 65532  65532       0 Dec  6 02:10 h/a",
            Some(("h/a", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  2 65532  65532       4 Dec  6 02:10 h/b link to h/a",
            Some(("h/b", 4, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  6 02:10 x link to y",
            Some(("x link to y", 1, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 65532  65532       1 Dec  6 02:10 caf\\202.txt",
            Some(("caf\u{FFFD}.txt", 1, EntryKind::File)),
        ),
        ("not a listing row", None),
    ];

    #[test]
    fn listing_line_reads_bsdtar_rows() {
        for (line, expected) in ROWS {
            let parsed = listing_line(line).map(|entry| (entry.path, entry.size, entry.kind));
            assert_eq!(
                parsed,
                expected.map(|(path, size, kind)| (path.to_owned(), size, kind)),
                "{line}"
            );
        }
    }

    #[test]
    fn source_is_zip_detects_zip_by_header_or_final_end_record() {
        let record = [END_RECORD_SIGNATURE.as_slice(), &[0; 18]].concat();
        let commented = [
            END_RECORD_SIGNATURE.as_slice(),
            &[0; 16],
            &5_u16.to_le_bytes(),
            b"hello",
        ]
        .concat();
        let padded_zip = [LOCAL_HEADER_SIGNATURE.as_slice(), &record, &[0; 1_024]].concat();
        let self_extracting = [b"prefix".as_slice(), LOCAL_HEADER_SIGNATURE, &record].concat();
        let tar_like = [
            b"e.zip".as_slice(),
            &[0; 507],
            LOCAL_HEADER_SIGNATURE,
            &record,
            &[0; 1_024],
        ]
        .concat();
        let cases = [
            ("zip padded after its end record", padded_zip, true),
            (
                "self-extracting zip ending at its record",
                self_extracting,
                true,
            ),
            ("zip stored inside another archive", tar_like, false),
            ("bare record", record.clone(), true),
            ("comment reaching the end", commented, true),
            (
                "zero bytes after",
                [record.as_slice(), &[0; 1_024]].concat(),
                false,
            ),
            (
                "prefix before",
                [b"prefix".as_slice(), &record].concat(),
                true,
            ),
            ("too short", record[..12].to_vec(), false),
        ];
        for (case, source, expected) in cases {
            assert_eq!(source_is_zip(&source), expected, "{case}");
        }
    }
}
