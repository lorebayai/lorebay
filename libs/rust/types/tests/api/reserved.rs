use lorebay_types::{RESERVED_WORDS, is_reserved};

#[test]
fn reserved_words_match_exactly_and_leave_empty_input_to_callers() {
    for (word, expected) in [
        ("", false),
        ("a", true),
        ("ab", true),
        ("abc", false),
        ("home", true),
        ("Home", false),
        ("lorebay", true),
        ("é", true),
        ("你", true),
        ("你好", true),
        ("你好啊", false),
    ] {
        assert_eq!(is_reserved(word), expected, "{word}");
    }
    for &word in RESERVED_WORDS {
        assert!(is_reserved(word), "{word}");
    }
}
