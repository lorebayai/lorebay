use icu_casemap::CaseMapper;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// The stored form of a record's name fields: each folded field between line breaks, so a
/// whole field, a field's start and a word's start are each one `LIKE`.
pub(crate) fn stored_name<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let fields = fields
        .into_iter()
        .map(fold)
        .filter(|field| !field.is_empty())
        .collect::<Vec<_>>();
    format!("\n{}\n", fields.join("\n"))
}

fn fold(text: &str) -> String {
    let composed = text
        .nfkd()
        .filter(|&character| !is_optional_mark(character) && !is_invisible(character))
        .nfkc()
        .collect::<String>();
    CaseMapper::new()
        .fold_string(&composed)
        .split(is_separator)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

// Accents and Hebrew and Arabic vowel marks are often left out when typing.
fn is_optional_mark(character: char) -> bool {
    is_combining_mark(character)
        && matches!(
            character,
            '\u{0300}'..='\u{036F}'
                | '\u{0591}'..='\u{05C7}'
                | '\u{0610}'..='\u{061A}'
                | '\u{064B}'..='\u{065F}'
                | '\u{0670}'
                | '\u{06D6}'..='\u{06ED}'
        )
}

// A tatweel, a soft hyphen, joiners and direction marks change how text looks, not what it says.
fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{0640}'
            | '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

fn is_separator(character: char) -> bool {
    character.is_whitespace()
        || character.is_ascii_punctuation()
        || matches!(character, '。' | '、' | '・' | '،' | '؛' | '؟' | '־')
}
