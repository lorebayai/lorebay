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

/// Text as name search compares it: case, accents and invisible characters don't count, and
/// words are joined by single spaces.
pub fn fold(text: &str) -> String {
    let composed = text
        .nfkd()
        .filter(|&character| !is_optional_mark(character) && !is_invisible(character))
        .map(typed_form)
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

// Keyboards type these letters and digits in either of two forms.
fn typed_form(character: char) -> char {
    match character {
        'ı' => 'i',
        'ی' => 'ي',
        'ک' => 'ك',
        '٠' | '۰' => '0',
        '١' | '۱' => '1',
        '٢' | '۲' => '2',
        '٣' | '۳' => '3',
        '٤' | '۴' => '4',
        '٥' | '۵' => '5',
        '٦' | '۶' => '6',
        '٧' | '۷' => '7',
        '٨' | '۸' => '8',
        '٩' | '۹' => '9',
        other => other,
    }
}

// A tatweel, a soft hyphen, joiners, variation selectors and direction marks change how text
// looks, not what it says.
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
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
    )
}

fn is_separator(character: char) -> bool {
    character.is_whitespace()
        || character.is_ascii_punctuation()
        || matches!(
            character,
            '\u{05F3}'
                | '\u{05F4}'
                | '\u{2010}'..='\u{2027}'
                | '\u{2030}'..='\u{205E}'
                | '。'
                | '、'
                | '・'
                | '،'
                | '؛'
                | '؟'
                | '־'
        )
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn typed_forms_fold_alike() {
        for (stored, typed) in [
            ("Bob's plan", "Bob’s plan"),
            ("Q3 - plan", "Q3 – plan"),
            ("צה\"ל", "צה״ל"),
            ("IŞIK", "ışık"),
            ("❤", "❤️"),
            ("علي كتاب", "علی کتاب"),
            ("4 4", "٤ ۴"),
        ] {
            assert_eq!(fold(stored), fold(typed), "{stored} / {typed}");
        }
    }
}
