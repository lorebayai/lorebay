use lorebay_messages::{Catalogs, Locale, Message, Value, message};
use serde_json::json;

mod words {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "words",
            "broken = See { absent }.\nchosen = { $kind ->\n        [org] An org\n       *[other] A space\n    }: { $kind }.\ngreeting = Hello.\nnamed = the { $name }\nshared = { $owner } isn't <here> & { $kind ->\n        [org] an org\n       *[other] a space\n    } is.\nother-branch = { $kind ->\n       *[plain] Plain.\n        [named] Named { $name }.\n    }\nunfinished = Only in English.\nuploads = { $owner } has { $count ->\n        [one] one upload\n       *[other] { $count } uploads\n    } open.\nwrapped = { { $kind ->\n        [org] An org.\n       *[other] A space.\n    } }\n",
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
#[expect(clippy::disallowed_methods, reason = "a name as a test value")]
fn html_escapes_words_and_isolates_values() {
    let forged = || Value::Text("\u{E001}<b>\u{E000}".to_owned());
    let list = Value::List(vec![
        Value::Message(message!(words, "named", name = forged())),
        Value::Message(Message::verbatim("\u{E001}<i>\u{E000}")),
    ]);

    let html = [
        message!(
            words,
            "shared",
            owner = Value::Text("</bdi>&\"".to_owned()),
            kind = Value::Text("org".to_owned())
        ),
        message!(words, "chosen", kind = forged()),
        message!(words, "chosen", kind = list),
        message!(words, "wrapped", kind = Value::Text("org".to_owned())),
    ]
    .map(|message| message.render_html(&Locale::ENGLISH));

    assert_eq!(
        html.each_ref().map(Option::as_deref),
        [
            Some("<bdi>&lt;/bdi&gt;&amp;&quot;</bdi> isn&#39;t &lt;here&gt; &amp; an org is."),
            Some("A space: &lt;b&gt;."),
            Some("A space: the &lt;b&gt; and &lt;i&gt;."),
            Some("An org."),
        ]
    );
}

#[test]
fn stored_words_read_back_by_code() {
    let catalogs = Catalogs::new(&[&words::MESSAGES]);
    let uploads = |count| {
        message!(
            words,
            "uploads",
            owner = Value::Text("Ana".to_owned()),
            count = Value::Count(count)
        )
    };
    let one = uploads(1).values().unwrap();
    let mut many = uploads(3).values().unwrap();
    many.insert("obsolete".to_owned(), json!("ignored"));
    assert_eq!(catalogs.stored("uploads", &one), "Ana has one upload open.");
    assert_eq!(catalogs.stored("uploads", &many), "Ana has 3 uploads open.");
}
