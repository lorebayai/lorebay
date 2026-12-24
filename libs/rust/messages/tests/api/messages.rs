use lorebay_messages::{Catalogs, Locale, Value, message};

mod words {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "words",
            "broken = See { absent }.\ngreeting = Hello.\nshared = { $owner } isn't <here> & { $kind ->\n        [org] an org\n       *[other] a space\n    } is.\nunfinished = Only in English.\nuploads = { $owner } has { $count ->\n        [one] one upload\n       *[other] { $count } uploads\n    } open.\n",
        ),
        File::new("qaa", "words", "greeting = [qaa] Hello.\n"),
    ];

    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

#[test]
fn message_renders_value_and_plural_without_marks() {
    let uploads = |count| {
        message!(
            words,
            "uploads",
            owner = Value::Text("Ana".to_owned()),
            count = Value::Count(count)
        )
    };

    assert_eq!(uploads(1), "Ana has one upload open.");
    assert_eq!(uploads(12), "Ana has 12 uploads open.");
}

#[test]
fn message_falls_back_to_english() {
    let catalogs = Catalogs::new(&[&words::MESSAGES]);
    let fixture = catalogs.negotiate(["qaa"].into_iter(), 10).unwrap();

    let translated = message!(words, "greeting").render(&fixture);
    let missing = message!(words, "unfinished").render(&fixture);

    assert_eq!(translated.as_deref(), Some("[qaa] Hello."));
    assert_eq!(missing.as_deref(), Some("Only in English."));
}

#[test]
fn message_gives_none_when_english_fails() {
    let catalogs = Catalogs::new(&[&words::MESSAGES]);
    let fixture = catalogs.negotiate(["qaa"].into_iter(), 10).unwrap();

    assert_eq!(message!(words, "broken").render(&fixture), None);
}

#[test]
fn html_escapes_words_and_isolates_values() {
    let shared = message!(
        words,
        "shared",
        owner = Value::Text("</bdi>&\"".to_owned()),
        kind = Value::Text("org".to_owned())
    );

    let html = shared.render_html(&Locale::ENGLISH);

    assert_eq!(
        html.as_deref(),
        Some("<bdi>&lt;/bdi&gt;&amp;&quot;</bdi> isn&#39;t &lt;here&gt; &amp; an org is.")
    );
}
