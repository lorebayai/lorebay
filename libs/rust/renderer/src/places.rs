use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::str;

use lopdf::{Dictionary, Document, Object, ObjectId};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::convert::{ConvertError, failed};
use crate::odf::{HEADING, PARAGRAPH, TRACKED_CHANGES, attribute};

/// Copies the flat ODT at `fodt` to `marked`, adding a bookmark named `lorebay-place-<n>` at the start of each
/// paragraph and heading in its text outside tracked changes, `n` counting from 0 in document order: the paragraphs
/// whose starts the flat ODF reader records, in its order. The copy leaves out the file's own bookmarks with such
/// names.
pub(crate) fn mark_paragraphs(fodt: &Path, marked: &Path) -> Result<(), ConvertError> {
    let mut reader = Reader::from_reader(BufReader::new(File::open(fodt).map_err(failed)?));
    let output = BufWriter::new(File::create(marked).map_err(failed)?);
    let mut marker = Marker::new(Writer::new(output));
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).map_err(failed)? {
            Event::Eof => break,
            event => marker.copy(event)?,
        }
        buffer.clear();
    }
    marker.writer.into_inner().flush().map_err(failed)
}

/// Each page's place in the text, from the PDF LibreOffice made of the marked file: 0 for the first page, then the
/// lowest start of a paragraph bookmarked on the page that lies past every paragraph start bookmarked on the pages
/// before it, or the page before's place when none does. A frame or note written ahead of the body but laid out on a
/// later page thus never pulls that page's place back into earlier pages' text.
pub(crate) fn page_places(pdf: &[u8], paragraph_starts: &[u64]) -> Result<Vec<u64>, ConvertError> {
    let document = Document::load_mem(pdf).map_err(failed)?;
    let pages = document.get_pages();
    let starts = page_starts(&document, &pages, paragraph_starts)?;
    let mut places: Vec<u64> = Vec::with_capacity(pages.len());
    let mut seen = 0;
    for number in pages.keys() {
        let own = starts.get(number).map_or(&[][..], Vec::as_slice);
        let place = match places.last() {
            None => 0,
            Some(&previous) => own
                .iter()
                .copied()
                .filter(|&start| start > seen)
                .min()
                .unwrap_or(previous),
        };
        seen = own.iter().copied().fold(seen.max(place), u64::max);
        places.push(place);
    }
    Ok(places)
}

const BOOKMARK: &str = "text:bookmark";
const BOOKMARK_ELEMENTS: [&str; 3] = [BOOKMARK, "text:bookmark-end", "text:bookmark-start"];
const BOOKMARK_NAME: &str = "text:name";
const DESTINATION_ARRAY: &[u8] = b"D";
const NAMED_DESTINATIONS: &[u8] = b"Dests";
const PLACE_PREFIX: &str = "lorebay-place-";
const TEXT_BODY: &str = "office:text";

/// Copies flat ODT events, counting the text bodies and tracked changes open around the next event.
struct Marker<W: Write> {
    writer: Writer<W>,
    text_bodies: u64,
    tracked_changes: u64,
    next: u64,
}

impl<W: Write> Marker<W> {
    fn new(writer: Writer<W>) -> Self {
        Self {
            writer,
            text_bodies: 0,
            tracked_changes: 0,
            next: 0,
        }
    }

    /// Writes `event`, and a bookmark at the start of a paragraph it marks; an empty paragraph becomes a start,
    /// the bookmark and an end.
    fn copy(&mut self, event: Event<'_>) -> Result<(), ConvertError> {
        match event {
            Event::Start(element) => {
                let marks = self.marks(&element);
                self.open(element.name().into_inner());
                self.write(Event::Start(element))?;
                if marks {
                    self.bookmark()?;
                }
                Ok(())
            }
            Event::Empty(element) if self.marks(&element) => {
                self.write(Event::Start(element.borrow()))?;
                self.bookmark()?;
                self.write(Event::End(element.to_end()))
            }
            // LibreOffice renames the later of two bookmarks of one name, so the file's own would take a place's name.
            Event::Empty(element) if is_place_bookmark(&element)? => Ok(()),
            Event::End(element) => {
                self.close(element.name().into_inner());
                self.write(Event::End(element))
            }
            event => self.write(event),
        }
    }

    fn marks(&self, element: &BytesStart<'_>) -> bool {
        let name = element.name().into_inner();
        self.text_bodies > 0 && self.tracked_changes == 0 && (name == PARAGRAPH || name == HEADING)
    }

    fn open(&mut self, name: &str) {
        if name == TEXT_BODY {
            self.text_bodies = self.text_bodies.saturating_add(1);
        } else if TRACKED_CHANGES.contains(&name) {
            self.tracked_changes = self.tracked_changes.saturating_add(1);
        }
    }

    fn close(&mut self, name: &str) {
        if name == TEXT_BODY {
            self.text_bodies = self.text_bodies.saturating_sub(1);
        } else if TRACKED_CHANGES.contains(&name) {
            self.tracked_changes = self.tracked_changes.saturating_sub(1);
        }
    }

    fn bookmark(&mut self) -> Result<(), ConvertError> {
        let name = format!("{PLACE_PREFIX}{}", self.next);
        self.next = self.next.saturating_add(1);
        let bookmark = BytesStart::new(BOOKMARK).with_attributes([(BOOKMARK_NAME, name.as_str())]);
        self.write(Event::Empty(bookmark))
    }

    fn write(&mut self, event: Event<'_>) -> Result<(), ConvertError> {
        self.writer.write_event(event).map_err(failed)
    }
}

/// The starts of the paragraphs whose bookmark's destination lies on each page, by page number. A paragraph in a frame
/// or a note lands where it is laid out, which can be pages after where the text holds it.
fn page_starts(
    document: &Document,
    pages: &BTreeMap<u32, ObjectId>,
    paragraph_starts: &[u64],
) -> Result<HashMap<u32, Vec<u64>>, ConvertError> {
    let mut starts: HashMap<u32, Vec<u64>> = HashMap::new();
    let Some(destinations) = named_destinations(document)? else {
        return Ok(starts);
    };
    let numbers: HashMap<ObjectId, u32> = pages.iter().map(|(&number, &id)| (id, number)).collect();
    for (name, destination) in destinations {
        let Some(&start) =
            paragraph_number(name).and_then(|paragraph| paragraph_starts.get(paragraph))
        else {
            continue;
        };
        let Some(&page) = destination_page(document, destination)?.and_then(|id| numbers.get(&id))
        else {
            continue;
        };
        starts.entry(page).or_default().push(start);
    }
    Ok(starts)
}

/// The catalog's `Dests` dictionary, where LibreOffice writes a bookmark's destination under its name.
fn named_destinations(document: &Document) -> Result<Option<&Dictionary>, ConvertError> {
    let Ok(destinations) = document.catalog().map_err(failed)?.get(NAMED_DESTINATIONS) else {
        return Ok(None);
    };
    match resolved(document, destinations)? {
        Object::Dictionary(dictionary) => Ok(Some(dictionary)),
        _ => Err(failed("the PDF's named destinations are not a dictionary")),
    }
}

/// The page a destination shows first: an array, or a dictionary holding one in `D`, whose first item refers to it.
fn destination_page(
    document: &Document,
    destination: &Object,
) -> Result<Option<ObjectId>, ConvertError> {
    let mut destination = resolved(document, destination)?;
    if let Object::Dictionary(dictionary) = destination {
        let Ok(array) = dictionary.get(DESTINATION_ARRAY) else {
            return Ok(None);
        };
        destination = resolved(document, array)?;
    }
    Ok(destination
        .as_array()
        .ok()
        .and_then(|items| items.first())
        .and_then(|page| page.as_reference().ok()))
}

/// Follows `object`'s references to the object they name; fails on a missing object or a reference loop.
fn resolved<'a>(document: &'a Document, object: &'a Object) -> Result<&'a Object, ConvertError> {
    let mut object = object;
    let mut visited = HashSet::new();
    while let Object::Reference(id) = object {
        if !visited.insert(*id) {
            return Err(failed("the PDF's references loop"));
        }
        object = document
            .objects
            .get(id)
            .ok_or_else(|| failed("the PDF refers to a missing object"))?;
    }
    Ok(object)
}

/// Whether `element` is a bookmark, or a bookmark's start or end, under a name `mark_paragraphs` gives its own.
fn is_place_bookmark(element: &BytesStart<'_>) -> Result<bool, ConvertError> {
    if !BOOKMARK_ELEMENTS.contains(&element.name().into_inner()) {
        return Ok(false);
    }
    Ok(attribute(element, BOOKMARK_NAME)?.is_some_and(|name| name.starts_with(PLACE_PREFIX)))
}

/// The `n` of a destination named `lorebay-place-<n>`, as `mark_paragraphs` writes it.
fn paragraph_number(name: &[u8]) -> Option<usize> {
    let digits = name.strip_prefix(PLACE_PREFIX.as_bytes())?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    str::from_utf8(digits).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    /// Rationale, the catalog's named destinations entry, the objects from number 6 on, and the places or failure.
    type Case = (
        &'static str,
        &'static str,
        &'static [&'static str],
        Result<&'static [u64], &'static str>,
    );

    const CASES: [Case; 17] = [
        (
            "each page's place is the start of the first paragraph bookmarked on it",
            "/Dests 6 0 R",
            &[
                "<< /lorebay-place-0 [3 0 R /XYZ 0 0 0] /lorebay-place-1 [4 0 R /XYZ 0 0 0] \
               /lorebay-place-2 [5 0 R /XYZ 0 0 0] >>",
            ],
            Ok(&[0, 10, 20]),
        ),
        (
            "a destination dictionary names its page in D",
            "/Dests << /lorebay-place-1 << /D [4 0 R /Fit] >> >>",
            &[],
            Ok(&[0, 10, 10]),
        ),
        (
            "a page's lowest-numbered paragraph gives its place",
            "/Dests << /lorebay-place-2 [4 0 R /Fit] /lorebay-place-1 [4 0 R /Fit] >>",
            &[],
            Ok(&[0, 10, 10]),
        ),
        (
            "a page's place never falls below the place of the page before",
            "/Dests << /lorebay-place-2 [4 0 R /Fit] /lorebay-place-1 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 20, 20]),
        ),
        (
            "a frame written first but laid out on the last page leaves that page at its body's first paragraph",
            "/Dests << /lorebay-place-0 [5 0 R /Fit] /lorebay-place-1 [3 0 R /Fit] /lorebay-place-2 [4 0 R /Fit] \
             /lorebay-place-3 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 20, 30]),
        ),
        (
            "an endnote cited earlier but laid out on the last page leaves that page at its body's first paragraph",
            "/Dests << /lorebay-place-0 [3 0 R /Fit] /lorebay-place-1 [5 0 R /Fit] /lorebay-place-2 [4 0 R /Fit] \
             /lorebay-place-3 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 20, 30]),
        ),
        (
            "a frame written first but laid out on the second page leaves that page at its body's first paragraph",
            "/Dests << /lorebay-place-0 [4 0 R /Fit] /lorebay-place-1 [3 0 R /Fit] /lorebay-place-2 [4 0 R /Fit] \
             /lorebay-place-3 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 20, 30]),
        ),
        (
            "frames written first for the second and third pages leave each at its body's first paragraph",
            "/Dests << /lorebay-place-0 [4 0 R /Fit] /lorebay-place-1 [5 0 R /Fit] /lorebay-place-2 [3 0 R /Fit] \
             /lorebay-place-3 [4 0 R /Fit] /lorebay-place-4 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 30, 40]),
        ),
        (
            "a note cited on the first page but laid out on the second leaves it at its body's first paragraph",
            "/Dests << /lorebay-place-0 [3 0 R /Fit] /lorebay-place-1 [4 0 R /Fit] /lorebay-place-2 [3 0 R /Fit] \
             /lorebay-place-3 [4 0 R /Fit] /lorebay-place-4 [5 0 R /Fit] >>",
            &[],
            Ok(&[0, 30, 40]),
        ),
        (
            "a PDF with no named destinations keeps each page at the first page's place",
            "",
            &[],
            Ok(&[0, 0, 0]),
        ),
        (
            "only ASCII digits after the prefix name a paragraph",
            "/Dests << /lorebay-place-+1 [4 0 R /Fit] /place-1 [4 0 R /Fit] >>",
            &[],
            Ok(&[0, 0, 0]),
        ),
        (
            "a destination on anything but a page reference names no page",
            "/Dests << /lorebay-place-1 [6 0 R /Fit] /lorebay-place-2 [1 /Fit] >>",
            &["<< /Type /Annot >>"],
            Ok(&[0, 0, 0]),
        ),
        (
            "a paragraph number past the text's paragraphs gives no place",
            "/Dests << /lorebay-place-7 [4 0 R /Fit] >>",
            &[],
            Ok(&[0, 0, 0]),
        ),
        (
            "references that loop fail instead of spinning",
            "/Dests 6 0 R",
            &["7 0 R", "6 0 R"],
            Err("the PDF's references loop"),
        ),
        (
            "a destination whose D refers back to itself fails",
            "/Dests << /lorebay-place-1 6 0 R >>",
            &["<< /D 7 0 R >>", "7 0 R"],
            Err("the PDF's references loop"),
        ),
        (
            "a reference to an object the PDF lacks fails",
            "/Dests 9 0 R",
            &[],
            Err("the PDF refers to a missing object"),
        ),
        (
            "named destinations that are not a dictionary fail",
            "/Dests [3 0 R]",
            &[],
            Err("the PDF's named destinations are not a dictionary"),
        ),
    ];
    const PAGE: &str = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>";
    const PAGES: &str = "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >>";
    const PARAGRAPH_STARTS: [u64; 5] = [0, 10, 20, 30, 40];

    #[test]
    fn page_places_follows_named_destinations_to_pages() {
        for (case, dests, objects, expected) in CASES {
            let places = page_places(&pdf(dests, objects), &PARAGRAPH_STARTS)
                .map_err(|error| error.to_string());
            let expected = expected.map(<[u64]>::to_vec).map_err(str::to_owned);
            assert_eq!(places, expected, "{case}");
        }
    }

    /// A PDF whose catalog holds `dests`, over three pages as objects 3 to 5, followed by `objects`.
    fn pdf(dests: &str, objects: &[&str]) -> Vec<u8> {
        let catalog = format!("<< /Type /Catalog /Pages 2 0 R {dests} >>");
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (index, object) in [catalog.as_str(), PAGES, PAGE, PAGE, PAGE]
            .iter()
            .chain(objects)
            .enumerate()
        {
            offsets.push(pdf.len());
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1)
                .expect("a String takes every write");
        }
        let xref = pdf.len();
        let size = offsets.len() + 1;
        write!(pdf, "xref\n0 {size}\n0000000000 65535 f \n").expect("a String takes every write");
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").expect("a String takes every write");
        }
        write!(
            pdf,
            "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .expect("a String takes every write");
        pdf.into_bytes()
    }
}
