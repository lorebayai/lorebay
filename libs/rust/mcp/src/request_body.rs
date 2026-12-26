use std::io::Error as IoError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Error;
use axum::body::Body;
use futures_util::StreamExt;
use typed_builder::TypedBuilder;

// MCP calls have one structural budget regardless of their configured tool limits.
const STRUCTURE_LIMIT: usize = 100_000;

pub(super) fn guard(body: Body, refused: Arc<AtomicBool>) -> Body {
    let mut counter = StructureCounter::default();
    Body::from_stream(body.into_data_stream().map(move |chunk| {
        let chunk = chunk?;
        if counter.accept(&chunk) {
            Ok(chunk)
        } else {
            refused.store(true, Ordering::Relaxed);
            Err(Error::new(IoError::other("Invalid JSON body")))
        }
    }))
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
struct StructureCounter {
    count: usize,
    in_string: bool,
    escaped: bool,
}

impl StructureCounter {
    fn accept(&mut self, chunk: &[u8]) -> bool {
        for &byte in chunk {
            if self.escaped {
                self.escaped = false;
            } else if self.in_string && byte == b'\\' {
                self.escaped = true;
            } else if byte == b'"' {
                self.in_string = !self.in_string;
            } else if !self.in_string && matches!(byte, b'{' | b'[' | b',' | b':') {
                self.count += 1;
                if self.count > STRUCTURE_LIMIT {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{STRUCTURE_LIMIT, StructureCounter};

    #[test]
    fn structure_count_respects_strings_escapes_and_chunk_borders() {
        for (body, expected) in [
            (r#"{"a":[1,2],"b":{}}"#, 7),
            (r#"{"a":"{[,:\\\"[","b":[]}"#, 5),
            (r#"["\\",{},"\u005c\"{,:"]"#, 4),
        ] {
            for size in 1..=body.len() {
                let mut counter = StructureCounter::default();
                assert!(
                    body.as_bytes()
                        .chunks(size)
                        .all(|chunk| counter.accept(chunk))
                );
                assert_eq!(counter.count, expected, "{body} in chunks of {size}");
            }
        }
        let mut counter = StructureCounter::default();
        assert!(counter.accept(&vec![b','; STRUCTURE_LIMIT]));
        assert!(!counter.accept(b":"));
    }
}
