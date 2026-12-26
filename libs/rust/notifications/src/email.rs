use askama::{Error, Template};
use lorebay_messages::{Locale, Message, message};
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::types::format_email_quote;
use crate::{Category, EmailRule, InlineImage, NotificationClass, RenderedText, messages};

/// The logo every email opens with: the light lockup at twice its shown size.
pub(crate) const LOGO: InlineImage = InlineImage {
    name: "lorebay-logo.png",
    png: include_bytes!("../templates/email/lorebay-logo.png"),
};

/// What a digest shows in place of a notice's subject and lines.
pub(crate) struct DigestBody {
    pub(crate) title: Message,
    pub(crate) sections: Vec<DigestSection>,
    /// When the digest comes and why, for the footer.
    pub(crate) schedule: Message,
    /// `emails.advanced.quote.line`, applied after wording the preheader in the reader's language.
    pub(crate) preheader_chars: usize,
}

pub(crate) struct DigestSection {
    pub(crate) heading: Option<Message>,
    pub(crate) rows: Vec<DigestRow>,
}

pub(crate) struct DigestRow {
    /// A state word ahead of the title.
    pub(crate) chip: Option<Message>,
    pub(crate) title: Message,
    /// Muted words beside the title.
    pub(crate) aside: Option<Message>,
    pub(crate) details: Vec<Message>,
    pub(crate) url: Option<Url>,
}

impl DigestRow {
    pub(crate) fn plain(title: impl Into<Message>) -> Self {
        Self {
            chip: None,
            title: title.into(),
            aside: None,
            details: Vec::new(),
            url: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct EmailContext<'a> {
    pub(crate) unsubscribe_page: Option<Url>,
    pub(crate) settings: Option<Url>,
    /// Where the logo leads.
    pub(crate) home: Option<Url>,
    pub(crate) relay_entries: &'a [RenderedText],
    pub(crate) digest: Option<&'a DigestBody>,
    pub(crate) request: Option<RequestWhy>,
}

/// What the footer of a request or reminder email states of why it was sent.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestWhy {
    pub(crate) kind_word: &'static str,
    pub(crate) namespace: String,
    pub(crate) has_chat: bool,
}

pub(crate) enum EmailFooter<'a> {
    Notification {
        class: NotificationClass,
        rule: &'a EmailRule,
        reason: Option<Message>,
    },
    RelayCopy,
}

/// Explains why the reader gets the email and any always-sent policy.
pub(crate) fn footer(
    class: &NotificationClass,
    email: &EmailRule,
    reason: Option<Message>,
) -> Vec<Message> {
    match (class, email, reason) {
        (
            NotificationClass::Security | NotificationClass::Transactional,
            EmailRule::Always { footer, .. },
            _,
        ) => vec![
            footer.clone(),
            message!(messages, "notifications-why-account"),
        ],
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { .. },
            Some(reason),
        ) => vec![reason],
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { footer, .. },
            None,
        ) => vec![
            footer.clone(),
            message!(messages, "notifications-why-address"),
        ],
        (
            NotificationClass::Activity {
                category: Some(Category::Digest),
            },
            _,
            _,
        ) => vec![message!(messages, "notifications-why-digest")],
        (
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            _,
            _,
        ) => vec![message!(messages, "notifications-why-waiting")],
        _ => Vec::new(),
    }
}

fn request_footer(why: &RequestWhy) -> Vec<Message> {
    let mut lines = vec![
        format!(
            "Sent because this {} waits on you in {}.",
            why.kind_word, why.namespace
        )
        .into(),
    ];
    if why.has_chat {
        lines.push("Answer on the page or in your own agent's chat.".into());
    }
    lines
}

/// Renders the plain-text and HTML parts in `locale`, with the footer links supplied for this
/// category.
pub(crate) fn render_email(
    rendered: &RenderedText,
    kind: EmailFooter<'_>,
    context: &EmailContext<'_>,
    locale: &Locale,
) -> Result<(String, String), Error> {
    let (category, footer) = match kind {
        EmailFooter::Notification { class, rule, reason } => {
            let category = match class {
                NotificationClass::Activity { category } => category,
                NotificationClass::Security | NotificationClass::Transactional => None,
            };
            let mut lines = match &context.request {
                Some(why) => request_footer(why),
                None => footer(&class, rule, reason),
            };
            if let Some(digest) = context.digest {
                lines.insert(0, digest.schedule.clone());
            }
            (category, lines)
        }
        EmailFooter::RelayCopy => (None, vec![
            "Not you? Open it and choose Not me.".into(),
            "Lorebay always sends this copy.".into(),
            "You're receiving this email because it's a copy of what your agent decided for you.".into(),
        ]),
    };
    let data = Layout {
        locale: *locale,
        preheader: preheader(rendered, context, locale)?,
        rendered,
        title: context
            .digest
            .map_or(&rendered.subject, |digest| &digest.title),
        logo: LOGO.name,
        home: context.home.as_ref(),
        footer: &footer,
        entries: context.relay_entries,
        sections: context.digest.map_or(&[][..], |digest| &digest.sections),
        unsubscribe: category
            .zip(context.unsubscribe_page.as_ref())
            .map(|(category, url)| UnsubscribeLink {
                words: unsubscribe_words(category),
                url,
            }),
        settings: category.and(context.settings.as_ref()),
        manage: message!(messages, "notifications-manage"),
    };
    data.render()
}

/// A digest's preview quotes its first news, so it is cut once worded.
fn preheader(
    rendered: &RenderedText,
    context: &EmailContext<'_>,
    locale: &Locale,
) -> Result<Option<String>, Error> {
    let Some(preheader) = &rendered.preheader else {
        return Ok(None);
    };
    let words = preheader.render(locale).ok_or(Error::ValueMissing)?;
    Ok(Some(match context.digest {
        Some(digest) => format_email_quote(&words, digest.preheader_chars),
        None => words,
    }))
}

pub(crate) fn action_url(base: &Url, path: &str) -> Option<Url> {
    if !valid_email_url_base(base) {
        return None;
    }
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(path.trim_start_matches('/').split('/'));
    Some(url)
}

pub(crate) fn valid_email_url_base(base: &Url) -> bool {
    let loopback = match base.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    (base.scheme() == "https" || base.scheme() == "http" && loopback)
        && base.has_host()
        && base.username().is_empty()
        && base.password().is_none()
        && base.query().is_none()
        && base.fragment().is_none()
}

#[derive(Template)]
#[template(path = "email/layout.html")]
struct HtmlLayout<'a> {
    data: &'a Layout<'a>,
}

struct Layout<'a> {
    locale: Locale,
    preheader: Option<String>,
    rendered: &'a RenderedText,
    title: &'a Message,
    logo: &'static str,
    home: Option<&'a Url>,
    footer: &'a [Message],
    entries: &'a [RenderedText],
    sections: &'a [DigestSection],
    unsubscribe: Option<UnsubscribeLink<'a>>,
    settings: Option<&'a Url>,
    manage: Message,
}

impl Layout<'_> {
    fn direction(&self) -> &'static str {
        if self.locale.is_right_to_left() {
            "rtl"
        } else {
            "ltr"
        }
    }

    fn render(&self) -> Result<(String, String), Error> {
        Ok((
            TextLayout { data: self }.render()?,
            HtmlLayout { data: self }.render()?,
        ))
    }
}

#[derive(Template)]
#[template(path = "email/layout.txt")]
struct TextLayout<'a> {
    data: &'a Layout<'a>,
}

struct UnsubscribeLink<'a> {
    words: Message,
    url: &'a Url,
}

fn unsubscribe_words(category: Category) -> Message {
    match category {
        Category::Digest => message!(messages, "notifications-unsubscribe-digest"),
        Category::WaitingOnYou => message!(messages, "notifications-unsubscribe-waiting"),
    }
}

mod filters {
    use std::fmt::Display;

    use askama::filters::Safe;
    use askama::{Error, Result, Values};
    use lorebay_messages::{Locale, Message};

    /// The words for a part askama escapes itself, or for the plain-text part.
    #[askama::filter_fn]
    pub fn plain(message: &Message, _: &dyn Values, locale: &Locale) -> Result<String> {
        message.render(locale).ok_or(Error::ValueMissing)
    }

    /// The words as escaped HTML, each value of unknown direction isolated.
    #[askama::filter_fn]
    pub fn marked(message: &Message, _: &dyn Values, locale: &Locale) -> Result<Safe<String>> {
        message
            .render_html(locale)
            .map(Safe)
            .ok_or(Error::ValueMissing)
    }

    /// Keeps each key such as T-41 in the HTML's text on one line.
    #[askama::filter_fn]
    pub fn whole_keys(html: impl Display, _: &dyn Values) -> Result<Safe<String>> {
        let html = html.to_string();
        let mut marked = String::with_capacity(html.len());
        let mut rest = html.as_str();
        while !rest.is_empty() {
            let (text, tags) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
            keep_keys(text, &mut marked);
            let (tag, after) = tags.split_at(tags.find('>').map_or(tags.len(), |end| end + 1));
            marked.push_str(tag);
            rest = after;
        }
        Ok(Safe(marked))
    }

    /// Wraps each key that no ASCII letter, digit or hyphen touches, in any language's text.
    fn keep_keys(text: &str, marked: &mut String) {
        let bytes = text.as_bytes();
        let joins = |at: usize| {
            bytes
                .get(at)
                .is_some_and(|&one| one.is_ascii_alphanumeric() || one == b'-')
        };
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        let mut copied = 0;
        for (start, &kind) in bytes.iter().enumerate() {
            let opens = kind.is_ascii_uppercase()
                && bytes.get(start + 1) == Some(&b'-')
                && digit(start + 2)
                && !(start > 0 && joins(start - 1));
            if !opens {
                continue;
            }
            let mut end = start + 2;
            while digit(end) {
                end += 1;
            }
            if !joins(end) {
                marked.push_str(&text[copied..start]);
                marked.push_str("<span style=\"white-space: nowrap\">");
                marked.push_str(&text[start..end]);
                marked.push_str("</span>");
                copied = end;
            }
        }
        marked.push_str(&text[copied..]);
    }
}
