use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};

use typed_builder::TypedBuilder;
use zip::ZipArchive;

use crate::Facts;
use crate::config::OutputSettings;
use crate::convert::{ConvertError, Converted, failed};
use crate::cut::{Cut, CutUnit};
use crate::job::{ConvertLimits, SandboxJob};
use crate::listing::{ArchiveListing, EntryKind, LISTING_PART, ListedEntry};
use crate::pack::{Pack, write_pack};
use crate::tool::{SCRATCH, TOOL_LIMIT, Tool, write_source};
use crate::wire::JSON;

/// Lists an archive's entries without extracting it, each path as the archive gives it.
pub(crate) fn listing(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let archive = write_source(source, job.extension.as_deref())?;
    let rows = run_listing(&archive, &ROWS_MODE, ROWS_FILE, &job.limits)?;
    if zip_locked(source) {
        return Err(ConvertError::PasswordProtected);
    }
    let kept = Kept::new(&job.limits.output);
    let listing = match rows_listing(&mut open(&rows)?, kept.clone())? {
        Some(listing) => listing,
        None => {
            let names = run_listing(&archive, &NAMES_MODE, NAMES_FILE, &job.limits)?;
            paired_listing(&mut open(&rows)?, &mut open(&names)?, kept)?
        }
    };
    let facts = Facts::builder().entries(listing.entries_total).build();
    let mut pack = Pack::default();
    pack.part(
        LISTING_PART,
        JSON,
        serde_json::to_vec(&listing).map_err(failed)?,
    );
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

/// The entries a listing keeps until the first past the entry or path-byte cap, and every entry it counts.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Kept {
    most_entries: usize,
    most_path_bytes: usize,
    #[builder(default = false)]
    closed: bool,
    #[builder(default = Vec::new())]
    entries: Vec<ListedEntry>,
    #[builder(default = 0_usize)]
    path_bytes: usize,
    #[builder(default = 0_u64)]
    total: u64,
}

impl Kept {
    fn new(output: &OutputSettings) -> Self {
        Self::builder()
            .most_entries(output.listing_entries)
            .most_path_bytes(output.listing_paths)
            .build()
    }

    fn has_room(&self) -> bool {
        !self.closed && self.entries.len() < self.most_entries
    }

    fn add(&mut self, entry: ListedEntry) {
        self.total += 1;
        self.path_bytes = self.path_bytes.saturating_add(entry.path.len());
        // Once one entry is left out, none after it is kept, so a long path never lets shorter later ones in.
        self.closed = !self.has_room() || self.path_bytes > self.most_path_bytes;
        if !self.closed {
            self.entries.push(entry);
        }
    }

    /// Counts an entry once the listing keeps no more.
    fn count(&mut self) {
        self.total += 1;
        self.closed = true;
    }

    fn listing(self) -> Result<ArchiveListing, ConvertError> {
        let shown = u64::try_from(self.entries.len()).map_err(failed)?;
        let cut = (shown < self.total).then(|| {
            Cut::builder()
                .shown(shown)
                .total(self.total)
                .unit(CutUnit::Rows)
                .build()
        });
        Ok(ArchiveListing::builder()
            .entries_total(self.total)
            .entries(self.entries)
            .cut(cut)
            .build())
    }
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
const LINE_LIMIT: u64 = 1 << 20;
const LINK_SEPARATORS: [&str; 2] = [SYMLINK_SEPARATOR, HARDLINK_SEPARATOR];
const LOCAL_HEADER_SIGNATURE: &[u8; 4] = b"PK\x03\x04";
// Word stems match bsdtar's messages in either case, such as "Passphrase required" and "header is encrypted".
const LOCK_SIGNS: [&str; 2] = ["assphrase", "ncrypt"];
const MAX_COMMENT_LENGTH: usize = 65_535;
const MODE_LENGTH: usize = 10;
const NAMES_FILE: &str = "names.txt";
const NAMES_MODE: [&str; 1] = ["-t"];
const OCTAL_DIGITS: usize = 3;
const ROWS_FILE: &str = "rows.txt";
const ROWS_MODE: [&str; 2] = ["-tv", "--numeric-owner"];
const SIZE_FIELD: usize = 4;
const SYMLINK_SEPARATOR: &str = " -> ";

/// Runs one bsdtar listing of `archive` into a scratch file; listing never extracts an entry.
fn run_listing(
    archive: &Path,
    mode: &[&str],
    file_name: &str,
    limits: &ConvertLimits,
) -> Result<PathBuf, ConvertError> {
    let listing = Path::new(SCRATCH).join(file_name);
    let exit = Tool::new(BSDTAR)
        .args(mode)
        .args([OsStr::new("-f"), archive.as_os_str()])
        .env("LC_ALL", "C.UTF-8")
        .stdout_to(&listing)?
        .run(TOOL_LIMIT, limits.tool_poll)?;
    if exit.success {
        return Ok(listing);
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

fn open(path: &Path) -> Result<BufReader<File>, ConvertError> {
    File::open(path).map(BufReader::new).map_err(failed)
}

/// Lists entries from the verbose rows alone; None when a row that could still be kept splits more than one way.
fn rows_listing(
    rows: &mut impl BufRead,
    mut kept: Kept,
) -> Result<Option<ArchiveListing>, ConvertError> {
    let mut row = Vec::new();
    while next_line(rows, &mut row)? {
        let line = String::from_utf8_lossy(&row);
        let (entry_type, size, named) = split_row(&line)
            .ok_or_else(|| failed("bsdtar wrote a row that is not a listing row"))?;
        if !kept.has_room() {
            kept.count();
            continue;
        }
        let Some(name) = own_name(entry_type, named) else {
            return Ok(None);
        };
        kept.add(entry(entry_type, size, name));
    }
    kept.listing().map(Some)
}

/// Lists entries from the verbose rows, each named by the line in the same place of the names-only listing.
fn paired_listing(
    rows: &mut impl BufRead,
    names: &mut impl BufRead,
    mut kept: Kept,
) -> Result<ArchiveListing, ConvertError> {
    let (mut row, mut name) = (Vec::new(), Vec::new());
    while let Some(entry) = next_entry(rows, names, &mut row, &mut name)? {
        kept.add(entry);
    }
    kept.listing()
}

/// Reads the next entry from both listings, which bsdtar writes in the same order; None once both end.
fn next_entry(
    rows: &mut impl BufRead,
    names: &mut impl BufRead,
    row: &mut Vec<u8>,
    name: &mut Vec<u8>,
) -> Result<Option<ListedEntry>, ConvertError> {
    match (next_line(rows, row)?, next_line(names, name)?) {
        (false, false) => Ok(None),
        (true, true) => listing_line(
            &String::from_utf8_lossy(row),
            &String::from_utf8_lossy(name),
        )
        .map(Some)
        .ok_or_else(|| failed("bsdtar wrote a row that is not a listing row of its name")),
        _ => Err(failed(
            "bsdtar's two listings hold different numbers of entries",
        )),
    }
}

/// Reads the next line into `line` without its newline; false once the listing ends.
fn next_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> Result<bool, ConvertError> {
    line.clear();
    let read = reader
        .by_ref()
        .take(LINE_LIMIT)
        .read_until(b'\n', line)
        .map_err(failed)?;
    if read == 0 {
        return Ok(false);
    }
    // Only the newline goes, so a name's trailing spaces stay.
    if line.pop() != Some(b'\n') {
        return Err(failed("a listing line passes 1 MiB or has no end"));
    }
    Ok(true)
}

/// Reads one `bsdtar -tv` row of the escaped `name` that `bsdtar -t` lists in the same place:
/// its name part is that name, alone or followed by a link separator and the target.
fn listing_line(row: &str, name: &str) -> Option<ListedEntry> {
    let (entry_type, size, named) = split_row(row)?;
    let target = named.strip_prefix(name)?;
    let names_agree = target.is_empty()
        || LINK_SEPARATORS
            .iter()
            .any(|separator| target.starts_with(separator));
    names_agree.then(|| entry(entry_type, size, name))
}

/// Splits one `bsdtar -tv` row into its entry's type and size and its name part: eight fields, one space,
/// then the escaped name and any link target.
fn split_row(row: &str) -> Option<(char, u64, &str)> {
    let mut rest = row;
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
    let [mode, _, _, _, size, _, _, _] = fields.as_slice() else {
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
    Some((entry_type, size, rest))
}

/// The escaped name a row's name part gives when it splits one way only; None when only `bsdtar -t` can say.
fn own_name(entry_type: char, named: &str) -> Option<&str> {
    // Only a hardlink row always prints its link: a symlink without a target prints no ` -> `.
    if entry_type == 'h' {
        return sole_split(named, HARDLINK_SEPARATOR);
    }
    let shows_link = LINK_SEPARATORS
        .iter()
        .any(|separator| named.contains(separator));
    (!shows_link).then_some(named)
}

/// The part before `separator` when it occurs once only, overlapping occurrences counted,
/// since `x link to link to y` is `x link to` linked to `y` or `x` linked to `link to y`.
fn sole_split<'a>(named: &'a str, separator: &str) -> Option<&'a str> {
    let at = named.find(separator)?;
    if named.rfind(separator) != Some(at) {
        return None;
    }
    named.get(..at)
}

fn entry(entry_type: char, size: u64, name: &str) -> ListedEntry {
    let kind = if entry_type == 'd' {
        EntryKind::Folder
    } else {
        EntryKind::File
    };
    ListedEntry::builder()
        .path(unescape(name))
        .size(size)
        .kind(kind)
        .build()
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
    use crate::RenditionKind;
    use crate::config::{LISTING_ENTRIES_RANGE, LISTING_PATHS_RANGE};

    type Case = (
        &'static str,
        &'static str,
        Option<(&'static str, u64, EntryKind)>,
    );
    type Lockstep = (
        &'static str,
        &'static [u8],
        &'static [u8],
        Option<&'static [&'static str]>,
    );
    type RowSet = (String, Option<(Vec<&'static str>, u64)>);

    const CASES: [Case; 22] = [
        (
            "-rw-r--r--  0 0      0           5 Dec  5 23:39 d/a b.txt",
            "d/a b.txt",
            Some(("d/a b.txt", 5, EntryKind::File)),
        ),
        (
            "drwxr-xr-x  0 0      0           0 Dec  5 23:39 d/",
            "d/",
            Some(("d/", 0, EntryKind::Folder)),
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  5 23:39 d/new\\nline=#.txt",
            "d/new\\nline=#.txt",
            Some(("d/new\nline=#.txt", 1, EntryKind::File)),
        ),
        (
            "-rw-------  0 0      0           1 Dec  5 23:40   lead space -> arrow.txt",
            "  lead space -> arrow.txt",
            Some(("  lead space -> arrow.txt", 1, EntryKind::File)),
        ),
        (
            "lrwxrwxrwx  0 0      0           0 Jan  1  1970 link -> target",
            "link",
            Some(("link", 0, EntryKind::File)),
        ),
        (
            "lrwxrwxrwx  0 65532  65532       0 Dec  6 03:19 ./draft -> final -> target",
            "./draft -> final",
            Some(("./draft -> final", 0, EntryKind::File)),
        ),
        (
            "lrwxrwxrwx  0 65532  65532       0 Dec  6 03:19 ./link -> a -> b",
            "./link",
            Some(("./link", 0, EntryKind::File)),
        ),
        (
            "l---------  0 0      0           0 Jan  1  1970 ./a -> b",
            "./a -> b",
            Some(("./a -> b", 0, EntryKind::File)),
        ),
        (
            "hrw-r--r--  0 0      0           0 Jan  1  1970 copy link to orig",
            "copy",
            Some(("copy", 0, EntryKind::File)),
        ),
        (
            "hrw-r--r--  0 65532  65532       0 Dec  6 03:19 c/a link to b link to c/a",
            "c/a link to b",
            Some(("c/a link to b", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 0      0           3 Jan  1  1970 back\\\\slash\\303\\251",
            "back\\\\slash\\303\\251",
            Some(("back\\slashé", 3, EntryKind::File)),
        ),
        (
            "crw-r--r--  0 0      0   4,    64 Jan  1  1970 dev/tty0",
            "dev/tty0",
            Some(("dev/tty0", 0, EntryKind::File)),
        ),
        (
            "crw-r--r--  0 0      0        4,64 Jan  1  1970 dev/tty0",
            "dev/tty0",
            Some(("dev/tty0", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--+ 0 0      0           0 Dec  6 00:39 aclf",
            "aclf",
            Some(("aclf", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  2 65532  65532       0 Dec  6 02:10 h/a",
            "h/a",
            Some(("h/a", 0, EntryKind::File)),
        ),
        (
            "-rw-r--r--  2 65532  65532       4 Dec  6 02:10 h/b link to h/a",
            "h/b",
            Some(("h/b", 4, EntryKind::File)),
        ),
        (
            "-rw-r--r--  2 65532  65532       4 Dec  6 03:19 c/a link to b link to c/a",
            "c/a link to b",
            Some(("c/a link to b", 4, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  6 02:10 x link to y",
            "x link to y",
            Some(("x link to y", 1, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 65532  65532       1 Dec  6 02:10 caf\\202.txt",
            "caf\\202.txt",
            Some(("caf\u{FFFD}.txt", 1, EntryKind::File)),
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  6 02:10 draft",
            "drafts",
            None,
        ),
        (
            "-rw-r--r--  0 0      0           1 Dec  6 02:10 draft.txt",
            "draft",
            None,
        ),
        ("not a listing row", "not a listing row", None),
    ];
    const CPIO_HARDLINK_ROW: &str =
        "-rw-r--r--  2 65532  65532       4 Dec  6 02:10 h/b link to h/a\n";
    const CPIO_LINKED_SYMLINK_ROW: &str =
        "lrwxrwxrwx  2 65532  0           1 Dec  6 03:47 s2 link to s\n";
    const FILE_ROW: &str = "-rw-r--r--  0 0      0           1 Dec  6 02:10 a\n";
    const FOLDER_ROW: &str = "drwxr-xr-x  0 0      0           0 Dec  5 23:39 d/\n";
    const HARDLINK_ROW: &str =
        "hrw-r--r--  0 0      0           0 Jan  1  1970 copy link to orig\n";
    const LOCKSTEP: [Lockstep; 6] = [
        ("agreeing listings", TWO_ROWS, b"a\nb\n", Some(&["a", "b"])),
        ("empty listings", b"", b"", Some(&[])),
        ("more rows than names", TWO_ROWS, b"a\n", None),
        ("more names than rows", FILE_ROW.as_bytes(), b"a\nb\n", None),
        (
            "rows ending without a newline",
            TWO_ROWS_UNENDED,
            b"a\nb\n",
            None,
        ),
        ("names ending without a newline", TWO_ROWS, b"a\nb", None),
    ];
    const MTREE_LINKED_FILE_ROW: &str = "----------  0 0      0           0 Jan  1  1970 f -> t\n";
    const NAME_ENDING_IN_LINK_TO_ROW: &str =
        "-rw-r--r--  2 65532  0           0 Dec  6 03:47 x link to\n";
    const OVERLAPPING_HARDLINK_ROW: &str =
        "hrw-r--r--  0 0      0           0 Jan  1  1970 x link to link to y\n";
    const SYMLINK_ROW: &str = "lrwxrwxrwx  0 0      0           0 Jan  1  1970 link -> target\n";
    const SYMLINK_WITHOUT_TARGET_ROW: &str =
        "l---------  0 0      0           0 Jan  1  1970 ./a -> b\n";
    const TARGET_ENDING_IN_LINK_TO_ROW: &str =
        "hrw-r--r--  0 65532  0           0 Dec  6 03:47 y link to x link to\n";
    const TWO_HARDLINKS_ROW: &str =
        "hrw-r--r--  0 65532  65532       0 Dec  6 03:19 c/a link to b link to c/a\n";
    const TWO_ROWS: &[u8] = b"-rw-r--r--  0 0      0           1 Dec  6 02:10 a\n\
        -rw-r--r--  0 0      0           1 Dec  6 02:10 b\n";
    const TWO_ROWS_UNENDED: &[u8] = b"-rw-r--r--  0 0      0           1 Dec  6 02:10 a\n\
        -rw-r--r--  0 0      0           1 Dec  6 02:10 b";

    #[test]
    fn listing_line_reads_bsdtar_rows_by_their_names() {
        for (row, name, expected) in CASES {
            let parsed = listing_line(row, name).map(|entry| (entry.path, entry.size, entry.kind));
            assert_eq!(
                parsed,
                expected.map(|(path, size, kind)| (path.to_owned(), size, kind)),
                "{row}"
            );
        }
    }

    #[test]
    fn rows_listing_needs_names_only_when_kept_row_is_ambiguous() {
        for (rows, expected) in row_sets() {
            let listing =
                rows_listing(&mut rows.as_bytes(), kept()).expect("each set holds listing rows");
            let expected = expected
                .map(|(paths, total)| (paths.into_iter().map(str::to_owned).collect(), total));
            let last_row = rows.lines().last().unwrap_or_default();
            assert_eq!(
                listing.map(|listing| (paths(&listing), listing.entries_total)),
                expected,
                "{} rows ending in {last_row}",
                rows.lines().count()
            );
        }
    }

    #[test]
    fn paired_listing_fails_when_listings_disagree() {
        for (case, mut rows, mut names, expected) in LOCKSTEP {
            assert_eq!(
                paired_listing(&mut rows, &mut names, kept())
                    .ok()
                    .map(|listing| paths(&listing)),
                expected.map(|paths| paths.iter().map(ToString::to_string).collect()),
                "{case}"
            );
        }
    }

    #[test]
    fn listing_stays_within_bound_at_top_of_ranges() {
        let entries = *LISTING_ENTRIES_RANGE.end();
        let path_bytes = usize::try_from(*LISTING_PATHS_RANGE.end()).expect("the top fits");
        let output = OutputSettings::builder()
            .listing_entries(entries)
            .listing_paths(path_bytes)
            .build();
        let mut kept = Kept::new(&output);
        // Paths of control characters, which JSON writes longest, that use up both tops.
        for index in 0..entries {
            let length = path_bytes / entries + usize::from(index < path_bytes % entries);
            let entry = ListedEntry::builder()
                .path("\u{1}".repeat(length))
                .size(u64::MAX)
                .kind(EntryKind::Folder)
                .build();
            kept.add(entry);
        }

        let listing = kept.listing().expect("the counts fit");

        assert_eq!(listing.entries.len(), entries);
        let mut pack = Pack::default();
        let json = serde_json::to_vec(&listing).expect("a listing serializes");
        pack.part(LISTING_PART, JSON, json);
        let packed = write_pack(pack).expect("a pack writes");
        let bound = RenditionKind::Listing.bound_limit();
        assert!(u64::try_from(packed.len()).expect("the length fits") <= bound);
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

    fn row_sets() -> [RowSet; 15] {
        let most = OutputSettings::default();
        let long_path = "a".repeat(most.listing_paths + 1);
        let long_row = FILE_ROW.replace(" a\n", &format!(" {long_path}\n"));
        [
            (String::new(), Some((vec![], 0))),
            ([FILE_ROW, FOLDER_ROW].concat(), Some((vec!["a", "d/"], 2))),
            (HARDLINK_ROW.into(), Some((vec!["copy"], 1))),
            (TARGET_ENDING_IN_LINK_TO_ROW.into(), Some((vec!["y"], 1))),
            (
                NAME_ENDING_IN_LINK_TO_ROW.into(),
                Some((vec!["x link to"], 1)),
            ),
            (OVERLAPPING_HARDLINK_ROW.into(), None),
            (TWO_HARDLINKS_ROW.into(), None),
            (SYMLINK_ROW.into(), None),
            (SYMLINK_WITHOUT_TARGET_ROW.into(), None),
            (CPIO_LINKED_SYMLINK_ROW.into(), None),
            (CPIO_HARDLINK_ROW.into(), None),
            (MTREE_LINKED_FILE_ROW.into(), None),
            ([FILE_ROW, HARDLINK_ROW, SYMLINK_ROW].concat(), None),
            (
                FILE_ROW.repeat(most.listing_entries) + SYMLINK_ROW,
                Some((vec!["a"; most.listing_entries], 5_001)),
            ),
            (long_row + SYMLINK_ROW, Some((vec![], 2))),
        ]
    }

    fn kept() -> Kept {
        Kept::new(&OutputSettings::default())
    }

    fn paths(listing: &ArchiveListing) -> Vec<String> {
        listing
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }
}
