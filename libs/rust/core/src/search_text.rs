use icu_casemap::CaseMapper;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::domain::TENANT_SLUG_MAX_BYTES;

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

/// The stored form a keyword filter searches: the fields present, folded, a line each.
pub(crate) fn folded_text<'a>(fields: impl IntoIterator<Item = Option<&'a str>>) -> String {
    fold_letters(&fields.into_iter().flatten().collect::<Vec<_>>().join("\n"))
}

/// Text as filters and lists compare it: case, accents, typed variants and invisible
/// characters don't count. Punctuation and spaces stay.
pub fn fold_letters(text: &str) -> String {
    let composed = text
        .nfkd()
        .filter(|&character| !is_optional_mark(character) && !is_invisible(character))
        .map(typed_form)
        .nfkc()
        .collect::<String>();
    let caseless = CaseMapper::new().fold_string(&composed);
    let mut folded = String::with_capacity(caseless.len());
    for character in caseless.chars() {
        match plain_letters(character) {
            Some(letters) => folded.push_str(letters),
            None => folded.push(character),
        }
    }
    folded
}

/// `fold_letters`, with words joined by single spaces.
pub fn fold(text: &str) -> String {
    fold_letters(text)
        .split(is_separator)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words of a filter's text, folded; empty when nothing of it is left.
pub fn folded_words(text: &str) -> Vec<String> {
    fold_letters(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Maps curly quotation marks and Hebrew geresh/gershayim to straight `'` and `"`.
pub(crate) fn fold_knowledge_quotes(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\u{2018}'..='\u{201B}' | '\u{05F3}' => '\'',
            '\u{201C}'..='\u{201F}' | '\u{05F4}' => '"',
            other => other,
        })
        .collect()
}

/// `fold_letters`, with Knowledge quotation marks normalized to `'` and `"`.
pub(crate) fn fold_knowledge_letters(text: &str) -> String {
    fold_knowledge_quotes(&fold_letters(text))
}

/// The words of a Knowledge search, folded with quotation marks normalized to `'` and `"`.
pub(crate) fn folded_knowledge_words(text: &str) -> Vec<String> {
    fold_knowledge_letters(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// An address made from a name, or `None` when it holds no Latin letter or digit.
pub fn slug_from_name(name: &str) -> Option<String> {
    let mut slug = String::new();
    for character in fold_letters(name).chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(TENANT_SLUG_MAX_BYTES);
    let slug = slug.trim_end_matches('-');
    (!slug.is_empty()).then(|| slug.to_owned())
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

// Latin letters that carry no accent to remove, typed as plain letters without their keyboard.
fn plain_letters(character: char) -> Option<&'static str> {
    Some(match character {
        'æ' => "ae",
        'ð' | 'đ' => "d",
        'ħ' => "h",
        'ł' => "l",
        'ŋ' => "n",
        'ø' => "o",
        'œ' => "oe",
        'ŧ' => "t",
        'þ' => "th",
        _ => return None,
    })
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
    use super::{fold, fold_letters};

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

    #[test]
    fn fold_letters_gives_one_plain_form() {
        for (stored, typed) in [
            ("Æther Œuvre", "aether oeuvre"),
            ("Øre Łódź", "ore lodz"),
            ("Đorđe Ðóra", "dorde dora"),
            ("Þór Ħal Ŧ Ŋ", "thor hal t n"),
            ("Großbäckerei", "grossbackerei"),
            ("Muſter", "muster"),
            ("ΝΙΚΟΣ σς", "νικοσ σσ"),
            ("C++ 100%_", "c++ 100%_"),
        ] {
            assert_eq!(fold_letters(stored), typed, "{stored}");
        }
    }
}
