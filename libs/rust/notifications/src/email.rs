use askama::{Error, Template};
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::{Category, EmailRule, NotificationClass, RenderedText};

pub(crate) struct DigestRow {
    pub(crate) title: String,
    pub(crate) details: Vec<String>,
    pub(crate) url: Option<Url>,
}

impl DigestRow {
    pub(crate) fn plain(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            details: Vec::new(),
            url: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct EmailContext<'a> {
    pub(crate) unsubscribe_page: Option<Url>,
    pub(crate) settings: Option<Url>,
    pub(crate) relay_entries: &'a [RenderedText],
    pub(crate) digest_rows: &'a [DigestRow],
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
        reason: Option<&'a str>,
    },
    RelayCopy,
}

/// Explains why the reader gets the email and any always-sent policy.
pub(crate) fn footer(
    class: &NotificationClass,
    email: &EmailRule,
    reason: Option<&str>,
) -> Vec<String> {
    match (class, email, reason) {
        (NotificationClass::Security, _, _) => vec![
            "Lorebay always sends security emails. You can't turn them off.".into(),
            ACCOUNT_WHY.into(),
        ],
        (NotificationClass::Transactional, EmailRule::Always { phrase, .. }, _) => vec![
            format!("Lorebay always sends {phrase}. You can't turn them off."),
            ACCOUNT_WHY.into(),
        ],
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { .. },
            Some(reason),
        ) => {
            vec![reason.into()]
        }
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { phrase, .. },
            None,
        ) => {
            vec![
                format!("Lorebay always sends {phrase}."),
                "You're receiving this email because this address was entered on Lorebay.".into(),
            ]
        }
        (
            NotificationClass::Activity {
                category: Some(category),
            },
            _,
            _,
        ) => vec![format!(
            "You're receiving this email because of your {} setting.",
            category_label(*category)
        )],
        _ => Vec::new(),
    }
}

fn request_footer(why: &RequestWhy) -> Vec<String> {
    let chat = if why.has_chat {
        " or in your own agent's chat"
    } else {
        ""
    };
    vec![
        format!(
            "Sent because this {} waits on you in {}.",
            why.kind_word, why.namespace
        ),
        format!("Answer on the page{chat}."),
    ]
}

/// Renders the plain-text and HTML parts with the footer links supplied for this category.
pub(crate) fn render_email(
    rendered: &RenderedText,
    kind: EmailFooter<'_>,
    context: &EmailContext<'_>,
) -> Result<(String, String), Error> {
    let (category, footer) = match kind {
        EmailFooter::Notification { class, rule, reason } => {
            let category = match class {
                NotificationClass::Activity { category } => category.map(category_label),
                NotificationClass::Security | NotificationClass::Transactional => None,
            };
            let lines = match &context.request {
                Some(why) => request_footer(why),
                None => footer(&class, rule, reason),
            };
            (category, lines)
        }
        EmailFooter::RelayCopy => (None, vec![
            "Not you? Open it and choose Not me.".into(),
            "Lorebay always sends this copy.".into(),
            "You're receiving this email because it's a copy of what your agent decided for you.".into(),
        ]),
    };
    let data = Layout {
        rendered,
        footer: &footer,
        entries: context.relay_entries,
        digest_rows: context.digest_rows,
        unsubscribe: category
            .zip(context.unsubscribe_page.as_ref())
            .map(|(category, url)| UnsubscribeLink { category, url }),
        settings: category.and(context.settings.as_ref()),
    };
    data.render()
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

const ACCOUNT_WHY: &str = "You're receiving this email because it's about your Lorebay account.";

#[derive(Template)]
#[template(path = "email/layout.html")]
struct HtmlLayout<'a> {
    data: &'a Layout<'a>,
}

struct Layout<'a> {
    rendered: &'a RenderedText,
    footer: &'a [String],
    entries: &'a [RenderedText],
    digest_rows: &'a [DigestRow],
    unsubscribe: Option<UnsubscribeLink<'a>>,
    settings: Option<&'a Url>,
}

impl Layout<'_> {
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
    category: &'static str,
    url: &'a Url,
}

fn category_label(category: Category) -> &'static str {
    match category {
        Category::Digest => "Digest",
        Category::WaitingOnYou => "Waiting on you",
    }
}
