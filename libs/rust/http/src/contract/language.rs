use http::header::{CONTENT_LANGUAGE, VARY};
use http::{HeaderMap, HeaderValue};
use lorebay_messages::Locale;
use typed_builder::TypedBuilder;

/// The language a request asked for, carried in its extensions.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestLanguage {
    /// `None` when it asked for no offered language.
    pub asked: Option<Locale>,
}

impl RequestLanguage {
    /// The language of the answer's words.
    pub fn locale(&self) -> Locale {
        self.asked.unwrap_or(Locale::ENGLISH)
    }

    /// Marks an answer whose words follow the request.
    pub fn apply(&self, headers: &mut HeaderMap) {
        let locale = HeaderValue::from_static(self.locale().as_str());
        headers.insert(CONTENT_LANGUAGE, locale);
        headers.append(VARY, HeaderValue::from_static("Accept-Language"));
    }
}
